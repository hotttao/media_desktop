//! Verify the chain selected by Mihomo for an actual CONNECT from this process.
//! The test connection has no user data and is dropped before Chrome starts.
use super::site::Site;
use crate::config::Node;
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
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

pub(super) fn connect(root: &Path, route: crate::clash::Route, site: Site) -> io::Result<Active> {
    match route {
        crate::clash::Route::Listener(node) if verify(root, &node, site)? => Ok(Active {
            listener: node.listener,
            core: None,
        }),
        crate::clash::Route::Managed { core, proxy } => isolated::start(root, &core, proxy, site),
        _ => Err(io::Error::other("unverified route")),
    }
}

fn verify(root: &Path, node: &Node, site: Site) -> io::Result<bool> {
    let control = root.join("mihomo.json");
    if !control
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() < 4096)
    {
        return Ok(false);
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
        return Ok(false);
    }
    probe_chain(node, site, address, &secret)
}

fn probe_chain(node: &Node, site: Site, address: SocketAddr, secret: &str) -> io::Result<bool> {
    let timeout = Duration::from_secs(4);
    let mut probe = TcpStream::connect_timeout(&node.listener, timeout)?;
    probe.set_read_timeout(Some(timeout))?;
    probe.set_write_timeout(Some(timeout))?;
    let local = probe.local_addr()?;
    write!(
        probe,
        "CONNECT {0}:443 HTTP/1.1\r\nHost: {0}:443\r\n\r\n",
        site.host
    )?;
    let mut status = String::new();
    use std::io::Read;
    BufReader::new(&probe).take(256).read_line(&mut status)?;
    if !status.starts_with("HTTP/1.") || status.split_whitespace().nth(1) != Some("200") {
        return Ok(false);
    }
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
            "2",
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
        return Ok(false);
    }
    let body: Value = serde_json::from_slice(&response.stdout)?;
    Ok(matches_chain(&body, local, node, site))
}

fn matches_chain(body: &Value, local: SocketAddr, node: &Node, site: Site) -> bool {
    let Some(items) = body["connections"].as_array() else {
        return false;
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
        return false;
    };
    matching.next().is_none()
        && connection["chains"]
            .as_array()
            .and_then(|chain| chain.first())
            .is_some_and(|first| first == &node.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        assert!(!matches_chain(
            &json!({"connections":[bad]}),
            local,
            &node,
            site
        ));
        Ok(())
    }
}
