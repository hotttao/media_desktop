use super::*;
use crate::catalog::tests::{
    Reply::{Data, Disconnect, Expired},
    fixture, item,
};
use std::fs;
const JOB: &str = "11111111-1111-4111-8111-111111111111";
const OP: &str = "22222222-2222-4222-8222-222222222222";
const LEASE: &str = "33333333-3333-4333-8333-333333333333";
const DEF: &str = "44444444-4444-4444-8444-444444444444";
const OUTPUT: &str = "55555555-5555-4555-8555-555555555555";

fn worker(c: &Config) -> Result<Worker> {
    let journal = Journal::open(c)?;
    Ok(Worker {
        journal,
        timer: None,
        config: Config {
            url: c.url.clone(),
            subject: c.subject.clone(),
            dir: c.dir.clone(),
            device: c.device.clone(),
            token: c.token.clone(),
            job: c.job.clone(),
        },
    })
}

fn task() -> Value {
    json!({"job_id":JOB,"operation_id":OP,"lease_id":LEASE,"reconcile":false,
    "inputs":{},"node":{"key":"invoke","binding":"pull:test-local","prompt":"blue cup",
      "capability":"chatgpt.image","definition_id":DEF,"interactive_image":true}})
}
fn complete() -> Value {
    json!({"status":"succeeded","job_id":JOB,"outputs":{"image":OUTPUT},"steps":[
       {"operation_id":OP,"binding":"pull:test-local","node_key":"invoke","capability":"chatgpt.image","status":"succeeded","outputs":{"image":OUTPUT}}]})
}
fn png() -> Result<Vec<u8>> {
    let mut buf = Cursor::new(vec![]);
    image::DynamicImage::new_rgba8(1, 1).write_to(&mut buf, ImageFormat::Png)?;
    Ok(buf.into_inner())
}

#[test]
fn replay_after_disconnect_and_restart_only_uses_original_bytes_and_key() -> Result<()> {
    let reqs = fixture(
        vec![
            Disconnect,
            Data(task()),
            Data(task()),
            Disconnect,
            Data(complete()),
        ],
        |c| {
            let mut w = worker(c)?;
            assert!(w.claim().is_err());
            let a = w.claim()?.ok_or("missing assignment")?;
            assert!(a.references.is_empty());
            assert_eq!(a.prompt, "blue cup");
            assert!(w.deliver(&"1".repeat(64), &png()?).is_err());
            assert!(w.deliver(&a.origin, b"bad").is_err());
            let bytes = png()?;
            assert!(w.deliver(&a.origin, &bytes).is_err());
            drop(w);
            let mut retry = worker(c)?;
            assert!(retry.deliver(&a.origin, b"changed").is_err());
            assert_eq!(retry.deliver(&a.origin, &bytes)?, OUTPUT);
            assert_eq!(retry.deliver(&a.origin, &bytes)?, OUTPUT);
            assert!(retry.deliver(&a.origin, b"changed").is_err());
            assert!(!c.dir.join(PENDING).exists());
            for file in c.dir.read_dir()? {
                assert!(!fs::read_to_string(file?.path())?.contains("blue cup"));
            }
            Ok(())
        },
    )?;
    assert_eq!(reqs[0], reqs[1]);
    assert_eq!(reqs[3], reqs[4]);
    assert_eq!(item(&reqs[3])["input"]["evidence_kind"], "user_selection");
    Ok(())
}

#[test]
fn lost_record_blocks_redelivery_untrusted_claims_and_auto_submission() -> Result<()> {
    let mut v = task();
    v["reconcile"] = json!(true);
    let calls = fixture(
        vec![Data(v), Data(json!({"job_id":JOB,"status":"paused"}))],
        |c| {
            let mut w = worker(c)?;
            assert!(w.claim().is_err());
            assert!(!c.dir.join(PENDING).exists());
            for (k, v) in [
                ("binding", json!("pull:other")),
                ("interactive_image", json!(false)),
                ("prompt", json!("  ")),
                ("capability", json!("builtin.copy")),
            ] {
                let mut t = task();
                t["node"][k] = v;
                assert!(Ticket::check(c, &t).is_err());
            }
            let mut t = task();
            t["inputs"] = json!({"image_02":DEF});
            assert!(Ticket::check(c, &t).is_err());
            Ok(())
        },
    )?;
    assert_eq!(calls[1]["name"], "pause_job_step");
    Ok(())
}

#[test]
fn ordered_refs_are_lease_bound_and_cancellation_rejects_late_result() -> Result<()> {
    let mut t = task();
    t["inputs"] = json!({"image_02":OUTPUT,"image_01":DEF});
    let bytes = png()?;
    let resource = |id: &str| json!({"resource_id":id,"definition_id":DEF,"size":bytes.len(),"mime_type":"image/png","sha256":hash(&bytes),"content_base64":STANDARD.encode(&bytes)});
    let calls = fixture(
        vec![
            Data(t.clone()),
            Data(t),
            Data(resource(DEF)),
            Data(resource(OUTPUT)),
            Expired,
            Expired,
            Data(Value::Null),
        ],
        |c| {
            let mut w = worker(c)?;
            let a = w.claim()?.ok_or("missing assignment")?;
            assert_eq!(a.references, vec![bytes.clone(), bytes.clone()]);
            assert!(w.deliver(&a.origin, &bytes).is_err());
            assert!(w.claim()?.is_none());
            assert!(w.deliver(&a.origin, &bytes).is_err());
            Ok(())
        },
    )?;
    for (i, id) in [(2, DEF), (3, OUTPUT)] {
        assert_eq!(item(&calls[i])["input"]["resource_id"], id);
        assert_eq!(item(&calls[i])["input"]["lease"]["lease_id"], LEASE);
    }
    assert_eq!(item(&calls[6])["input"]["job_id"], JOB);
    Ok(())
}
