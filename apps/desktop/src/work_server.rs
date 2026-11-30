//! Work-record MCP bridge for external execution hosts. No execution tools.
use anyhow::{Result, ensure};
use forge_core::Store;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    path::Path,
};

pub fn dispatch(store: &Store, work: &str, request: &Value) -> Value {
    let id = &request["id"];
    let result = match request["method"].as_str().unwrap_or("") {
        "initialize" => {
            json!({"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"forge-work","version":env!("CARGO_PKG_VERSION")},"instructions":crate::host::GUIDANCE})
        }
        "ping" => json!({}),
        "tools/list" => {
            let spec = crate::host::tool_spec();
            json!({"tools":[{"name":spec["name"],"description":spec["description"],"inputSchema":spec["inputSchema"]}]})
        }
        "tools/call" if request["params"]["name"] == "forge_work" => {
            match store.tool(work, &request["params"]["arguments"]) {
                Ok(value) => {
                    json!({"content":[{"type":"text","text":serde_json::to_string(&value).expect("Work serializes to JSON")}]})
                }
                Err(_) => {
                    json!({"isError":true,"content":[{"type":"text","text":"Work update rejected. Read the current revision and check the operation's required fields."}]})
                }
            }
        }
        _ => {
            return json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unsupported work-record method"}});
        }
    };
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
pub fn run(database: &Path, work: &str) -> Result<()> {
    let store = Store::open(database)?;
    store.read(work)?;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        ensure!(
            line.len() <= crate::codex_transport::MAX_FRAME_BYTES,
            "Oversized MCP request"
        );
        let request: Value = serde_json::from_str(&line)?;
        if request["id"].is_null() {
            continue;
        }
        println!("{}", dispatch(&store, work, &request));
        std::io::stdout().flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_is_bound_to_one_work_and_keeps_revision_checks() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("state.db"))?;
        let work = store.create(dir.path(), "Original")?;
        let other = store.create(dir.path(), "Untouched")?;
        let call = |revision| json!({"id":1,"method":"tools/call","params":{"name":"forge_work","arguments":{"operation":"deliver","id":other.id,"revision":revision,"objective":"Delivered","done_when":[],"delivery":{"summary":"Inspectable","artifacts":[]}}}});
        ensure!(dispatch(&store, &work.id, &call(0))["result"]["isError"].is_null());
        ensure!(dispatch(&store, &work.id, &call(0))["result"]["isError"] == true);
        ensure!(store.read(&other.id)? == other);
        Ok(())
    }
}
