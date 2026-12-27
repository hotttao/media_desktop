use super::*;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::UNIX_EPOCH,
};

const JOB: &str = "11111111-1111-4111-8111-111111111111";
const OPERATION: &str = "22222222-2222-4222-8222-222222222222";
const LEASE: &str = "33333333-3333-4333-8333-333333333333";
const SOURCE: &str = "44444444-4444-4444-8444-444444444444";
const OUTPUT: &str = "55555555-5555-4555-8555-555555555555";
const TOKEN: &str = "test-only-local-fixture-credential-0001";

fn claim(seconds: u8) -> Value {
    json!({"job_id":JOB, "operation_id":OPERATION, "lease_id":LEASE,
        "expires_at":format!("1970-01-01T00:00:{seconds:02}Z"), "reconcile":true,
        "inputs":{"image":SOURCE}, "node":{"key":"copy","binding":"pull:test-local",
        "capability":"builtin.copy","definition_id":SOURCE}})
}

fn job(status: &str) -> Value {
    json!({"job_id":JOB,"status":status,"steps":[{
        "node_key":"copy","operation_id":OPERATION, "capability":"builtin.copy",
        "binding":"pull:test-local","inputs":{"image":SOURCE},
        "status":status, "outputs":{"image":OUTPUT}
    }]})
}

fn resource(id: &str) -> Result<Value> {
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(1, 1).write_to(&mut bytes, ImageFormat::Png)?;
    let bytes = bytes.into_inner();
    Ok(
        json!({"resource_id":id,"mime_type":"image/png","width":1,"height":1,
        "size":bytes.len(),"sha256":hash(&bytes),"content_base64":STANDARD.encode(bytes)}),
    )
}

pub(super) enum Reply {
    Data(Value),
    Expired,
    Disconnect,
    Unauthorized,
}

fn serve(listener: TcpListener, replies: Vec<Reply>) -> Result<Vec<Value>> {
    let mut requests = Vec::new();
    for reply in replies {
        let (mut socket, _) = listener.accept()?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut reader = BufReader::new(&mut socket);
        let mut first = String::new();
        if reader.read_line(&mut first)? == 0 {
            break;
        }
        assert_eq!(first, "POST /mcp HTTP/1.1\r\n");
        let mut size = None;
        let mut authorized = false;
        let mut version = false;
        for line in reader.by_ref().lines() {
            let line = line?;
            if line.is_empty() {
                break;
            }
            if let Some(length) = line.strip_prefix("Content-Length: ") {
                size = Some(length.parse::<usize>()?);
            }
            authorized |= line == format!("Authorization: Bearer {TOKEN}");
            version |= line == "MCP-Protocol-Version: 2025-03-26";
        }
        assert!(authorized && version);
        let mut body = vec![0; size.ok_or("missing request size")?];
        reader.read_exact(&mut body)?;
        let body: Value = serde_json::from_slice(&body)?;
        assert_eq!(body["method"], "tools/call");
        let params = &body["params"];
        let items = params["arguments"]["items"]
            .as_array()
            .ok_or("missing items")?;
        assert_eq!(items.len(), 1);
        let write = matches!(
            params["name"].as_str(),
            Some("claim_job_step" | "renew_job_step" | "complete_job_step" | "pause_job_step")
        );
        if params["name"] == "stage_job_video_part" {
            let key = items[0]["request_key"]
                .as_str()
                .ok_or("expected part key")?;
            assert!(key.strip_suffix("-0").is_some_and(is_id));
        } else {
            assert_eq!(items[0]["request_key"].as_str().is_some_and(is_id), write);
        }
        requests.push(params.clone());
        let row = match reply {
            Reply::Data(data) => json!({"data":data}),
            Reply::Expired => json!({"code":"lease_expired"}),
            Reply::Disconnect => continue,
            Reply::Unauthorized => {
                socket.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )?;
                continue;
            }
        };
        let response = json!({"jsonrpc":"2.0","id":1,"result":{
            "isError":row.get("code").is_some(),"structuredContent":{"results":[row]}
        }})
        .to_string();
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response.len(),
            response
        )?;
    }
    Ok(requests)
}

pub(super) fn fixture(
    replies: Vec<Reply>,
    execute: impl FnOnce(&mut Config) -> Result<()>,
) -> Result<Vec<Value>> {
    let root = tempfile::tempdir()?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let expected = replies.len();
    let server = thread::spawn(move || serve(listener, replies));
    let mut config = Config {
        dir: root.path().join("worker"),
        url: format!("http://{addr}/mcp"),
        subject: "test-owner".into(),
        device: "test-local".into(),
        token: TOKEN.into(),
        job: Some(JOB.into()),
    };
    let result = execute(&mut config);
    // Unblock accept if the worker rejected an earlier step.
    drop(TcpStream::connect(addr));
    let requests = server.join().map_err(|_| "fixture panicked")??;
    result?;
    assert_eq!(requests.len(), expected);
    for file in config.dir.read_dir()? {
        assert!(!fs::read_to_string(file?.path())?.contains(TOKEN));
    }
    Ok(requests)
}

pub(super) fn item(request: &Value) -> &Value {
    &request["arguments"]["items"][0]
}

#[test]
fn renews_reopens_and_replays_only_the_original_unconfirmed_receipt() -> Result<()> {
    use Reply::Data;
    let input = resource(SOURCE)?;
    let calls = fixture(
        vec![
            Data(claim(15)),
            Data(claim(59)),
            Data(job("running")),
            Data(input.clone()),
            Reply::Disconnect,
            Data(job("succeeded")),
            Data(job("succeeded")),
            Data(resource(OUTPUT)?),
        ],
        |config| {
            assert!(config.once(|| UNIX_EPOCH).is_err());
            assert!(config.dir.join(PENDING).is_file());
            config.subject = "test-other".into();
            assert!(config.once(|| UNIX_EPOCH).is_err());
            config.subject = "test-owner".into();
            let result = config.once(|| UNIX_EPOCH + Duration::from_secs(120))?;
            assert_eq!(result.as_deref(), Some(JOB));
            assert!(!config.dir.join(PENDING).exists());
            assert!(config.dir.read_dir()?.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("confirmed-")
            }));
            Ok(())
        },
    )?;
    let names: Vec<_> = calls
        .iter()
        .map(|call| call["name"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        names,
        [
            "claim_job_step",
            "renew_job_step",
            "get_job",
            "get_resource",
            "complete_job_step",
            "complete_job_step",
            "get_job",
            "get_resource"
        ]
    );
    assert_eq!(
        item(&calls[0])["input"],
        json!({"binding":"pull:test-local","job_id":JOB})
    );
    assert_ne!(
        item(&calls[0])["request_key"],
        item(&calls[1])["request_key"]
    );
    assert_ne!(
        item(&calls[1])["request_key"],
        item(&calls[4])["request_key"]
    );
    assert_eq!(calls[4], calls[5]);
    assert_eq!(
        item(&calls[4])["input"],
        json!({"job_id":JOB, "operation_id":OPERATION,
        "lease_id":LEASE,"content_base64":input["content_base64"]})
    );
    assert_eq!(
        item(&calls[7])["input"],
        json!({"resource_id":OUTPUT,"include_content":true})
    );
    Ok(())
}

#[test]
fn lost_claim_reuses_key_and_an_empty_queue_does_no_work() -> Result<()> {
    let calls = fixture(
        vec![Reply::Disconnect, Reply::Data(Value::Null)],
        |config| {
            config.job = None;
            assert!(config.once(|| UNIX_EPOCH).is_err());
            assert!(config.once(|| UNIX_EPOCH)?.is_none());
            assert!(!config.dir.join(PENDING).exists());
            Ok(())
        },
    )?;
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        item(&calls[0])["input"],
        json!({"binding":"pull:test-local"})
    );
    Ok(())
}

#[test]
fn rejects_unauthorized_expired_wrong_target_and_invalid_resource() -> Result<()> {
    let mut unsupported = claim(55);
    unsupported["node"]["capability"] = json!("video.generate");
    let mut damaged = resource(SOURCE)?;
    damaged["content_base64"] = json!("not-an-image");
    for replies in [
        vec![Reply::Unauthorized],
        vec![Reply::Data(claim(0))],
        vec![Reply::Data(claim(5)), Reply::Expired],
        vec![Reply::Data(unsupported)],
        vec![
            Reply::Data(claim(55)),
            Reply::Data(job("running")),
            Reply::Data(damaged),
        ],
    ] {
        let calls = fixture(replies, |config| {
            assert!(config.once(|| UNIX_EPOCH).is_err());
            Ok(())
        })?;
        assert!(calls.iter().all(|call| call["name"] != "complete_job_step"));
    }
    Ok(())
}

#[test]
fn rejects_nonlocal_targets_and_shared_or_changed_state() -> Result<()> {
    fixture(vec![], |config| {
        let saved = config.url.clone();
        for url in [
            "http://example.org:18093/mcp",
            "http://127.0.0.1:80@other/mcp",
            "http://127.0.0.1:80/mcp?q=test",
            "http://localhost:80/mcp",
        ] {
            config.url = url.into();
            assert!(config.validate().is_err());
        }
        config.url = saved;
        let journal = Journal::open(config)?;
        assert!(Journal::open(config).is_err());
        drop(journal);
        config.token.push('x');
        assert!(Journal::open(config).is_err());
        config.device = "production".into();
        assert!(config.validate().is_err());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn redelivery_checks_previous_payload_before_creating_another_receipt() -> Result<()> {
    let mut reissued = claim(59);
    reissued["lease_id"] = json!("66666666-6666-4666-8666-666666666666");
    let mut changed = resource(SOURCE)?;
    // Different valid PNG, same resource ID.
    let mut data = Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(1, 1).write_to(&mut data, ImageFormat::Png)?;
    let bytes = data.into_inner();
    changed["size"] = json!(bytes.len());
    changed["sha256"] = json!(hash(&bytes));
    changed["content_base64"] = json!(STANDARD.encode(&bytes));
    let calls = fixture(
        vec![
            Reply::Data(claim(59)),
            Reply::Data(job("running")),
            Reply::Data(resource(SOURCE)?),
            Reply::Expired,
            Reply::Data(reissued),
            Reply::Data(job("running")),
            Reply::Data(changed),
        ],
        |config| {
            for _ in 0..2 {
                assert!(config.once(|| UNIX_EPOCH).is_err());
                assert!(!config.dir.join(PENDING).exists());
            }
            Ok(())
        },
    )?;
    assert_eq!(
        calls
            .iter()
            .filter(|c| c["name"] == "complete_job_step")
            .count(),
        1
    );
    Ok(())
}
