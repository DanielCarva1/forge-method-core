//! One stdio connection. Requests are correlated; notifications stay off the UI API.
use crate::tr;
use anyhow::Context;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    sync::{mpsc, oneshot},
};
use tokio_util::codec::{FramedRead, LinesCodec, LinesCodecError};

pub(crate) const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(90);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
fn timeout_for(method: &str) -> Duration {
    if method == "initialize" {
        INITIALIZE_TIMEOUT
    } else {
        REQUEST_TIMEOUT
    }
}
const REJECTED: [&str; 2] = [
    "Codex didn't accept the request. Check the connection and try again.",
    "O Codex não aceitou a solicitação. Confira a conexão e tente novamente.",
];
pub(crate) fn request_rejected() -> &'static str {
    tr!(REJECTED[0], REJECTED[1])
}
/// Language-independent check, so switching language mid-send cannot change logic.
pub(crate) fn is_request_rejected(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<&str>()
        .is_some_and(|e| REJECTED.contains(e))
}
pub(crate) fn thread_in_use() -> &'static str {
    tr!(
        "This conversation is open somewhere else. Close it there or choose another conversation; nothing was changed.",
        "Esta conversa está aberta em outro lugar. Feche-a lá ou escolha outra conversa; nada foi alterado."
    )
}
fn oversized_reply() -> &'static str {
    tr!(
        "The history or the reply went over this app's reading limit. Nothing was deleted. Continue this conversation in the Codex CLI; there is no need to redo the work.",
        "O histórico ou a resposta ultrapassou o limite de leitura deste app. Nada foi apagado. Continue essa conversa pelo Codex CLI; não é necessário repetir o trabalho."
    )
}

type Reply = Result<Value, &'static str>;
struct Request {
    method: &'static str,
    params: Value,
    reply: oneshot::Sender<Reply>,
}
enum Outgoing {
    Close,
    Request(Request),
    Permission {
        id: String,
        allow: bool,
        reply: oneshot::Sender<Reply>,
    },
    Answer {
        id: String,
        thread: String,
        answers: crate::questions::Answers,
        reply: oneshot::Sender<Reply>,
    },
}

pub struct Transport {
    requests: mpsc::Sender<Outgoing>,
    task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Drop for Transport {
    fn drop(&mut self) {
        if let Some(task) = self.task.get_mut().take() {
            // Also close cleanly when initialization fails or the owner goes away.
            if self.requests.try_send(Outgoing::Close).is_err() {
                task.abort();
            }
        }
    }
}

impl Transport {
    pub async fn shutdown(&self) {
        let mut slot = self.task.lock().await;
        if let Some(task) = slot.take() {
            let _ = self.requests.send(Outgoing::Close).await;
            let mut task = task;
            if tokio::time::timeout(Duration::from_secs(10), &mut task)
                .await
                .is_err()
            {
                task.abort();
                let _ = task.await;
            }
        }
    }
    pub fn start(
        executable: &Path,
        root: &Path,
        tool: impl Fn(Value) -> Value + Send + 'static,
        event: impl Fn(Value) + Send + 'static,
    ) -> anyhow::Result<Self> {
        let mut command = tokio::process::Command::new(executable);
        command
            .args(["app-server", "--listen", "stdio://"])
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn().context(tr!(
            "Couldn't open the installed Codex.",
            "Não foi possível abrir o Codex instalado."
        ))?;
        let mut stdin = child.stdin.take().context(tr!(
            "Codex didn't open the connection.",
            "O Codex não abriu a conexão."
        ))?;
        let stdout = child.stdout.take().context(tr!(
            "Codex didn't open the connection.",
            "O Codex não abriu a conexão."
        ))?;
        let (requests, mut incoming) = mpsc::channel::<Outgoing>(8);
        let task = tokio::spawn(async move {
            let mut lines =
                FramedRead::new(stdout, LinesCodec::new_with_max_length(MAX_FRAME_BYTES));
            let mut failure = tr!(
                "The connection to Codex was closed.",
                "A conexão com o Codex foi encerrada."
            );
            let mut pending = HashMap::<u64, (&'static str, oneshot::Sender<Reply>)>::new();
            let mut id = 0u64;
            let mut questions = HashMap::<String, (Value, crate::questions::Questions)>::new();
            let mut permissions = HashMap::<String, Value>::new();
            loop {
                tokio::select! {
                    request = incoming.recv() => {
                        let Some(request) = request else { break };
                        let request = match request {
                            Outgoing::Close => break,
                            Outgoing::Request(request) => request,
                            Outgoing::Permission { id, allow, reply } => {
                                if let Some(request_id)=permissions.remove(&id) {
                                    let response=json!({"id":request_id,"result":{"decision":if allow {"accept"} else {"decline"}}});
                                    if stdin.write_all(format!("{response}\n").as_bytes()).await.is_err(){let _=reply.send(Err(tr!("Connection closed", "Conexão encerrada")));break;}
                                    event(json!({"method":"forge/permissionResolved","params":{"id":id}}));
                                    let _=reply.send(Ok(Value::Null));
                                } else {let _=reply.send(Err(crate::questions::stale()));}
                                continue;
                            }
                            Outgoing::Answer { id, thread, answers, reply } => {
                                let result = questions.get(&id)
                                    .filter(|(_, request)| request.thread_id == thread)
                                    .ok_or(crate::questions::stale())
                                    .and_then(|(_, request)| crate::questions::response(request, &answers));
                                match result {
                                    Ok(result) => {
                                        let (request_id, _) = questions.remove(&id).expect("found above; no await since");
                                        let bytes = format!("{}\n", json!({"id":request_id,"result":result}));
                                        if stdin.write_all(bytes.as_bytes()).await.is_err() {
                                            let _ = reply.send(Err(tr!("The connection to Codex was closed.", "A conexão com o Codex foi encerrada.")));
                                            break;
                                        }
                                        let _ = reply.send(Ok(Value::Null));
                                    }
                                    Err(error) => { let _ = reply.send(Err(error)); }
                                }
                                continue;
                            }
                        };
                        id += 1;
                        let mut bytes = json!({"id":id,"method":request.method,"params":request.params}).to_string().into_bytes();
                        bytes.push(b'\n');
                        pending.insert(id, (request.method, request.reply));
                        if stdin.write_all(&bytes).await.is_err() { break; }
                    }
                    line = lines.next() => {
                        let line = match line {
                            Some(Ok(line)) => line,
                            Some(Err(LinesCodecError::MaxLineLengthExceeded)) => {
                                failure = oversized_reply();
                                break;
                            }
                            _ => break,
                        };
                        let Ok(mut value) = serde_json::from_str::<Value>(&line) else { break };
                        if value.get("method").is_some() {
                            if let Some(request_id) = value.get("id").cloned() {
                                if matches!(value["method"].as_str(),Some("item/commandExecution/requestApproval" | "item/fileChange/requestApproval")) && permissions.len()<8 {
                                    let key=request_id.to_string();permissions.insert(key.clone(),request_id.clone());
                                    event(json!({"method":"forge/permission","params":{"id":key,"request":value["params"]}}));
                                    continue;
                                }
                                if value["method"] == "item/tool/call" {
                                    let result = if value["params"]["arguments"]["operation"]=="deliver" && (!questions.is_empty() || !permissions.is_empty()) {
                                        json!({"success":false,"contentItems":[{"type":"inputText","text":"A user decision is still pending; do not mark this work complete yet."}]})
                                    }else{tool(value["params"].take())};
                                    let reply = json!({"id":request_id,"result":result});
                                    if stdin.write_all(format!("{reply}\n").as_bytes()).await.is_err() { break; }
                                    continue;
                                }
                                if value["method"] == "item/tool/requestUserInput" && questions.len() < 8
                                    && (request_id.is_string() || request_id.is_number())
                                    && let Some(request) = crate::questions::parse(&value["params"]) {
                                        let key = request_id.to_string();
                                        if let std::collections::hash_map::Entry::Vacant(entry)=questions.entry(key.clone()) {
                                            event(json!({"method":"forge/questions","params":{"id":key,"questions":request}}));
                                            entry.insert((request_id.clone(), request));
                                            continue;
                                        }
                                    }
                                // Unsupported interactive requests fail explicitly; no implicit approvals.
                                let reply = json!({"id":request_id,"error":{"code":-32601,"message":"Interaction not supported by this client"}});
                                if stdin.write_all(format!("{reply}\n").as_bytes()).await.is_err() { break; }
                                event(json!({"method":"forge/unsupportedInteraction"}));
                            } else {
                                if value["method"] == "turn/completed" {
                                    permissions.clear();
                                    questions.retain(|_, (_, request)| request.turn_id != value["params"]["turn"]["id"].as_str().unwrap_or(""));
                                }
                                if value["method"] == "serverRequest/resolved"
                                    && let Some(id) = value["params"].get("requestId") {
                                        questions.remove(&id.to_string());
                                        permissions.remove(&id.to_string());
                                        event(json!({"method":"forge/questionsResolved","params":{"id":id.to_string()}}));
                                    }
                                event(value);
                            }
                        } else if let Some((method, reply)) = value["id"].as_u64().and_then(|id| pending.remove(&id)) {
                            if let Some(error) = value.get("error") {
                                #[cfg(debug_assertions)]
                                eprintln!("Host rejected {method}: {error}");
                                let _ = reply.send(Err(classify_rejection(method, error)));
                            } else if let Some(result) = value.get_mut("result").map(Value::take) {
                                // Protocol initialization requires a notification, not another request.
                                if method == "initialize" && stdin.write_all(b"{\"method\":\"initialized\",\"params\":{}}\n").await.is_err() { break; }
                                let _ = reply.send(Ok(result));
                            } else { let _ = reply.send(Err(tr!("Incompatible reply from Codex.", "Resposta incompatível do Codex."))); }
                        }
                    }
                }
            }
            for (_, (_, reply)) in pending {
                let _ = reply.send(Err(failure));
            }
            // EOF lets the host close its own workers and inherited pipe handles.
            // Killing it first can leave a Windows blocking stdout read alive.
            drop(stdin);
            if tokio::time::timeout(Duration::from_secs(5), child.wait())
                .await
                .is_err()
            {
                let _ = child.kill().await;
            }
            event(json!({"method":"forge/disconnected"}));
        });
        Ok(Self {
            requests,
            task: tokio::sync::Mutex::new(Some(task)),
        })
    }

    pub async fn request(&self, method: &'static str, params: Value) -> anyhow::Result<Value> {
        let (reply, response) = oneshot::channel();
        tokio::time::timeout(timeout_for(method), async {
            self.requests
                .send(Outgoing::Request(Request {
                    method,
                    params,
                    reply,
                }))
                .await
                .map_err(|_| tr!("The connection to Codex was closed.", "A conexão com o Codex foi encerrada."))?;
            response
                .await
                .map_err(|_| tr!("The connection to Codex was closed.", "A conexão com o Codex foi encerrada."))?
        })
        .await
        .unwrap_or(Err(tr!("Codex didn't confirm the request. Reconnect to check the history before sending again.", "O Codex não confirmou a solicitação. Reconecte para conferir o histórico antes de reenviar.")))
        .map_err(anyhow::Error::msg)
    }

    pub async fn answer(
        &self,
        id: String,
        thread: String,
        answers: crate::questions::Answers,
    ) -> anyhow::Result<Value> {
        let (reply, response) = oneshot::channel();
        tokio::time::timeout(REQUEST_TIMEOUT, async {
            self.requests
                .send(Outgoing::Answer {
                    id,
                    thread,
                    answers,
                    reply,
                })
                .await
                .map_err(|_| {
                    tr!(
                        "The connection to Codex was closed.",
                        "A conexão com o Codex foi encerrada."
                    )
                })?;
            response.await.map_err(|_| {
                tr!(
                    "The connection to Codex was closed.",
                    "A conexão com o Codex foi encerrada."
                )
            })?
        })
        .await
        .unwrap_or(Err(tr!(
            "The send wasn't confirmed. Check the conversation before trying again.",
            "O envio não foi confirmado. Confira a conversa antes de tentar novamente."
        )))
        .map_err(anyhow::Error::msg)
    }

    pub async fn permission(&self, id: String, allow: bool) -> anyhow::Result<Value> {
        let (reply, response) = oneshot::channel();
        let closed = tr!("Connection closed", "Conexão encerrada");
        self.requests
            .send(Outgoing::Permission { id, allow, reply })
            .await
            .map_err(|_| anyhow::Error::msg(closed))?;
        tokio::time::timeout(REQUEST_TIMEOUT, response)
            .await
            .context(tr!(
                "The reply wasn't confirmed",
                "A resposta não foi confirmada"
            ))?
            .map_err(|_| anyhow::Error::msg(closed))?
            .map_err(anyhow::Error::msg)
    }
}

fn classify_rejection(method: &str, error: &Value) -> &'static str {
    if method == "thread/resume"
        && error["code"].as_i64() == Some(-32600)
        && error["message"].as_str().is_some_and(|message| {
            message.starts_with("thread ") && message.ends_with(" already has an active writer")
        })
    {
        thread_in_use()
    } else {
        request_rejected()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_writer_rejection_is_distinct_without_exposing_protocol_detail() {
        let error =
            json!({"code":-32600,"message":"thread private-id already has an active writer"});
        let _lang = crate::i18n::pin_english();
        assert_eq!(classify_rejection("thread/resume", &error), thread_in_use());
        assert!(!thread_in_use().contains("private-id"));
        assert_eq!(
            classify_rejection("thread/read", &error),
            request_rejected()
        );
        assert_eq!(
            classify_rejection("thread/resume", &json!({"code":-32600,"message":"other"})),
            request_rejected()
        );
    }

    #[test]
    fn cold_start_has_a_longer_bound_without_extending_turn_requests() {
        assert_eq!(timeout_for("initialize"), Duration::from_secs(90));
        assert_eq!(timeout_for("account/read"), Duration::from_secs(30));
        assert_eq!(timeout_for("turn/start"), Duration::from_secs(30));
    }

    #[tokio::test]
    async fn oversized_history_is_rejected_without_truncation() {
        let bytes = vec![b'x'; MAX_FRAME_BYTES + 1];
        let mut lines = FramedRead::new(
            bytes.as_slice(),
            LinesCodec::new_with_max_length(MAX_FRAME_BYTES),
        );
        assert!(matches!(
            lines.next().await,
            Some(Err(LinesCodecError::MaxLineLengthExceeded))
        ));
        let _lang = crate::i18n::pin_english();
        assert!(oversized_reply().contains("Nothing was deleted"));
    }

    #[tokio::test]
    async fn multi_megabyte_history_turn_remains_readable() {
        let bytes = vec![b'x'; 4 * 1024 * 1024];
        let mut lines = FramedRead::new(
            bytes.as_slice(),
            LinesCodec::new_with_max_length(MAX_FRAME_BYTES),
        );
        assert!(matches!(lines.next().await, Some(Ok(_))));
    }

    #[tokio::test]
    async fn multiple_bounded_history_frames_are_read_separately() {
        let line = format!("{{\"data\":\"{}\"}}\n", "x".repeat(600_000));
        assert!(line.len() < MAX_FRAME_BYTES);
        let bytes = format!("{line}{line}");
        let mut lines = FramedRead::new(
            bytes.as_bytes(),
            LinesCodec::new_with_max_length(MAX_FRAME_BYTES),
        );
        assert!(matches!(lines.next().await, Some(Ok(_))));
        assert!(matches!(lines.next().await, Some(Ok(_))));
        assert!(lines.next().await.is_none());
    }
}
