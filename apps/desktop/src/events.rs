use super::*;
use serde_json::Value;

impl Forge {
    pub(super) fn protocol_event(&mut self, event: Value) {
        if let Some(work) = &self.work {
            self.activity.observe(&event, Path::new(&work.root));
        }
        let params = &event["params"];
        match event["method"].as_str().unwrap_or("") {
            "forge/toolActivity" if matches!(params["status"].as_str(), Some("completed" | "failed")) => self.refresh(),
            "forge/permission" => {
                let request = &params["request"];
                let reason = request["reason"].as_str().unwrap_or(tr!("This action needs permission from the host.", "Esta ação precisa de autorização do host."));
                let action = request["command"].as_str().or_else(|| request["grantRoot"].as_str()).unwrap_or("");
                self.permission.push_back((params["id"].as_str().unwrap_or("").into(), format!("{reason}\n\n{action}")));
            }
            "serverRequest/resolved" | "forge/permissionResolved" => {
                let resolved = if event["method"] == "forge/permissionResolved" { params["id"].as_str().unwrap_or("").to_owned() } else { params["requestId"].to_string() };
                self.permission.retain(|(id, _)| id != &resolved);
            }
            "item/agentMessage/delta" => {
                let id = params["itemId"].as_str().unwrap_or("");
                let text = params["delta"].as_str().unwrap_or("");
                if let Some(message) = self.messages.iter_mut().find(|m| m.id == id) {
                    message.text.push_str(text);
                } else {
                    self.messages.push(Message { id: id.into(), role: "agent", text: text.into(), images: vec![], incomplete: true });
                }
                self.remeasure_message(id);
            }
            "item/completed" => {
                let item = &params["item"];
                if item["type"] == "agentMessage" && item["delivery"] == "async"
                    && item["questions"].as_array().is_some_and(|questions| !questions.is_empty()) {
                    self.reply_requested = true;
                    self.status = tr!("The agent is waiting for your reply. Write below.", "O agente aguarda sua resposta. Escreva abaixo.").into();
                }
                let role = match item["type"].as_str() {
                    Some("agentMessage") => Some("agent"),
                    Some("imageGeneration") if item["status"] == "completed" && item["savedPath"].is_string() => Some("agent"),
                    Some("userMessage") => Some("user"),
                    _ => None,
                };
                if let Some(role) = role {
                    let text = if role == "agent" {
                        item["text"].as_str().unwrap_or("").to_owned()
                    } else {
                        item["content"].as_array().into_iter().flatten().filter_map(|p|p["text"].as_str()).collect::<Vec<_>>().join("\n")
                    };
                    let id = item["id"].as_str().unwrap_or("");
                    if let Some(message) = self.messages.iter_mut().find(|m| m.id == id) {
                        message.text = text;
                        message.incomplete = false;
                        message.images = forge_desktop::attachments::message_images(item);
                    } else {
                        self.messages.push(Message { id: id.into(), role, text, images: forge_desktop::attachments::message_images(item), incomplete: false });
                    }
                    self.remeasure_message(id);
                }
                self.refresh();
            }
            "turn/started" => { self.activity.start(); self.busy = true; self.reply_requested = false; self.error = None; self.status = tr!("Working…", "Trabalhando…").into(); }
            "turn/completed" => {
                self.activity.finish(match params["turn"]["status"].as_str() {
                    Some("completed") => activity::Phase::Finished,
                    Some("interrupted") => activity::Phase::Interrupted,
                    _ => activity::Phase::Failed,
                });
                self.busy = false;
                self.reply_requested = false;
                self.permission.clear();
                self.question.clear();
                self.status = match params["turn"]["status"].as_str() {
                    Some("completed") => tr!("Reply complete", "Resposta concluída"),
                    Some("interrupted") => tr!("Stopped. You can continue.", "Interrompido. Você pode continuar."),
                    _ => tr!("The agent stopped; check the reply.", "O agente parou; confira a resposta."),
                }.into();
                if params["turn"]["status"] == "failed" {
                    self.error = Some(host::error_message(&params["turn"]["error"]));
                }
                self.refresh();
            }
            "forge/questions" => {
                if let Ok(request) = serde_json::from_value(params["questions"].clone()) {
                    self.question.push_back((params["id"].as_str().unwrap_or("").into(), request));
                }
            }
            "forge/questionsResolved" => {
                self.question.retain(|(id,_)|params["id"].as_str()!=Some(id));
            }
            "forge/disconnected" => {
                self.activity.finish(activity::Phase::Disconnected);
                self.commands = None;
                self.task = None;
                self.queued = None;
                self.ready = false;
                self.busy = false;
                self.reply_requested = false;
                self.permission.clear();
                self.question.clear();
                self.status = tr!("Agent disconnected", "Agente desconectado").into();
                self.error.get_or_insert_with(|| tr!("The connection closed. Your work was kept; reconnect to check the history.", "Conexão encerrada. O trabalho foi preservado; reconecte para conferir o histórico.").into());
            }
            "account/login/completed" => {
                if params["success"] == true { self.command(Command::Login); }
                else { self.login = None; self.error = Some(tr!("Sign-in was cancelled or not completed.", "Entrada cancelada ou não concluída.").into()); }
            }
            "forge/unsupportedInteraction" => self.error = Some(tr!("The host asked for something this version doesn't support yet. Nothing was approved.", "O host pediu uma interação que esta versão ainda não suporta. Nenhuma aprovação foi concedida.").into()),
            "error" => {
                if params["willRetry"] == true {
                    self.status = tr!("The service is trying to restore the connection. Please wait; no need to resend.", "O serviço está tentando recuperar a conexão. Aguarde; não é necessário reenviar.").into();
                } else {
                    self.error = Some(host::error_message(&params["error"]));
                }
            }
            _ => {}
        }
    }

    fn remeasure_message(&self, id: &str) {
        if let Some(index) = self.messages.iter().position(|m| m.id == id)
            && index < self.scroll.item_count()
        {
            self.scroll.remeasure_items(index..index + 1);
        }
    }
}
