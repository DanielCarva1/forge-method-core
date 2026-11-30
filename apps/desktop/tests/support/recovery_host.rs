#![allow(clippy::unwrap_used, clippy::needless_pass_by_value)] // Disposable protocol fixture.
//! Disposable app-server peer for recovery E2E. Never used by the installed app.
use serde_json::{Value, json};
use std::io::{BufRead, Write};

fn emit(value: Value) {
    println!("{value}");
    std::io::stdout().flush().unwrap();
}

fn main() {
    let root = std::env::current_dir().unwrap();
    let state_path = root.join(".recovery-peer.json");
    let mut state: Value =
        serde_json::from_slice(&std::fs::read(&state_path).expect("Recovery fixture required"))
            .unwrap();
    let save =
        |state: &Value| std::fs::write(&state_path, serde_json::to_vec(state).unwrap()).unwrap();
    let thread = json!({"id":"recovery-thread","cwd":root,"status":{"type":"idle"}});
    let mut unacknowledged = None;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let request: Value = serde_json::from_str(&line).unwrap();
        let id = request["id"].clone();
        let method = request["method"].as_str().unwrap_or("");
        if id.is_null() {
            continue;
        }
        state["requests"]
            .as_array_mut()
            .unwrap()
            .push(json!(method));
        save(&state);
        match method {
            "initialize" => {
                if state["scenario"] == "cancel_connect" && !root.join(".release-connect").exists()
                {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
                    while !root.join(".release-connect").exists()
                        && std::time::Instant::now() < deadline
                    {
                        std::thread::sleep(std::time::Duration::from_millis(25));
                    }
                }
                emit(json!({"id":id,"result":{}}));
            }
            "account/read" => emit(
                json!({"id":id,"result":{"account":{"type":"test-fixture"},"requiresOpenaiAuth":false}}),
            ),
            "thread/start" | "thread/read" | "thread/resume" => {
                emit(json!({"id":id,"result":{"thread":thread}}))
            }
            "model/list" => emit(json!({"id":id,"result":{"data":[]}})),
            "thread/turns/list" => {
                if state["scenario"] == "history_drop"
                    && state["accepted"].as_u64().unwrap() > 0
                    && state["history_dropped"] != true
                {
                    state["history_dropped"] = json!(true);
                    save(&state);
                    break;
                }
                let index = request["params"]["cursor"]
                    .as_str()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                let turns = state["turns"].as_array().unwrap();
                let data: Vec<Value> = turns.get(index).cloned().into_iter().collect();
                let next = (index + 1 < turns.len()).then(|| (index + 1).to_string());
                emit(json!({"id":id,"result":{"data":data,"nextCursor":next}}));
            }
            "turn/start" => {
                let attempt = state["attempts"].as_u64().unwrap() + 1;
                state["attempts"] = json!(attempt);
                save(&state);
                if attempt == 1 && state["scenario"] == "before_accept" {
                    break;
                }
                if attempt == 1 && state["scenario"] == "interrupt_before_start" {
                    continue;
                }
                if attempt == 1 && state["scenario"] == "rejected" {
                    emit(
                        json!({"id":id,"error":{"code":-32600,"message":"Controlled rejection before acceptance"}}),
                    );
                    continue;
                }
                let accepted = state["accepted"].as_u64().unwrap() + 1;
                state["accepted"] = json!(accepted);
                let turn_id = format!("new-turn-{accepted}");
                let user = json!({"type":"userMessage","id":format!("new-user-{accepted}"),"content":request["params"]["input"]});
                let agent = json!({"type":"agentMessage","id":format!("new-agent-{accepted}"),"text":"Partial work preserved"});
                state["turns"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":turn_id,"status":"interrupted","items":[user,agent]}));
                std::fs::write(root.join("partial.txt"), format!("effects={accepted}")).unwrap();
                save(&state);
                let scenario = state["scenario"].as_str().unwrap();
                if attempt == 1 && matches!(scenario, "lost_reply" | "history_drop") {
                    break;
                }
                emit(json!({"method":"turn/started","params":{"turn":{"id":turn_id}}}));
                emit(json!({"method":"item/completed","params":{"item":user}}));
                emit(
                    json!({"method":"item/agentMessage/delta","params":{"itemId":format!("new-agent-{accepted}"),"delta":"Partial work preserved"}}),
                );
                if scenario == "interrupt_unacked" {
                    unacknowledged = Some(id);
                } else {
                    emit(json!({"id":id,"result":{"turn":{"id":turn_id}}}));
                    if attempt == 1 && scenario == "mid_stream" {
                        break;
                    }
                    if scenario == "network_failure" {
                        state["turns"].as_array_mut().unwrap().last_mut().unwrap()["status"] =
                            json!("failed");
                        save(&state);
                        emit(
                            json!({"method":"error","params":{"willRetry":true,"error":{"codexErrorInfo":"responseStreamDisconnected"}}}),
                        );
                        emit(
                            json!({"method":"turn/completed","params":{"turn":{"id":turn_id,"status":"failed","error":{"codexErrorInfo":"responseStreamDisconnected"}}}}),
                        );
                        continue;
                    }
                    if !scenario.starts_with("interrupt") || scenario == "interrupt_before_start" {
                        emit(
                            json!({"method":"turn/completed","params":{"turn":{"id":turn_id,"status":"interrupted"}}}),
                        );
                    }
                }
            }
            "turn/interrupt" => {
                state["interrupts"] = json!(state["interrupts"].as_u64().unwrap() + 1);
                save(&state);
                if let Some(pending) = unacknowledged.take() {
                    emit(json!({"id":pending,"result":{"turn":{"id":"new-turn-1"}}}));
                }
                emit(json!({"id":id,"result":{}}));
                emit(
                    json!({"method":"turn/completed","params":{"turn":{"id":"new-turn-1","status":"interrupted"}}}),
                );
            }
            _ => emit(
                json!({"id":id,"error":{"code":-32601,"message":"Unexpected fixture request"}}),
            ),
        }
    }
}
