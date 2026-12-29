use super::{Api, Failure, Session, field};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::digest::{SHA256, digest};
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const CLIENT: &str = "media-desktop";
const PATH: &str = "/oauth/callback";

fn random() -> Result<String, Failure> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| Failure::Offline)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn callback(request: &str, host: &str, state: &str, issuer: &str) -> Option<String> {
    let mut lines = request.split("\r\n");
    let query = lines
        .next()?
        .strip_prefix("GET ")?
        .strip_suffix(" HTTP/1.1")?
        .strip_prefix(PATH)?
        .strip_prefix('?')?;
    if query.contains(['#', ' ']) {
        return None;
    }
    let mut hosts = lines
        .take_while(|s| !s.is_empty())
        .filter_map(|line| line.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("host"));
    if hosts.next()?.1.trim() != host || hosts.next().is_some() {
        return None;
    }
    let mut fields = std::collections::HashMap::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if fields.insert(key, value).is_some() {
            return None;
        }
    }
    if fields.get("state")? != state || fields.get("iss")? != issuer || fields.contains_key("error")
    {
        return None;
    }
    let code = fields.get("code")?;
    (!code.is_empty() && code.len() <= 2048).then(|| code.to_string())
}

fn receive(stream: &mut TcpStream, host: &str, state: &str, issuer: &str) -> Option<String> {
    stream
        .set_read_timeout(Some(Duration::from_millis(400)))
        .ok()?;
    let mut buf = [0; 8192];
    let mut n = 0;
    let end = Instant::now() + Duration::from_millis(600);
    while Instant::now() < end {
        let read = stream.read(&mut buf[n..]).ok()?;
        if read == 0 {
            return None;
        }
        n += read;
        if buf[..n].windows(4).any(|s| s == b"\r\n\r\n") {
            return callback(std::str::from_utf8(&buf[..n]).ok()?, host, state, issuer);
        }
    }
    None
}

fn open(url: &str) -> Result<std::process::Child, Failure> {
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(windows)]
    let mut cmd = {
        let mut command = Command::new(
            crate::browsers::system_tool("rundll32.exe").map_err(|_| Failure::Offline)?,
        );
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Failure::Offline)
}

impl Api {
    pub(super) fn authorize(&self, cancel: &AtomicBool) -> Result<Session, Failure> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| Failure::Offline)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| Failure::Offline)?;
        let host = listener
            .local_addr()
            .map_err(|_| Failure::Offline)?
            .to_string();
        let redirect = format!("http://{host}{PATH}");
        let state = random()?;
        let verifier = random()?;
        let challenge = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()));
        let mut url = url::Url::parse(&format!("{}/api/desktop/authorize", self.origin))
            .map_err(|_| Failure::Rejected)?;
        url.query_pairs_mut()
            .append_pair("client_id", CLIENT)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect)
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        let mut opener = open(url.as_str())?;
        let deadline = Instant::now() + Duration::from_secs(180);
        let code = loop {
            if let Ok(Some(status)) = opener.try_wait()
                && !status.success()
            {
                return Err(Failure::Offline);
            }
            if Instant::now() >= deadline || cancel.load(Ordering::Acquire) {
                return Err(Failure::Rejected);
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let code = receive(&mut stream, &host, &state, &self.origin);
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
                    let (status, text) = if code.is_some() {
                        ("200 OK", "已收到授权，请返回 Media Desktop 查看登录结果。")
                    } else {
                        ("400 Bad Request", "回调无效。")
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{text}"
                    );
                    if let Some(code) = code {
                        break code;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(80))
                }
                Err(_) => return Err(Failure::Offline),
            }
        };
        drop(listener);
        if cancel.load(Ordering::Acquire) {
            return Err(Failure::Rejected);
        }
        let body = json!({
            "grant_type":"authorization_code",
            "client_id":CLIENT,
            "code":code,
            "redirect_uri":redirect,
            "code_verifier":verifier,
        });
        let reply = self.post("token", None, body)?;
        if reply["token_type"] != "Bearer" {
            return Err(Failure::Rejected);
        }
        let ttl = reply["expires_in"]
            .as_u64()
            .filter(|s| *s > 0 && *s <= 3600)
            .ok_or(Failure::Rejected)?;
        Ok(Session {
            token: field(&reply, "access_token")?,
            user: field(&reply, "user_id")?,
            name: field(&reply, "username")?,
            expires: Instant::now() + Duration::from_secs(ttl),
        })
    }
}

#[test]
fn callback_requires_exact_host_path_state_and_issuer() {
    let host = "127.0.0.1:12345";
    let valid = "GET /oauth/callback?code=test&state=expected&iss=https%3A%2F%2Fexample.org HTTP/1.1\r\nHost: 127.0.0.1:12345\r\n\r\n";
    let check = |s: &str| callback(s, host, "expected", "https://example.org");
    assert_eq!(check(valid).as_deref(), Some("test"));
    for (k, v) in [
        ("expected", "wrong"),
        ("example.org", "other.example"),
        ("callback", "callback/"),
        ("12345", "12346"),
        ("code=test", "code=A&code=B"),
        ("Host:", "Host: other\r\nHost:"),
        ("GET", "POST"),
    ] {
        assert_eq!(check(&valid.replace(k, v)), None);
    }
}

#[test]
fn gateway_callback_requires_the_exact_loopback_issuer() {
    let request = "GET /oauth/callback?code=one&state=ok&iss=http%3A%2F%2F127.0.0.1%3A18000 HTTP/1.1\r\nHost: 127.0.0.1:42345\r\n\r\n";
    let check = |s: &str| callback(s, "127.0.0.1:42345", "ok", super::LOCAL_GATEWAY);
    assert_eq!(check(request).as_deref(), Some("one"));
    for other in ["18001", "18000%2F", "18000%40example.org"] {
        assert!(check(&request.replace("18000", other)).is_none());
    }
}
