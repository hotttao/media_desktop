//! Catalog's stateless MCP endpoint. Never interpolate secrets into arguments
//! or propagate response bodies, stderr or raw JSON diagnostics to the CLI.
use super::{Config, Failure, Result};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

impl Config {
    pub(super) fn call(&self, tool: &str, input: Value, key: Option<&str>) -> Result<Value> {
        let mut item = json!({"input":input});
        if let Some(key) = key {
            item["request_key"] = json!(key);
        }
        let request = json!({
            "jsonrpc":"2.0", "id":1, "method":"tools/call",
            "params":{"name":tool, "arguments":{"items":[item]}}
        });
        // curl parses a double-quoted config value. The inner JSON is emitted
        // on one line and starts with '{', never a file reference.
        let quoted = serde_json::to_string(&request.to_string())?;
        let mut child = Command::new("/usr/bin/curl")
            .env_clear()
            .args([
                "--disable",
                "--silent",
                "--noproxy",
                "*",
                "--proto",
                "=http",
                "--max-redirs",
                "0",
                "--connect-timeout",
                "2",
                "--max-time",
                "10",
                "--max-filesize",
                "4194304",
                "--http1.1",
                "--write-out",
                "\\n%{http_code}",
                "-H",
                "Content-Type: application/json",
                "-H",
                "Accept: application/json, text/event-stream",
                "-H",
                "MCP-Protocol-Version: 2025-03-26",
                "-H",
                "Expect:",
                "--config",
                "-",
                "--url",
                &self.url,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let sent = {
            let mut stdin = child.stdin.take().ok_or("missing Catalog input pipe")?;
            writeln!(
                stdin,
                "header = \"Authorization: Bearer {}\"\ndata-binary = {quoted}",
                self.token
            )
        };
        let response = child.wait_with_output()?;
        if sent.is_err() || !response.status.success() {
            return Err(Box::new(Failure::Disconnected));
        }
        if [b"\n502", b"\n503", b"\n504"]
            .iter()
            .any(|suffix| response.stdout.ends_with(*suffix))
        {
            return Err(Box::new(Failure::Disconnected));
        }
        let body = response
            .stdout
            .strip_suffix(b"\n200")
            .ok_or("Catalog HTTP request rejected")?;
        let reply: Value =
            serde_json::from_slice(body).map_err(|_| "invalid Catalog JSON response")?;
        if reply["jsonrpc"] != "2.0" || reply["id"] != 1 || reply.get("error").is_some() {
            return Err("Catalog RPC failed or unauthorized".into());
        }
        let result = &reply["result"];
        let rows = result["structuredContent"]["results"]
            .as_array()
            .filter(|rows| rows.len() == 1)
            .ok_or("missing single Catalog result")?;
        let row = &rows[0];
        if row["code"] == "lease_expired" || row["code"] == "job_state_conflict" {
            return Err(Box::new(Failure::LostLease));
        }
        if tool == "complete_job_step"
            && (row["code"] == "invalid_input" || row["code"] == "reference_conflict")
        {
            return Err(Box::new(Failure::InvalidVideo));
        }
        if result["isError"] == true || row.get("code").is_some() {
            return Err("Catalog tool rejected request".into());
        }
        Ok(row
            .get("data")
            .ok_or("missing Catalog result data")?
            .clone())
    }
}
