#![allow(clippy::unwrap_used, clippy::needless_pass_by_value)] // Disposable protocol fixture.
//! Controlled ACP peer; built only for integration tests.
use serde_json::{Value, json};
use std::io::{BufRead, Write};
fn emit(value: Value) {
    println!("{value}");
    std::io::stdout().flush().unwrap();
}
fn main() {
    let root = std::env::current_dir().unwrap();
    let path = root.join(".acp-peer.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let mut prompt = None;
    let save = |s: &Value| std::fs::write(&path, serde_json::to_vec(s).unwrap()).unwrap();
    let update = |role: &str, text: &str| {
        emit(
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-session","update":{"sessionUpdate":role,"content":{"type":"text","text":text}}}}),
        )
    };
    for line in std::io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let id = request["id"].clone();
        match request["method"].as_str() {
            Some("initialize") => {
                if state["scenario"] == "model" {
                    assert!(std::env::var("FORGE_PROVIDER_KEY").unwrap() == "test-not-a-real-key");
                    let config: Value =
                        serde_json::from_str(&std::env::var("OPENCODE_CONFIG_CONTENT").unwrap())
                            .unwrap();
                    assert!(
                        config["provider"]["deepseek"]["options"]["apiKey"]
                            == "{env:FORGE_PROVIDER_KEY}"
                    );
                }
                assert_eq!(request["params"]["clientCapabilities"]["terminal"], false);
                emit(
                    json!({"id":id,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"promptCapabilities":{"image":true,"embeddedContext":true}}}}),
                );
            }
            Some("session/new" | "session/load") => {
                assert_eq!(request["params"]["mcpServers"][0]["name"], "forge");
                assert_eq!(
                    request["params"]["mcpServers"][0]["args"][0],
                    "--work-server"
                );
                assert!(
                    request["params"]["cwd"]
                        .as_str()
                        .unwrap()
                        .ends_with("project")
                );
                state["loads"] = json!(state["loads"].as_u64().unwrap() + 1);
                save(&state);
                if request["method"] == "session/load" && state["prompts"] != 0 {
                    update("user_message_chunk", "Keep existing files");
                    update("agent_message_chunk", "Partial work");
                }
                let mut result = json!({"sessionId":"acp-session"});
                if state["scenario"] == "model" {
                    result["configOptions"] = json!([{"category":"model","id":"model-choice","currentValue":"other/default"}]);
                }
                emit(json!({"id":id,"result":result}));
            }
            Some("session/set_config_option") => {
                assert!(request["params"]["configId"] == "model-choice");
                state["model"] = request["params"]["value"].clone();
                save(&state);
                emit(
                    json!({"id":id,"result":{"configOptions":[{"category":"model","id":"model-choice","currentValue":state["model"]}]}}),
                );
            }
            Some("session/prompt") => {
                state["prompts"] = json!(state["prompts"].as_u64().unwrap() + 1);
                assert_eq!(
                    request["params"]["prompt"][0]["text"],
                    "Keep existing files"
                );
                save(&state);
                prompt = Some(id.clone());
                if state["scenario"] == "lost_reply" {
                    std::fs::write(root.join("partial.txt"), "effects=1").unwrap();
                    break;
                }
                update("agent_message_chunk", "Partial work");
                emit(
                    json!({"method":"session/update","params":{"sessionId":"acp-session","update":{"sessionUpdate":"tool_call","toolCallId":"edit-result","kind":"edit","status":"in_progress","locations":[{"path":"partial.txt"}],"rawInput":{"secret":"must-not-be-forwarded"}}}}),
                );
                emit(
                    json!({"method":"session/update","params":{"sessionId":"acp-session","update":{"sessionUpdate":"tool_call_update","toolCallId":"edit-result","status":"completed"}}}),
                );
                if state["scenario"] != "interrupt" {
                    emit(
                        json!({"id":"decision","method":"session/request_permission","params":{"sessionId":"acp-session","toolCall":{"title":"Write a result","rawInput":{"path":"partial.txt"}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"deny","kind":"reject_once"},{"optionId":"always","kind":"allow_always"}]}}),
                    );
                }
            }
            Some("session/cancel") => {
                state["cancels"] = json!(state["cancels"].as_u64().unwrap() + 1);
                save(&state);
                emit(json!({"id":prompt.take().unwrap(),"result":{"stopReason":"cancelled"}}));
            }
            None if id == "decision" => {
                state["decision"] = request["result"]["outcome"].clone();
                save(&state);
                let allowed = request["result"]["outcome"]["optionId"] == "once";
                if allowed {
                    std::fs::write(root.join("partial.txt"), "effects=1").unwrap();
                }
                emit(
                    json!({"id":prompt.take().unwrap(),"result":{"stopReason":if allowed {"end_turn"}else{"cancelled"}}}),
                );
            }
            _ => panic!("Unexpected client request"),
        }
    }
}
