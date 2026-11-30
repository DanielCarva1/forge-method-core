//! One concrete host integration. No scheduler, workflow engine or provider framework.
use crate::{codex_transport::Transport, history, questions, tr};
use anyhow::{Context, Result, anyhow, ensure};
use forge_core::Store;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc::Sender},
};

pub enum Command {
    Send {
        text: String,
        model: Option<String>,
    },
    Interrupt,
    Answer {
        id: String,
        answers: questions::Answers,
    },
    Permission {
        id: String,
        allow: bool,
    },
    Login,
    CancelLogin,
    Close,
}
pub enum Event {
    Ready {
        thread: String,
        messages: Vec<history::Message>,
    },
    Models(Vec<String>),
    Account(String),
    Protocol(Value),
    Error(String),
    SendFailed(String),
    Sent,
    Login {
        url: String,
        code: String,
    },
}

/// Present the host's structured failures without inventing a retry or permission policy.
pub fn error_message(error: &Value) -> String {
    let info = &error["codexErrorInfo"];
    let kind = info
        .as_str()
        .or_else(|| info.as_object()?.keys().next().map(String::as_str))
        .unwrap_or("");
    let status = info[kind]["httpStatusCode"].as_u64();
    let guidance = match kind {
        "unauthorized" => Some(tr!(
            "Your sign-in expired or wasn't accepted. Sign in to Codex again and use Reconnect in Forge. Your files and history are still saved.",
            "Sua entrada expirou ou não foi aceita. Entre novamente no Codex e use Reconectar no Forge. Seus arquivos e histórico continuam salvos."
        )),
        "usageLimitExceeded" => Some(tr!(
            "Your account reached a usage limit. Check the limits in Codex and continue when usage is available; your work is still saved.",
            "Sua conta atingiu um limite de uso. Confira os limites no Codex e continue quando houver uso disponível; o trabalho continua salvo."
        )),
        "rateLimitExceeded" => Some(tr!(
            "The service is limiting requests right now. Wait a bit before trying again; your work is still saved.",
            "O serviço está limitando pedidos neste momento. Aguarde antes de tentar novamente; o trabalho continua salvo."
        )),
        "sessionBudgetExceeded" => Some(tr!(
            "This conversation reached the usage limit configured in Codex. Check that limit before continuing; your work is still saved.",
            "Esta conversa atingiu o limite de uso configurado no Codex. Confira esse limite antes de continuar; o trabalho continua salvo."
        )),
        "serverOverloaded" | "internalServerError" | "flexUnavailable" => Some(tr!(
            "The service is temporarily unavailable. Wait a bit before trying again; your work is still saved.",
            "O serviço está temporariamente indisponível. Aguarde antes de tentar novamente; o trabalho continua salvo."
        )),
        "httpConnectionFailed"
        | "responseStreamConnectionFailed"
        | "responseStreamDisconnected"
        | "responseTooManyFailedAttempts" => Some(match status {
            Some(401) => {
                tr!(
                    "Your sign-in wasn't accepted. Sign in to Codex again and reconnect Forge.",
                    "Sua entrada não foi aceita. Entre novamente no Codex e reconecte o Forge."
                )
            }
            Some(429) => {
                tr!(
                    "The service is limiting requests. Check your account limits in Codex and wait a bit before trying again.",
                    "O serviço está limitando pedidos. Confira os limites da sua conta no Codex e aguarde antes de tentar novamente."
                )
            }
            Some(500..=599) => {
                tr!(
                    "The service is temporarily unavailable. Wait, then reconnect to check the history before sending again.",
                    "O serviço está temporariamente indisponível. Aguarde e reconecte para conferir o histórico antes de reenviar."
                )
            }
            _ => {
                tr!(
                    "The connection to the service failed. Check your connection and reconnect to check the history before sending again; some of the work may already have been done.",
                    "A conexão com o serviço falhou. Confira sua conexão e reconecte para verificar o histórico antes de reenviar; parte do trabalho pode já ter sido feita."
                )
            }
        }),
        _ => None,
    };
    guidance.unwrap_or_else(|| error["message"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or(tr!("The agent ran into an error. Check the conversation and the files before trying again.", "O agente encontrou um erro. Confira a conversa e os arquivos antes de tentar novamente."))).to_owned()
}

pub fn executable() -> Result<PathBuf> {
    discover(
        None,
        std::env::var_os("FORGE_CODEX_EXE").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

pub fn discover(
    selected: Option<&Path>,
    override_path: Option<&std::ffi::OsStr>,
    local: Option<&std::ffi::OsStr>,
    search_path: Option<&std::ffi::OsStr>,
) -> Result<PathBuf> {
    if let Some(path) = selected.or_else(|| override_path.map(Path::new)) {
        ensure!(
            path.is_absolute()
                && path.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe")),
            tr!(
                "The program you chose isn't available. Choose codex.exe again under Connect account.",
                "O executável selecionado não está disponível. Escolha codex.exe novamente em Conectar conta."
            )
        );
        return Ok(path.to_path_buf());
    }
    if let Some(local) = local {
        let mut installed = Vec::new();
        for app in ["OpenAI/Codex/bin", "OpenAI/ChatGPT/bin"] {
            let directory = Path::new(local).join(app);
            installed.extend(
                std::fs::read_dir(&directory)
                    .into_iter()
                    .flatten()
                    .filter_map(|e| {
                        let path = e.ok()?.path().join("codex.exe");
                        Some((path.metadata().ok()?.modified().ok()?, path))
                    })
                    .collect::<Vec<_>>(),
            );
            let direct = directory.join("codex.exe");
            if direct.is_file()
                && let Ok(modified) = direct.metadata().and_then(|m| m.modified())
            {
                installed.push((modified, direct));
            }
        }
        installed.sort_by_key(|p| p.0);
        if let Some((_, path)) = installed.pop() {
            return Ok(path);
        }
    }
    if let Some(path) = search_path {
        for directory in std::env::split_paths(path).filter(|p| p.is_absolute()) {
            let executable = directory.join("codex.exe");
            if executable.is_file() {
                return Ok(executable);
            }
        }
    }
    anyhow::bail!(tr!(
        "The agent isn't installed yet. Choose Install Codex, finish the installation, then choose Connect account. If you installed it somewhere else, choose its program.",
        "O agente ainda não está instalado. Abra Instalar Codex, conclua a instalação e clique em Conectar conta. Se já instalou em outro local, use Escolher executável."
    ))
}

pub fn tool_spec() -> Value {
    json!({"name":"forge_work","description":"Read or update the agreed outcome and definition of done; deliver atomically saves the latest objective, done_when (an empty list is allowed), and delivery with actual observations and limitations. Bound to this conversation. No prescribed execution steps. Read returns current revision; writes require it.",
        "inputSchema":{"type":"object","properties":{
            "operation":{"type":"string","enum":["read","update","deliver"]},"revision":{"type":"integer"},
            "objective":{"type":"string","description":"Latest agreed outcome; required for deliver."},"done_when":{"type":"array","items":{"type":"string"},"description":"Latest agreed criteria; required for deliver, may be empty."},
            "status":{"type":"string","enum":["active","paused","waiting","cancelled"]},
            "delivery":{"type":"object","properties":{"summary":{"type":"string"},"observations":{"type":"array","items":{"type":"string"}},"limitations":{"type":"array","items":{"type":"string"}},"artifacts":{"type":"array","items":{"type":"string"}}},"required":["summary"]}
        },"required":["operation"]}})
}

fn report_account(account: &Value, events: &Sender<Event>) {
    let account = &account["account"];
    let label = account["email"]
        .as_str()
        .or_else(|| account["type"].as_str())
        .unwrap_or(tr!("Account not connected", "Conta não conectada"));
    let _ = events.send(Event::Account(label.to_owned()));
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;

    #[test]
    fn reconciliation_preserves_new_edits_and_keeps_ambiguous_sends_blocked() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("state.db"))?;
        let work = store.create(dir.path(), "Recovery")?;
        let context = forge_core::PendingContext {
            after_user: Some("before".into()),
            expected_text: "Repeat".into(),
            expected_images: vec![],
            attachments: vec!["sent-reference".into()],
        };
        let before = history::Message {
            id: "before".into(),
            role: "user",
            text: "Repeat".into(),
            images: vec![],
            incomplete: false,
        };
        let accepted = history::Message {
            id: "after".into(),
            ..before.clone()
        };
        store.update_session(&work.id, |s| {
            s.pending = Some("Repeat".into());
            s.pending_context = Some(context.clone());
            s.draft = "New unsent idea".into();
            s.attachments = vec!["new-reference".into()];
            Ok(())
        })?;
        let pending = store.session(&work.id)?;
        assert!(!reconcile_pending(
            &store,
            &work.id,
            std::slice::from_ref(&accepted)
        )?);
        assert_eq!(
            store.session(&work.id)?,
            pending,
            "Missing boundary must not guess acceptance"
        );
        assert!(!reconcile_pending(
            &store,
            &work.id,
            &[
                before.clone(),
                accepted.clone(),
                history::Message {
                    id: "other".into(),
                    ..accepted.clone()
                }
            ]
        )?);
        assert_eq!(
            store.session(&work.id)?,
            pending,
            "Multiple new messages are ambiguous"
        );
        assert!(reconcile_pending(
            &store,
            &work.id,
            &[before.clone(), accepted.clone()]
        )?);
        let resolved = store.session(&work.id)?;
        assert!(resolved.pending.is_none() && resolved.pending_context.is_none());
        assert_eq!(resolved.draft, "New unsent idea");
        assert_eq!(resolved.attachments, ["new-reference"]);
        store.update_session(&work.id, |s| {
            s.pending = Some("Repeat".into());
            Ok(())
        })?;
        assert!(!reconcile_pending(
            &store,
            &work.id,
            &[before.clone(), accepted]
        )?);
        assert!(
            store.session(&work.id)?.pending.is_some(),
            "Legacy markers require explicit review"
        );
        store.update_session(&work.id, |s| {
            s.pending_context = Some(context);
            Ok(())
        })?;
        assert!(!reconcile_pending(&store, &work.id, &[before])?);
        assert!(
            store.session(&work.id)?.pending.is_none(),
            "Older identical text is not the new submission"
        );
        assert_eq!(store.session(&work.id)?.draft, "New unsent idea");
        Ok(())
    }

    #[test]
    fn structured_failures_explain_recovery_and_preserve_unknown_messages() {
        let _lang = crate::i18n::pin_english();
        for (info, expected) in [
            (json!("unauthorized"), "Sign in to Codex again"),
            (json!("usageLimitExceeded"), "usage limit"),
            (json!("rateLimitExceeded"), "limiting requests"),
            (json!("sessionBudgetExceeded"), "configured"),
            (json!("serverOverloaded"), "temporarily unavailable"),
            (
                json!({"httpConnectionFailed":{"httpStatusCode":401}}),
                "sign-in wasn't accepted",
            ),
            (
                json!({"httpConnectionFailed":{"httpStatusCode":429}}),
                "your account limits",
            ),
            (
                json!({"responseStreamDisconnected":{"httpStatusCode":503}}),
                "check the history before sending again",
            ),
            (
                json!({"responseStreamConnectionFailed":{"httpStatusCode":null}}),
                "some of the work may already have been done",
            ),
        ] {
            let message =
                error_message(&json!({"message":"technical detail", "codexErrorInfo":info}));
            assert!(message.contains(expected), "{message}");
            assert!(!message.contains("technical detail"));
        }
        for info in [
            json!("futureHostError"),
            json!({"futureHostError":{}}),
            json!("misalignmentPolicyViolation"),
            Value::Null,
        ] {
            assert_eq!(
                error_message(&json!({"message":"Specific explanation", "codexErrorInfo":info})),
                "Specific explanation"
            );
        }
        assert!(error_message(&Value::Null).contains("Check the conversation"));
    }

    #[test]
    fn missing_desktop_install_can_use_path_or_user_selection() -> Result<()> {
        let _lang = crate::i18n::pin_english();
        let dir = tempfile::tempdir()?;
        let local = dir.path().join("empty-local");
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin)?;
        let exe = bin.join("codex.exe");
        std::fs::write(&exe, b"fixture")?;
        let path = std::env::join_paths([&bin])?;
        assert_eq!(
            discover(None, None, Some(local.as_os_str()), Some(&path))?,
            exe
        );
        assert_eq!(discover(Some(&exe), None, None, None)?, exe);
        assert!(
            discover(
                Some(&dir.path().join("missing.exe")),
                None,
                None,
                Some(&path)
            )
            .is_err()
        );
        assert!(
            discover(None, None, Some(local.as_os_str()), None)
                .unwrap_err()
                .to_string()
                .contains("Install Codex")
        );
        let app = local.join("OpenAI/Codex/bin");
        let current = app.join("current-version/codex.exe");
        std::fs::create_dir_all(current.parent().unwrap())?;
        std::fs::write(app.join("codex.exe"), b"old")?;
        std::fs::write(&current, b"new")?;
        std::fs::File::options()
            .write(true)
            .open(app.join("codex.exe"))?
            .set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(86400)),
            )?;
        assert_eq!(
            discover(None, None, Some(local.as_os_str()), None)?,
            current
        );
        Ok(())
    }
}

pub(crate) const GUIDANCE: &str = "You are the user's agent in Forge. Guide them in ordinary language: understand their intended result and help them decide only what needs their judgment. Use forge_work to retain the agreed outcome and done_when criteria when useful, and to record an inspectable delivery with honest observations, limitations, and artifact paths. The deliver operation saves the latest agreed objective, done_when (an empty list is allowed), and delivery together; include all three so the saved agreement reflects the result being delivered. Recording a delivery makes supported artifacts appear in Forge's result pane automatically; this does not verify their rendered content. Simple requests need no planning ceremony or tool call per action. Choose your own strategy and tools; no required phases, skills, roles or workflow. The work record is continuity data, not independent proof or permission. Honor the user's scope and the host's permission boundaries. Never bypass a blocked operation. After an interruption, inspect actual results before retrying effects. Do not claim success solely because a turn finished. Explain uncertainties plainly; link created files. Do not ask for passwords in conversation. Forge data is managed only through forge_work, not direct database edits.";

pub async fn run(
    store: Arc<Store>,
    work_id: String,
    events: Sender<Event>,
    commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
) -> Result<()> {
    run_with_executable(executable()?, store, work_id, events, commands).await
}

pub async fn run_with_executable(
    executable: PathBuf,
    store: Arc<Store>,
    work_id: String,
    events: Sender<Event>,
    mut commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
) -> Result<()> {
    crate::connection::check_session(&store, &work_id, &crate::connection::Connection::default())?;
    let work = store.read(&work_id)?;
    let forward = events.clone();
    let active_turn = Arc::new(Mutex::new(None::<String>));
    let observed_turn = active_turn.clone();
    let last_user = Arc::new(Mutex::new(None::<String>));
    let observed_user = last_user.clone();
    let tool_store = store.clone();
    let tool_work = work_id.clone();
    let transport = Transport::start(&executable, Path::new(&work.root), move |p| {
        let result = if p["tool"] == "forge_work" { tool_store.tool(&tool_work, p["arguments"].clone()) }
            else { Err(anyhow!("Unknown Forge tool")) };
        match result {
            Ok(work) => json!({"success":true,"contentItems":[{"type":"inputText","text":serde_json::to_string(&work).unwrap()}]}),
            Err(e) => json!({"success":false,"contentItems":[{"type":"inputText","text":e.to_string()}]}),
        }
    }, move |p| {
        if matches!(p["method"].as_str(),Some("item/started"|"item/completed")) && p["params"]["item"]["type"]=="userMessage" {
            *observed_user.lock().unwrap_or_else(|e|e.into_inner())=p["params"]["item"]["id"].as_str().map(str::to_owned);
        }
        if p["method"]=="turn/started" { *observed_turn.lock().unwrap_or_else(|e|e.into_inner())=p["params"]["turn"]["id"].as_str().map(str::to_owned); }
        if p["method"]=="turn/completed" || p["method"]=="forge/disconnected" { *observed_turn.lock().unwrap_or_else(|e|e.into_inner())=None; }
        let _=forward.send(Event::Protocol(p));
    }).map_err(|e|anyhow!(e))?;
    transport.request("initialize",json!({"clientInfo":{"name":"forge_desktop","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}})).await.map_err(|e|anyhow!(e))?;
    let mut thread: Option<String> = None;
    let mut login_id: Option<String> = None;
    let account = transport
        .request("account/read", json!({"refreshToken":false}))
        .await
        .map_err(|e| anyhow!(e))?;
    report_account(&account, &events);
    if !account["account"].is_null() || account["requiresOpenaiAuth"] == false {
        thread = Some(connect(&transport, &store, &work_id, &events, &last_user).await?);
    } else {
        let _ = events.send(Event::Error(
            tr!(
                "Sign in to your account to talk with the agent.",
                "Entre na sua conta para conversar com o agente."
            )
            .into(),
        ));
    }
    while let Some(command) = commands.recv().await {
        if matches!(command, Command::Close) {
            break;
        }
        let sending = matches!(command, Command::Send { .. });
        let result: Result<()> = async {
            match command {
                Command::Close => return Ok(()),
                Command::Permission { id, allow } => {
                    transport
                        .permission(id, allow)
                        .await
                        .map_err(|e| anyhow!(e))?;
                }
                Command::Login => {
                    if thread.is_some() {
                        return Ok(());
                    }
                    let account = transport
                        .request("account/read", json!({"refreshToken":false}))
                        .await
                        .map_err(|e| anyhow!(e))?;
                    report_account(&account, &events);
                    if !account["account"].is_null() || account["requiresOpenaiAuth"] == false {
                        thread = Some(connect(&transport, &store, &work_id, &events, &last_user).await?);
                    } else {
                        let login = transport
                            .request("account/login/start", json!({"type":"chatgptDeviceCode"}))
                            .await
                            .map_err(|e| anyhow!(e))?;
                        let url = login["verificationUrl"]
                            .as_str()
                            .context("Login URL missing")?;
                        ensure!(
                            url == "https://auth.openai.com/codex/device",
                            "Unexpected login destination"
                        );
                        login_id = login["loginId"].as_str().map(str::to_owned);
                        let _ = events.send(Event::Login {
                            url: url.into(),
                            code: login["userCode"]
                                .as_str()
                                .context("Login code missing")?
                                .into(),
                        });
                    }
                }
                Command::CancelLogin => {
                    if let Some(id) = login_id.take() {
                        transport
                            .request("account/login/cancel", json!({"loginId":id}))
                            .await
                            .map_err(|e| anyhow!(e))?;
                    }
                }
                Command::Send { text, model } => {
                    let attachments = store.session(&work_id)?.attachments;
                    let input = crate::attachments::input(&text, &attachments)?;
                    let thread = thread.as_ref().context(tr!("Connect the agent first", "Conecte o agente primeiro"))?;
                    ensure!(!text.trim().is_empty(), tr!("Write a message", "Escreva uma mensagem"));
                    let mut params =
                        json!({"threadId":thread,"input":input});
                    let references = store.read(&work_id)?.attachments;
                    if !references.is_empty() {
                        let references = references.iter().map(|p| dunce::simplified(Path::new(p)).display().to_string()).collect::<Vec<_>>().join("\n");
                        params["input"].as_array_mut().unwrap().push(json!({"type":"text","text":format!("Attached files for reference:\n{references}")}));
                    }
                    if let Some(model) = model {
                        params["model"] = json!(model);
                    }
                    let context = forge_core::PendingContext {
                        after_user: last_user.lock().unwrap_or_else(|e|e.into_inner()).clone(),
                        expected_text: params["input"].as_array().unwrap().iter().filter_map(|p|p["text"].as_str()).collect::<Vec<_>>().join("\n"),
                        expected_images: params["input"].as_array().unwrap().iter().filter_map(|p|p["path"].as_str()).map(str::to_owned).collect(),
                        attachments: attachments.clone(),
                    };
                    // Persist the boundary before writing to the transport. Never replay an unknown send.
                    store.update_session(&work_id, |s| {
                        ensure!(s.pending.is_none(), tr!("Check the previous send in the history before continuing", "Confira o envio anterior no histórico antes de continuar"));
                        s.pending = Some(text.clone());
                        s.pending_context = Some(context);
                        Ok(())
                    })?;
                    let response = transport.request("turn/start", params);
                    tokio::pin!(response);
                    let sent = loop {
                        tokio::select! {
                            result = &mut response => break result,
                            command = commands.recv() => match command {
                                Some(Command::Interrupt) => {
                                    let turn = active_turn.lock().unwrap_or_else(|e|e.into_inner()).clone();
                                    if let Some(turn) = turn {
                                        transport.request("turn/interrupt",json!({"threadId":thread,"turnId":turn})).await.map_err(|e|anyhow!(e))?;
                                    } else {
                                        transport.shutdown().await;
                                        return Err(anyhow!(tr!("The send was interrupted without confirmation. Reconnect to check the history before sending again.", "Envio interrompido sem confirmação. Reconecte para conferir o histórico antes de reenviar.")));
                                    }
                                }
                                Some(Command::Close) | None => {
                                    transport.shutdown().await;
                                    return Err(anyhow!(tr!("The connection closed before the send was confirmed.", "Conexão encerrada antes da confirmação do envio.")));
                                }
                                Some(Command::Permission {id,allow}) => { transport.permission(id,allow).await.map_err(|e|anyhow!(e))?; }
                                Some(Command::Answer {id,answers}) => { transport.answer(id,thread.clone(),answers).await.map_err(|e|anyhow!(e))?; }
                                Some(_) => { let _=events.send(Event::Error(tr!("Wait for the current send to be confirmed before starting another action.", "Aguarde a confirmação do envio atual antes de iniciar outra ação.").into())); }
                            }
                        }
                    };
                    if let Err(error) = sent {
                        if crate::codex_transport::is_request_rejected(error) {
                            store.update_session(&work_id, |s| {
                                s.pending = None;
                                s.pending_context = None;
                                Ok(())
                            })?;
                        }
                        return Err(anyhow!(error));
                    }
                    store.update_session(&work_id, |s| {
                        s.pending = None;
                        s.pending_context = None;
                        if s.draft == text {
                            s.draft.clear();
                        }
                        if s.attachments == attachments { s.attachments.clear(); }
                        Ok(())
                    })?;
                    let _ = events.send(Event::Sent);
                }
                Command::Interrupt => {
                    let thread = thread.as_ref().context("No connected conversation")?;
                    let turn = active_turn
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    if let Some(turn) = turn {
                        transport
                            .request("turn/interrupt", json!({"threadId":thread,"turnId":turn}))
                            .await
                            .map_err(|e| anyhow!(e))?;
                    }
                }
                Command::Answer { id, answers } => {
                    transport
                        .answer(id, thread.clone().context("No conversation")?, answers)
                        .await
                        .map_err(|e| anyhow!(e))?;
                }
            }
            Ok(())
        }
        .await;
        if let Err(e) = result {
            let _ = events.send(if sending {
                Event::SendFailed(e.to_string())
            } else {
                Event::Error(e.to_string())
            });
        }
    }
    transport.shutdown().await;
    Ok(())
}

async fn connect(
    transport: &Transport,
    store: &Store,
    id: &str,
    events: &Sender<Event>,
    last_user: &Mutex<Option<String>>,
) -> Result<String> {
    let work = store.read(id)?;
    let session = store.session(id)?;
    let guidance = format!(
        "{GUIDANCE}\nCurrent work: {}",
        serde_json::to_string(&work)?
    );
    // Host defaults own sandbox/approvals. Forge does not grant danger-full-access.
    let mut params = json!({"cwd":work.root,"developerInstructions":guidance});
    let mut messages = vec![];
    let thread = if let Some(thread) = session.thread {
        let read = transport
            .request(
                "thread/read",
                json!({"threadId":thread,"includeTurns":false}),
            )
            .await
            .map_err(|e| anyhow!(e))?;
        history::validate(&read["thread"], &work.root, Some(&thread)).map_err(|e| anyhow!(e))?;
        params["threadId"] = json!(thread);
        params["excludeTurns"] = json!(true);
        let result = transport
            .request("thread/resume", params)
            .await
            .map_err(|e| anyhow!(e))?;
        history::validate(&result["thread"], &work.root, Some(&thread)).map_err(|e| anyhow!(e))?;
        ensure!(
            result["thread"]["status"]["type"] != "active",
            tr!(
                "This conversation is still running. Wait before resuming it.",
                "Esta conversa ainda está em execução. Aguarde antes de retomá-la."
            )
        );
        let mut cursor = Value::Null;
        let mut seen = HashSet::new();
        let mut bytes = 0;
        loop {
            let page=transport.request("thread/turns/list",json!({"threadId":thread,"cursor":cursor,"limit":1,"sortDirection":"asc","itemsView":"full"})).await.map_err(|e|anyhow!(e))?;
            bytes += page.to_string().len();
            ensure!(
                bytes <= 128 * 1024 * 1024 && seen.len() < 4096,
                "History exceeds this client's read limit; nothing was deleted"
            );
            messages.extend(
                history::messages_from_turns(page["data"].as_array().context("Missing history")?)
                    .map_err(|e| anyhow!(e))?,
            );
            cursor = page["nextCursor"].clone();
            if cursor.is_null() {
                break;
            }
            ensure!(seen.insert(cursor.to_string()), "Repeated history page");
        }
        thread
    } else {
        params["dynamicTools"] = json!([tool_spec()]);
        let result = transport
            .request("thread/start", params)
            .await
            .map_err(|e| anyhow!(e))?;
        let thread =
            history::validate(&result["thread"], &work.root, None).map_err(|e| anyhow!(e))?;
        store.update_session(id, |s| {
            s.thread = Some(thread.clone());
            s.host = Some("codex".into());
            Ok(())
        })?;
        thread
    };
    if reconcile_pending(store, id, &messages)? {
        let _ = events.send(Event::Sent);
    }
    *last_user.lock().unwrap_or_else(|e| e.into_inner()) = messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.id.clone());
    let _ = events.send(Event::Ready {
        thread: thread.clone(),
        messages,
    });
    if let Ok(models) = transport.request("model/list", json!({"limit":100})).await {
        let names = models["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["model"].as_str().map(str::to_owned))
            .collect();
        let _ = events.send(Event::Models(names));
    }
    Ok(thread)
}

fn reconcile_pending(store: &Store, id: &str, messages: &[history::Message]) -> Result<bool> {
    let before = store.session(id)?;
    let (Some(text), Some(context)) = (&before.pending, &before.pending_context) else {
        return Ok(false);
    };
    let users: Vec<_> = messages.iter().filter(|m| m.role == "user").collect();
    let start = match &context.after_user {
        Some(id) => match users.iter().position(|m| &m.id == id) {
            Some(index) => index + 1,
            None => return Ok(false),
        },
        None => 0,
    };
    let new = &users[start..];
    let accepted = match new {
        [] => false,
        [message]
            if message.text == context.expected_text
                && same_images(&message.images, &context.expected_images) =>
        {
            true
        }
        _ => return Ok(false),
    };
    store.update_session(id, |session| {
        ensure!(
            session.pending == before.pending && session.pending_context == before.pending_context,
            tr!(
                "The send changed while the history was being checked",
                "O envio mudou durante a conferência do histórico"
            )
        );
        session.pending = None;
        session.pending_context = None;
        if accepted {
            if session.draft == *text {
                session.draft.clear();
            }
            if session.attachments == context.attachments {
                session.attachments.clear();
            }
        }
        Ok(())
    })?;
    Ok(accepted)
}

fn same_images(actual: &[String], expected: &[String]) -> bool {
    fn bytes(reference: &str) -> Option<Vec<u8>> {
        if reference.starts_with("data:") {
            if reference.len() > 24 * 1024 * 1024 {
                return None;
            }
            data_url::DataUrl::process(reference)
                .ok()?
                .decode_to_vec()
                .ok()
                .map(|(b, _)| b)
        } else {
            std::fs::read(reference).ok()
        }
    }
    actual.len() == expected.len()
        && actual.iter().zip(expected).all(|(a, b)| {
            a == b
                || (std::fs::canonicalize(a)
                    .ok()
                    .zip(std::fs::canonicalize(b).ok())
                    .is_some_and(|(a, b)| a == b))
                || bytes(a).zip(bytes(b)).is_some_and(|(a, b)| a == b)
        })
}
