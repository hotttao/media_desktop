//! Verify the chain selected by Mihomo for an actual CONNECT from this process.
//! The test connection has no user data and is dropped before Chrome starts.
use super::site::Site;
use crate::config::Node;
use browser_lifecycle::ProxyFailure;
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

mod isolated;
pub(super) struct Active {
    pub listener: SocketAddr,
    core: Option<isolated::Core>,
}

impl Active {
    pub fn alive(&mut self) -> bool {
        self.core.as_mut().is_none_or(|p| p.alive())
    }
}

// A 200 response only acknowledges the local CONNECT. Some Mihomo transports
// publish their connection after dialing the upstream, which may take seconds.
const PROBE_BUDGET: Duration = Duration::from_secs(12);

struct Prepared {
    node: Node,
    address: SocketAddr,
    secret: String,
    core: Option<isolated::Core>,
}

pub(super) fn connect(
    root: &Path,
    route: crate::clash::Route,
    site: Site,
) -> Result<Active, ProxyFailure> {
    let mut prepared = match route {
        crate::clash::Route::Listener(node) => {
            manual(root, node).map_err(|_| ProxyFailure::Controller)?
        }
        crate::clash::Route::Managed { core, proxy } => {
            isolated::start(root, &core, proxy).map_err(|_| ProxyFailure::Unavailable)?
        }
    };
    verify_tunnel(
        &prepared.node,
        site,
        prepared.core.is_some(),
        PROBE_BUDGET,
        |local, timeout| {
            if prepared.core.as_mut().is_some_and(|core| !core.alive()) {
                return Err(ProxyFailure::Unavailable);
            }
            let body = connections(prepared.address, &prepared.secret, timeout)
                .map_err(|_| ProxyFailure::Controller)?;
            chain_ready(&body, local, &prepared.node, site)
        },
    )?;
    if prepared.core.as_mut().is_some_and(|core| !core.alive()) {
        return Err(ProxyFailure::Unavailable);
    }
    Ok(Active {
        listener: prepared.node.listener,
        core: prepared.core,
    })
}

fn manual(root: &Path, node: Node) -> io::Result<Prepared> {
    let control = root.join("mihomo.json");
    if !control
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() < 4096)
    {
        return Err(io::Error::other("invalid manual controller"));
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Controller {
        address: SocketAddr,
        #[serde(default)]
        secret: String,
    }
    let Controller { address, secret } = serde_json::from_slice(&fs::read(control)?)?;
    if !address.ip().is_loopback()
        || address.port() == 0
        || address == node.listener
        || !secret
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'"' | b'\\'))
    {
        return Err(io::Error::other("invalid manual controller"));
    }
    Ok(Prepared {
        node,
        address,
        secret,
        core: None,
    })
}

fn tunnel(node: &Node, site: Site, deadline: Instant) -> io::Result<TcpStream> {
    let timeout = || {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok::<_, io::Error>(remaining.min(Duration::from_secs(4)))
    };
    let mut probe = TcpStream::connect_timeout(&node.listener, timeout()?)?;
    probe.set_write_timeout(Some(timeout()?))?;
    write!(
        probe,
        "CONNECT {0}:443 HTTP/1.1\r\nHost: {0}:443\r\n\r\n",
        site.host
    )?;
    let mut status = String::new();
    use std::io::Read;
    let mut response = BufReader::new(&probe).take(8192);
    probe.set_read_timeout(Some(timeout()?))?;
    response.read_line(&mut status)?;
    if !status.starts_with("HTTP/1.") || status.split_whitespace().nth(1) != Some("200") {
        return Err(io::Error::other("proxy rejected CONNECT"));
    }
    loop {
        status.clear();
        probe.set_read_timeout(Some(timeout()?))?;
        if response.read_line(&mut status)? == 0 {
            return Err(io::Error::other("incomplete CONNECT response"));
        }
        if status == "\r\n" || status == "\n" {
            break;
        }
    }
    probe.set_nonblocking(true)?;
    Ok(probe)
}

fn verify_tunnel(
    node: &Node,
    site: Site,
    mut allow_redial: bool,
    budget: Duration,
    mut check: impl FnMut(SocketAddr, Duration) -> Result<bool, ProxyFailure>,
) -> Result<(), ProxyFailure> {
    let deadline = Instant::now() + budget;
    loop {
        let probe = tunnel(node, site, deadline).map_err(|err| match err.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => ProxyFailure::Timeout,
            _ => ProxyFailure::Unavailable,
        })?;
        let local = probe.local_addr().map_err(|_| ProxyFailure::Unavailable)?;
        match await_chain(&probe, deadline, |timeout| check(local, timeout))? {
            Tunnel::Verified => return Ok(()),
            // Only redial the same isolated endpoint after an early disconnect.
            // Never retry an observed mismatch or controller failure.
            Tunnel::Closed if allow_redial => allow_redial = false,
            Tunnel::Closed => return Err(ProxyFailure::TunnelClosed),
        }
    }
}
enum Tunnel {
    Verified,
    Closed,
}
fn await_chain(
    probe: &TcpStream,
    deadline: Instant,
    mut check: impl FnMut(Duration) -> Result<bool, ProxyFailure>,
) -> Result<Tunnel, ProxyFailure> {
    let mut delay = Duration::from_millis(50);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(ProxyFailure::Timeout);
        }
        let ready = check(remaining.min(Duration::from_secs(2)));
        if Instant::now() >= deadline {
            return Err(ProxyFailure::Timeout);
        }
        let ready = ready?;
        // A failed dial may close the tunnel after acknowledging CONNECT.
        match probe.peek(&mut [0; 1]) {
            Ok(0) if !ready => return Ok(Tunnel::Closed),
            Ok(0) => return Err(ProxyFailure::TunnelClosed),
            Err(e) if e.kind() != io::ErrorKind::WouldBlock => {
                if ready {
                    return Err(ProxyFailure::TunnelClosed);
                }
                return Ok(Tunnel::Closed);
            }
            _ => {}
        }
        if ready {
            return Ok(Tunnel::Verified);
        }
        std::thread::sleep(delay.min(deadline.saturating_duration_since(Instant::now())));
        delay = (delay * 2).min(Duration::from_millis(800));
    }
}

fn connections(address: SocketAddr, secret: &str, timeout: Duration) -> io::Result<Value> {
    #[cfg(windows)]
    let mut cmd = Command::new(super::system_tool("curl.exe")?);
    #[cfg(not(windows))]
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.env_clear()
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--noproxy",
            "*",
            "--max-time",
            &format!("{:.3}", timeout.as_secs_f64().max(0.001)),
            "--max-filesize",
            "8388608",
            "--config",
            "-",
        ])
        .arg(format!("http://{address}/connections"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take()
        && !secret.is_empty()
    {
        writeln!(stdin, "header = \"Authorization: Bearer {secret}\"")?;
    }
    let response = child.wait_with_output()?;
    if !response.status.success() {
        return Err(io::Error::other("proxy controller unavailable"));
    }
    Ok(serde_json::from_slice(&response.stdout)?)
}

fn chain_ready(
    body: &Value,
    local: SocketAddr,
    node: &Node,
    site: Site,
) -> Result<bool, ProxyFailure> {
    let items = match body.get("connections") {
        Some(Value::Null) => return Ok(false),
        Some(Value::Array(items)) => items,
        _ => return Err(ProxyFailure::Controller),
    };
    let mut matching = items.iter().filter(|c| {
        let meta = &c["metadata"];
        meta["sourceIP"] == local.ip().to_string()
            && meta["sourcePort"].as_str().and_then(|p| p.parse().ok()) == Some(local.port())
            && meta["host"] == site.host
            && meta["destinationPort"] == "443"
            && meta["inboundPort"].as_str().and_then(|p| p.parse().ok())
                == Some(node.listener.port())
    });
    let Some(connection) = matching.next() else {
        return Ok(false);
    };
    if matching.next().is_some()
        || connection["chains"]
            .as_array()
            .and_then(|chain| chain.first())
            .is_none_or(|first| first != &node.name)
    {
        return Err(ProxyFailure::Mismatch);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn matches_chain(body: &Value, local: SocketAddr, node: &Node, site: Site) -> bool {
        chain_ready(body, local, node, site) == Ok(true)
    }

    #[test]
    fn distinguishes_concurrent_listeners_and_rejects_a_changed_node() -> io::Result<()> {
        let Some(site) = Site::from_key("doubao") else {
            panic!("missing site")
        };
        let node = Node {
            node_ref: "a".into(),
            name: "Node A".into(),
            listener: SocketAddr::from(([127, 0, 0, 1], 18101)),
        };
        let local = SocketAddr::from(([127, 0, 0, 1], 22222));
        let a = json!({"metadata":{"sourceIP":"127.0.0.1","sourcePort":"22222","host":site.host,"destinationPort":"443","inboundPort":"18101"},"chains":["Node A"]});
        assert_eq!(
            chain_ready(&json!({"connections":null}), local, &node, site),
            Ok(false)
        );
        assert_eq!(
            chain_ready(&json!({"connections":[]}), local, &node, site),
            Ok(false)
        );
        assert_eq!(
            chain_ready(&json!({}), local, &node, site),
            Err(ProxyFailure::Controller)
        );
        assert_eq!(
            chain_ready(&json!({"connections":[a,a]}), local, &node, site),
            Err(ProxyFailure::Mismatch)
        );
        let mut b = a.clone();
        b["metadata"]["inboundPort"] = json!("18102");
        b["chains"] = json!(["Node B"]);
        assert!(matches_chain(
            &json!({"connections":[a,b]}),
            local,
            &node,
            site
        ));
        assert!(!matches_chain(
            &json!({"connections":[a,a]}),
            local,
            &node,
            site
        ));
        assert!(!matches_chain(
            &json!({"connections":[b]}),
            local,
            &node,
            site
        ));
        for key in [
            "sourceIP",
            "sourcePort",
            "host",
            "destinationPort",
            "inboundPort",
        ] {
            let mut bad = a.clone();
            bad["metadata"][key] = json!("wrong");
            assert!(!matches_chain(
                &json!({"connections":[bad]}),
                local,
                &node,
                site
            ));
        }
        let mut bad = a.clone();
        bad["chains"] = json!(["DIRECT"]);
        assert_eq!(
            chain_ready(&json!({"connections":[bad]}), local, &node, site),
            Err(ProxyFailure::Mismatch)
        );
        assert!(!matches_chain(
            &json!({"connections":[bad]}),
            local,
            &node,
            site
        ));
        Ok(())
    }

    #[test]
    fn pending_registration_can_succeed_but_mismatch_and_timeout_are_terminal() -> io::Result<()> {
        let socket = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let probe = TcpStream::connect(socket.local_addr()?)?;
        let (peer, _) = socket.accept()?;
        probe.set_nonblocking(true)?;
        let limit = || Instant::now() + Duration::from_secs(2);
        let mut count = 0;
        assert!(matches!(
            await_chain(&probe, limit(), |_| {
                count += 1;
                Ok(count == 2)
            }),
            Ok(Tunnel::Verified)
        ));
        assert_eq!(count, 2);
        for failure in [ProxyFailure::Mismatch, ProxyFailure::Controller] {
            let mut count = 0;
            assert_eq!(
                await_chain(&probe, limit(), |_| {
                    count += 1;
                    Err(failure)
                })
                .err(),
                Some(failure)
            );
            assert_eq!(count, 1);
        }
        assert_eq!(
            await_chain(&probe, Instant::now(), |_| panic!("expired")).err(),
            Some(ProxyFailure::Timeout)
        );
        drop(peer);
        Ok(())
    }

    #[test]
    fn early_disconnect_can_only_redial_once_on_same_listener() -> crate::AppResult {
        use std::net::TcpListener;
        let socket = TcpListener::bind(("127.0.0.1", 0))?;
        let node = Node {
            node_ref: "test".into(),
            name: "test".into(),
            listener: socket.local_addr()?,
        };
        let site = Site::from_key("doubao").ok_or("missing site")?;
        let responder = std::thread::spawn(move || -> io::Result<TcpListener> {
            for _ in 0..2 {
                let (mut peer, _) = socket.accept()?;
                peer.set_read_timeout(Some(Duration::from_secs(2)))?;
                let mut reader = BufReader::new(&peer);
                let mut line = String::new();
                while reader.read_line(&mut line)? > 0 && line != "\r\n" {
                    line.clear();
                }
                peer.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
            }
            Ok(socket)
        });
        let mut ports = std::collections::HashSet::new();
        let result = verify_tunnel(&node, site, true, Duration::from_secs(2), |addr, _| {
            ports.insert(addr.port());
            Ok(false)
        });
        assert_eq!(result, Err(ProxyFailure::TunnelClosed));
        assert_eq!(ports.len(), 2);
        let socket = responder.join().map_err(|_| "listener failed")??;
        socket.set_nonblocking(true)?;
        assert_eq!(
            socket.accept().err().map(|e| e.kind()),
            Some(io::ErrorKind::WouldBlock)
        );
        Ok(())
    }
}
