//! ACP v1 adapter. The agent owns tools/history; unknown submissions are never replayed.
use crate::{
    connection::{Agent, Connection},
    history::{Message, Role},
    host::{Command, Event},
    tr,
};
use anyhow::{Context, Result, anyhow, ensure};
use base64::Engine;
use forge_core::Store;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    process::Stdio,
    sync::{Arc, mpsc::Sender},
    time::Duration,
};
use tokio::{io::AsyncWriteExt, sync::mpsc};
use tokio_util::codec::{FramedRead, LinesCodec};

fn protocol(events: &Sender<Event>, method: &str, params: &Value) {
    let _ = events.send(Event::Protocol(json!({"method":method,"params":params})));
}
async fn write(stdin: &mut tokio::process::ChildStdin, value: Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(&value)?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.context(tr!(
        "The connection to the agent closed",
        "Conexão com o agente encerrada"
    ))?;
    stdin.flush().await?;
    Ok(())
}
fn response(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
fn request(id: u64, method: &str, params: &Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

fn model_option(result: &Value) -> Option<&Value> {
    result["configOptions"]
        .as_array()?
        .iter()
        .find(|option| option["category"] == "model")
}
fn model_change(result: &Value, session: &str, expected: &str) -> Result<Option<Value>> {
    if let Some(option) = model_option(result) {
        if option["currentValue"] == expected {
            return Ok(None);
        }
        let id = option["id"].as_str().context(tr!(
            "The agent didn't identify the model selection",
            "O agente não identificou a seleção do modelo"
        ))?;
        return Ok(Some(request(
            3,
            "session/set_config_option",
            &json!({"sessionId":session,"configId":id,"value":expected}),
        )));
    }
    if result["models"]["currentModelId"] == expected {
        return Ok(None);
    }
    ensure!(
        result["models"].is_object(),
        tr!(
            "This agent can't confirm the selected model; nothing was sent",
            "Este agente não permite confirmar o modelo selecionado; nenhum pedido foi enviado"
        )
    );
    Ok(Some(request(
        3,
        "session/set_model",
        &json!({"sessionId":session,"modelId":expected}),
    )))
}

fn content(update: &Value) -> (String, Vec<String>) {
    let block = &update["content"];
    match block["type"].as_str() {
        Some("text") => (block["text"].as_str().unwrap_or("").into(), vec![]),
        Some("image") => (
            String::new(),
            vec![format!(
                "data:{};base64,{}",
                block["mimeType"].as_str().unwrap_or("image/png"),
                block["data"].as_str().unwrap_or("")
            )],
        ),
        _ => (String::new(), vec![]),
    }
}
fn replay(messages: &mut Vec<Message>, update: &Value) {
    let role = match update["sessionUpdate"].as_str() {
        Some("user_message_chunk") => Role::User,
        Some("agent_message_chunk") => Role::Agent,
        _ => return,
    };
    let (text, images) = content(update);
    if text.is_empty() && images.is_empty() {
        return;
    }
    if let Some(message) = messages.last_mut().filter(|m| m.role == role) {
        message.text.push_str(&text);
        message.images.extend(images);
    } else {
        messages.push(Message {
            id: format!("acp-history-{}", messages.len()),
            role,
            text,
            images,
            incomplete: false,
        });
    }
}
fn prompt(
    text: &str,
    attachments: &[String],
    references: &[String],
    images_supported: bool,
    context_supported: bool,
) -> Result<Vec<Value>> {
    let mut blocks = vec![json!({"type":"text","text":text})];
    for path in attachments {
        ensure!(
            Path::new(path).is_file(),
            tr!(
                "An attached reference isn't available; check the file before sending",
                "Uma referência anexada não está disponível; confira o arquivo antes de enviar"
            )
        );
        if crate::attachments::is_image(path) {
            ensure!(
                images_supported,
                tr!(
                    "This agent doesn't accept images; choose a compatible agent or remove the image",
                    "Este agente não aceita imagens; escolha um agente compatível ou remova a imagem"
                )
            );
            ensure!(
                std::fs::metadata(path)?.len() <= 10 * 1024 * 1024,
                tr!("The image is over 10 MiB", "A imagem excede 10 MiB")
            );
            let bytes = std::fs::read(path)?;
            ensure!(
                bytes.len() <= 10 * 1024 * 1024,
                tr!("The image is over 10 MiB", "A imagem excede 10 MiB")
            );
            blocks.push(json!({"type":"image","data":base64::engine::general_purpose::STANDARD.encode(bytes),"mimeType":mime_guess::from_path(path).first_or_octet_stream().essence_str()}));
        } else {
            blocks.push(json!({"type":"text","text":format!("Reference file: {path}")}));
        }
    }
    if !references.is_empty() {
        blocks.push(json!({"type":"text","text":format!("Reference files for this work:\n{}",references.join("\n"))}));
    }
    if context_supported {
        blocks.push(json!({"type":"resource","resource":{"uri":"forge://work/instructions","mimeType":"text/plain","text":crate::host::GUIDANCE}}));
    } else {
        blocks.push(json!({"type":"text","text":crate::host::GUIDANCE}));
    }
    ensure!(
        serde_json::to_vec(&blocks)?.len() < crate::codex_transport::MAX_FRAME_BYTES / 2,
        tr!(
            "The references are larger than the connection accepts; send fewer images at a time",
            "As referências excedem o tamanho aceito pela conexão; envie menos imagens por vez"
        )
    );
    Ok(blocks)
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    #[test]
    fn selected_provider_model_cannot_fall_back_silently() -> Result<()> {
        let result = json!({"configOptions":[{"id":"model-id","category":"model","currentValue":"other/default"}]});
        let change = model_change(&result, "session", "deepseek/deepseek-chat")?.unwrap();
        ensure!(change["method"] == "session/set_config_option");
        ensure!(change["params"]["value"] == "deepseek/deepseek-chat");
        ensure!(model_change(&json!({}), "session", "deepseek/deepseek-chat").is_err());
        ensure!(
            model_change(
                &json!({"models":{"currentModelId":"deepseek/deepseek-chat"}}),
                "session",
                "deepseek/deepseek-chat"
            )?
            .is_none()
        );
        Ok(())
    }
    #[test]
    fn images_are_encoded_only_when_negotiated_and_missing_files_fail() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("reference.png");
        image::RgbImage::from_pixel(2, 2, image::Rgb([20, 60, 230])).save(&path)?;
        let attachments = vec![path.to_string_lossy().into_owned()];
        ensure!(prompt("Look", &attachments, &[], false, true).is_err());
        let blocks = prompt("Look", &attachments, &[], true, true)?;
        ensure!(blocks[1]["type"] == "image" && blocks[1]["mimeType"] == "image/png");
        ensure!(
            base64::engine::general_purpose::STANDARD
                .decode(blocks[1]["data"].as_str().unwrap())?
                == std::fs::read(&path)?
        );
        ensure!(
            prompt(
                "Look",
                &[dir
                    .path()
                    .join("missing.png")
                    .to_string_lossy()
                    .into_owned()],
                &[],
                true,
                true
            )
            .is_err()
        );
        Ok(())
    }
}

pub async fn run(
    selected: Connection,
    api_key: Option<String>,
    store: Arc<Store>,
    work_id: String,
    data: &Path,
    events: Sender<Event>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) -> Result<()> {
    selected.validate()?;
    crate::connection::check_session(&store, &work_id, &selected)?;
    let work = store.read(&work_id)?;
    let database = dunce::canonicalize(data.join("forge.sqlite3")).context(tr!(
        "Couldn't find the database for this conversation",
        "Não foi possível localizar o banco desta conversa"
    ))?;
    let executable = selected.resolve()?;
    let mut command = if executable
        .extension()
        .is_some_and(|e| e == "js" || e == "mjs")
    {
        let mut c = tokio::process::Command::new("node");
        c.arg(&executable);
        c
    } else {
        tokio::process::Command::new(&executable)
    };
    if selected.agent == Agent::Api {
        command.arg("acp");
        let key = api_key.context(tr!(
            "Set the API key in Connection settings before using this provider",
            "Configure a chave de API em Conexão antes de usar este provedor"
        ))?;
        command.env("FORGE_PROVIDER_KEY", key).env(
            "OPENCODE_CONFIG_CONTENT",
            selected.opencode_config().to_string(),
        );
    }
    command
        .current_dir(&work.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(crate::codex_transport::CREATE_NO_WINDOW);
    let mut child = command.spawn().context(tr!(
        "Couldn't start the configured agent",
        "Não foi possível iniciar o agente configurado"
    ))?;
    let mut stdin = child.stdin.take().context(tr!(
        "The agent connection isn't available",
        "Conexão do agente indisponível"
    ))?;
    let mut output = FramedRead::new(
        child.stdout.take().context(tr!(
            "The agent's reply isn't available",
            "Resposta do agente indisponível"
        ))?,
        LinesCodec::new_with_max_length(crate::codex_transport::MAX_FRAME_BYTES),
    );
    let result=async {
        write(&mut stdin,request(1,"initialize",&json!({"protocolVersion":1,"clientInfo":{"name":"forge","version":env!("CARGO_PKG_VERSION")},"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}))).await?;
        let mut session=store.session(&work_id)?.thread;
        let loading=session.is_some();
        let mut ready=false;
        let mut history=vec![];
        let mut images_supported=false;
        let mut context_supported=false;
        let mut next_id=4u64;
        let mut selecting_model=false;
        let mut confirm_config=false;
        let mut sending:Option<(u64,String,Vec<String>)>=None;
        let mut agent_item=String::new();
        let mut agent_text=String::new();
        let mut agent_images=vec![];
        let mut history_bytes=0usize;
        let mut permissions:HashMap<String,Value>=HashMap::new();
        let mut deadline=Some(tokio::time::Instant::now()+Duration::from_secs(120));
        loop {
            tokio::select! {
                _=tokio::time::sleep_until(deadline.unwrap_or_else(||tokio::time::Instant::now()+Duration::from_secs(86400))), if deadline.is_some()=>return Err(anyhow!(tr!("The agent didn't confirm the connection or the stop. Reconnect to check the history; nothing will be resent automatically.", "O agente não confirmou a conexão ou interrupção. Reconecte para conferir o histórico; nenhum pedido será reenviado automaticamente."))),
                command=commands.recv()=>match command {
                    None|Some(Command::Close)=>break,
                    Some(Command::Login)=>{let _=events.send(Event::Error(tr!("Sign in through the installed agent, then use Reconnect. For APIs, set the key in Connection settings.", "Entre na conta pelo agente instalado e use Reconectar. Para APIs, configure a chave em Conexão.").into()));}
                    Some(Command::CancelLogin)=>{},
                    Some(Command::Answer{..})=>{let _=events.send(Event::Error(tr!("Answer this agent's questions in the message box after its reply ends.", "Responda às perguntas deste agente pelo campo de mensagem após o fim da resposta.").into()));}
                    Some(Command::Permission{id,allow})=>{
                        if let Some(permission)=permissions.remove(&id) {
                            let wanted=if allow {"allow_once"}else{"reject_once"};
                            let option=permission["params"]["options"].as_array().and_then(|options|options.iter().find(|p|p["kind"]==wanted)).and_then(|p|p["optionId"].as_str());
                            let outcome=option.map_or_else(||json!({"outcome":"cancelled"}),|id|json!({"outcome":"selected","optionId":id}));
                            write(&mut stdin,response(&permission["id"],&json!({"outcome":outcome}))).await?;
                            protocol(&events,"forge/permissionResolved",&json!({"id":id}));
                        }
                    }
                    Some(Command::Interrupt)=>{
                        if let Some(session)=&session {
                            write(&mut stdin,json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}})).await?;
                            for (id,permission) in permissions.drain() {
                                write(&mut stdin,response(&permission["id"],&json!({"outcome":{"outcome":"cancelled"}}))).await?;
                                protocol(&events,"forge/permissionResolved",&json!({"id":id}));
                            }
                            deadline=Some(tokio::time::Instant::now()+Duration::from_secs(30));
                        }
                    }
                    Some(Command::Send{text,model:_})=>{
                        if !ready || sending.is_some() {continue;}
                        if text.trim().is_empty() {let _=events.send(Event::SendFailed(tr!("Write a message", "Escreva uma mensagem").into()));continue;}
                        let saved=store.session(&work_id)?;
                        if saved.pending.is_some() {
                            let _=events.send(Event::SendFailed(tr!("Check the unconfirmed message in the history before sending another.", "Confira a mensagem sem confirmação no histórico antes de enviar outra.").into()));continue;
                        }
                        let blocks=match prompt(&text,&saved.attachments,&store.read(&work_id)?.attachments,images_supported,context_supported) {
                            Ok(value)=>value,
                            Err(e)=>{let _=events.send(Event::SendFailed(e.to_string()));continue;}
                        };
                        store.update_session(&work_id,|s|{ensure!(s.pending.is_none(),tr!("A send is pending", "Envio pendente"));s.pending=Some(text.clone());s.pending_context=None;Ok(())})?;
                        let id=next_id;next_id+=1;
                        sending=Some((id,text.clone(),saved.attachments.clone()));
                        agent_item=format!("acp-agent-{id}");
                        agent_text.clear();agent_images.clear();
                        protocol(&events,"turn/started",&json!({"turn":{"id":id.to_string()}}));
                        protocol(&events,"item/completed",&json!({"item":{"type":"userMessage","id":format!("acp-user-{id}"),"content":crate::attachments::input(&text,&saved.attachments)?}}));
                        write(&mut stdin,request(id,"session/prompt",&json!({"sessionId":session,"prompt":blocks}))).await?;
                    }
                },
                line=output.next()=>{
                    let line=line.context(tr!("The connection to the agent closed", "Conexão com o agente encerrada"))?.map_err(|_|anyhow!(tr!("The agent's reply was invalid or too large", "Resposta do agente inválida ou grande demais")))?;
                    let frame:Value=serde_json::from_str(&line).map_err(|_|anyhow!(tr!("The agent didn't reply using the ACP protocol", "O agente não respondeu no protocolo ACP")))?;
                    if frame["method"]=="session/update" {
                        ensure!(session.as_ref().is_none_or(|s|frame["params"]["sessionId"]==*s),tr!("The reply belongs to another conversation", "Resposta pertence a outra conversa"));
                        let update=&frame["params"]["update"];
                        if !ready {
                            history_bytes+=line.len();
                            ensure!(history_bytes<=128*1024*1024,tr!("The history is over Forge's reading limit; no data was deleted", "O histórico excede o limite de leitura do Forge; nenhum dado foi apagado"));
                            replay(&mut history,update);
                        }
                        else if update["sessionUpdate"]=="agent_message_chunk" {
                            let (text,images)=content(update);
                            agent_text.push_str(&text);
                            protocol(&events,"item/agentMessage/delta",&json!({"itemId":agent_item,"delta":text}));
                            if !images.is_empty() {
                                agent_images.extend(images);
                                protocol(&events,"item/completed",&json!({"item":{"type":"agentMessage","id":agent_item,"text":agent_text,"content":agent_images.iter().map(|url|json!({"type":"image","url":url})).collect::<Vec<_>>()}}));
                            }
                        } else if matches!(update["sessionUpdate"].as_str(),Some("tool_call"|"tool_call_update")) {
                            let fields=["toolCallId","kind","status","locations"].into_iter()
                                .filter_map(|key|update.get(key).map(|value|(key.to_owned(),value.clone()))).collect::<serde_json::Map<_,_>>();
                            protocol(&events,"forge/toolActivity",&Value::Object(fields));
                        }
                        continue;
                    }
                    if frame["method"].is_string() {
                        if frame["id"].is_null() {continue;}
                        if frame["method"]=="session/request_permission" && ready && session.as_deref().is_some_and(|s|frame["params"]["sessionId"]==s) {
                            let id=format!("acp-permission-{}",frame["id"]);
                            ensure!(!permissions.contains_key(&id),tr!("Duplicate permission request", "Pedido de permissão duplicado"));
                            protocol(&events,"forge/permission",&json!({"id":id,"request":{"reason":frame["params"]["toolCall"]["title"].as_str().unwrap_or(tr!("The agent is asking for permission", "O agente pede autorização")),"command":frame["params"]["toolCall"]["rawInput"].to_string()}}));
                            permissions.insert(id,frame);
                        } else {
                            write(&mut stdin,json!({"jsonrpc":"2.0","id":frame["id"],"error":{"code":-32601,"message":"Client capability not supported"}})).await?;
                        }
                        continue;
                    }
                    let id=frame["id"].as_u64().context(tr!("ACP reply without a valid identifier", "Resposta ACP sem identificador válido"))?;
                    if id==1 {
                        ensure!(frame["error"].is_null() && frame["result"]["protocolVersion"]==1,tr!("The agent doesn't offer a compatible ACP v1", "O agente não oferece ACP v1 compatível"));
                        let capabilities=&frame["result"]["agentCapabilities"];
                        ensure!(!loading || capabilities["loadSession"]==true,tr!("This agent can't resume the history. Use the original connection; no data was changed.", "Este agente não permite retomar o histórico. Use a conexão original; nenhum dado foi alterado."));
                        images_supported=capabilities["promptCapabilities"]["image"]==true;
                        context_supported=capabilities["promptCapabilities"]["embeddedContext"]==true;
                        let mut params=json!({"cwd":dunce::simplified(Path::new(&work.root)),"mcpServers":[{"name":"forge","command":std::env::current_exe()?,"args":["--work-server",database.to_str().context(tr!("Invalid data path", "Caminho de dados inválido"))?,&work_id],"env":[]}]});
                        if let Some(id)=&session {params["sessionId"]=json!(id);}
                        write(&mut stdin,request(2,if loading {"session/load"}else{"session/new"},&params)).await?;
                    } else if id==2 || (id==3 && selecting_model) {
                        ensure!(frame["error"].is_null(),tr!("The agent didn't open the conversation. Check the sign-in and the connection settings.", "O agente não abriu a conversa. Confira a autenticação e a configuração da conexão."));
                        if id==2 {
                            if !loading {session=Some(frame["result"]["sessionId"].as_str().context(tr!("The agent didn't return a conversation", "O agente não retornou uma conversa"))?.into());}
                            store.update_session(&work_id,|s|{s.thread.clone_from(&session);s.host=Some(selected.identity());Ok(())})?;
                            if selected.agent==Agent::Api && let Some(change)=model_change(&frame["result"],session.as_deref().expect("set by session/new or load"),&selected.qualified_model())? {
                                confirm_config=change["method"]=="session/set_config_option";
                                selecting_model=true;write(&mut stdin,change).await?;continue;
                            }
                        } else if confirm_config {
                            ensure!(model_option(&frame["result"]).is_some_and(|option|option["currentValue"]==selected.qualified_model()),tr!("The agent didn't confirm the selected model; nothing was sent", "O agente não confirmou o modelo selecionado; nenhum pedido foi enviado"));
                        }
                        selecting_model=false;
                        ready=true;deadline=None;
                        let _=events.send(Event::Account(selected.label().into()));
                        let _=events.send(Event::Models(vec![]));
                        let _=events.send(Event::Ready {thread:session.clone().expect("set by session/new or load"),messages:std::mem::take(&mut history)});
                    } else if let Some((_,text,attachments))=sending.take_if(|p|p.0==id) {
                        if !frame["error"].is_null() {
                            protocol(&events,"turn/completed",&json!({"turn":{"status":"failed"}}));
                            let _=events.send(Event::SendFailed(tr!("The agent didn't confirm the request. Check the history before sending again.", "O agente não confirmou o pedido. Confira o histórico antes de reenviar.").into()));
                        } else {
                            store.update_session(&work_id,|s|{
                                s.pending=None;s.pending_context=None;
                                if s.draft==text {s.draft.clear();}
                                if s.attachments==attachments {s.attachments.clear();}
                                Ok(())
                            })?;
                            let _=events.send(Event::Sent);
                            protocol(&events,"item/completed",&json!({"item":{"type":"agentMessage","id":agent_item,"text":agent_text,"content":agent_images.iter().map(|url|json!({"type":"image","url":url})).collect::<Vec<_>>()}}));
                            let status=if frame["result"]["stopReason"]=="cancelled" {"interrupted"}else{"completed"};
                            protocol(&events,"turn/completed",&json!({"turn":{"status":status}}));
                        }
                        for (id,permission) in permissions.drain() {
                            write(&mut stdin,response(&permission["id"],&json!({"outcome":{"outcome":"cancelled"}}))).await?;
                            protocol(&events,"forge/permissionResolved",&json!({"id":id}));
                        }
                        deadline=None;
                    }
                }
            }
        }
        Ok(())
    }.await;
    let _ = child.kill().await;
    let _ = child.wait().await;
    protocol(&events, "forge/disconnected", &json!({}));
    result
}
