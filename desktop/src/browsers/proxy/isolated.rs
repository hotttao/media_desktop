//! A separate local Mihomo instance pins one session to one concrete node.
//! No changes to the user's running controller, routing rules or selected group.
use super::{Node, Prepared};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) struct Core {
    child: Child,
    _work: Work,
}

impl Core {
    pub(super) fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Work(PathBuf);
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unavailable() -> io::Error {
    io::Error::other("isolated proxy not ready")
}

pub(super) fn start(root: &Path, program: &Path, mut proxy: Value) -> io::Result<Prepared> {
    // Give the single upstream a fixed internal name. User labels are not rules.
    const NAME: &str = "MediaDesktopExit";
    proxy["name"] = json!(NAME);
    let http = TcpListener::bind(("127.0.0.1", 0))?;
    let api = TcpListener::bind(("127.0.0.1", 0))?;
    let listener = http.local_addr()?;
    let control = api.local_addr()?;
    let secret = uuid::Uuid::new_v4().simple().to_string();
    let payload = serde_json::to_vec(&json!({
        "port":listener.port(), "bind-address":"127.0.0.1", "allow-lan":false,
        "mode":"rule", "external-controller":control.to_string(), "secret":secret,
        "log-level":"silent", "ipv6":false, "proxies":[proxy],
        "rules":["MATCH,MediaDesktopExit"],"profile":{"store-selected":false}
    }))?;
    if payload.len() > 65536 {
        return Err(unavailable());
    }
    let dir = root.join(format!(".mihomo-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir(&dir)?;
    let work = Work(dir);
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .current_dir(&work.0)
        .env("HOME", &work.0)
        .arg("-d")
        .arg(&work.0)
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        if let Some(system) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", system);
        }
    }
    drop((api, http));
    let mut core = Core {
        child: cmd.spawn()?,
        _work: work,
    };
    core.child
        .stdin
        .take()
        .ok_or_else(unavailable)?
        .write_all(&payload)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while core.alive() && Instant::now() < deadline {
        if TcpStream::connect_timeout(&control, Duration::from_millis(100)).is_ok()
            && TcpStream::connect_timeout(&listener, Duration::from_millis(100)).is_ok()
        {
            let node = Node {
                node_ref: String::new(),
                name: NAME.into(),
                listener,
            };
            return Ok(Prepared {
                node,
                address: control,
                secret,
                core: Some(core),
            });
        }
        thread::sleep(Duration::from_millis(45));
    }
    Err(unavailable())
}
#[cfg(test)]
mod tests {
    use super::super::{Site, connect};
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read},
        net::SocketAddr,
    };

    // Local CONNECT stand-in. Never resolves or contacts the requested host.
    fn upstream(label: u8) -> io::Result<(Value, thread::JoinHandle<io::Result<()>>)> {
        let socket = TcpListener::bind(("127.0.0.1", 0))?;
        let port = socket.local_addr()?.port();
        let task = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = socket.accept()?;
                stream.set_read_timeout(Some(Duration::from_secs(4)))?;
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line)?;
                assert!(line.starts_with("CONNECT test.invalid:443 "));
                loop {
                    line.clear();
                    if reader.read_line(&mut line)? == 0 || line == "\r\n" {
                        break;
                    }
                }
                stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
                if stream.read(&mut [0u8; 1])? == 1 {
                    stream.write_all(&[label])?;
                }
            }
            Ok(())
        });
        Ok((
            json!({"name":"Mock", "type":"http","server":"127.0.0.1","port":port}),
            task,
        ))
    }

    fn check(port: SocketAddr) -> io::Result<u8> {
        let mut stream = TcpStream::connect_timeout(&port, Duration::from_secs(2))?;
        stream.set_read_timeout(Some(Duration::from_secs(4)))?;
        stream.write_all(b"CONNECT test.invalid:443 HTTP/1.1\r\nHost: test.invalid:443\r\n\r\n")?;
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        while reader.read_line(&mut line)? > 0 && line != "\r\n" {
            line.clear();
        }
        stream.write_all(b"A")?;
        let mut response = [0u8; 1];
        stream.read_exact(&mut response)?;
        Ok(response[0])
    }

    #[test]
    #[ignore = "needs a local Mihomo binary, two loopback upstreams and curl"]
    fn concurrent_local_routes() -> crate::AppResult {
        let program = crate::clash::executable().ok_or("no Mihomo")?;
        let root = tempfile::tempdir()?;
        let site = Site {
            key: "test",
            host: "test.invalid",
            origin: "https://test.invalid",
            home: "https://test.invalid/",
        };
        let (one, a) = upstream(1)?;
        let (two, b) = upstream(2)?;
        let open = |proxy| {
            connect(
                root.path(),
                crate::clash::Route::Managed {
                    core: program.clone(),
                    proxy,
                },
                site,
            )
            .map_err(|e| format!("proxy failed: {e:?}"))
        };
        let first = open(one)?;
        let second = open(two)?;
        assert_ne!(first.listener, second.listener);
        assert_eq!(check(second.listener)?, 2);
        let address = second.listener;
        drop(second);
        assert!(TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err());
        assert_eq!(check(first.listener)?, 1);
        drop(first);
        a.join().map_err(|_| "first stand-in failed")??;
        b.join().map_err(|_| "second stand-in failed")??;
        assert_eq!(fs::read_dir(root.path())?.count(), 0);
        Ok(())
    }
}
