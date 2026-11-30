use forge_desktop::tr;
use serde_json::Value;
use std::{collections::VecDeque, path::Path};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Phase {
    #[default]
    Idle,
    Working,
    Finished,
    Interrupted,
    Failed,
    Disconnected,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Status {
    Running,
    Completed,
    Failed,
    Unconfirmed,
}

#[derive(Clone, PartialEq)]
pub(super) struct Entry {
    pub id: String,
    pub label: String,
    pub file: Option<String>,
    pub status: Status,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Activity {
    pub phase: Phase,
    pub entries: VecDeque<Entry>,
}

impl Activity {
    pub fn start(&mut self) {
        self.entries.clear();
        self.phase = Phase::Working;
    }

    pub fn finish(&mut self, phase: Phase) {
        self.phase = phase;
        for entry in &mut self.entries {
            if entry.status == Status::Running {
                entry.status = Status::Unconfirmed;
            }
        }
    }

    pub fn headline(&self) -> &str {
        if self.phase == Phase::Working {
            return self
                .entries
                .iter()
                .rev()
                .find(|e| e.status == Status::Running)
                .map(|e| e.label.as_str())
                .unwrap_or(tr!("Agent working…", "Agente trabalhando…"));
        }
        match self.phase {
            Phase::Finished => tr!(
                "The agent finished this step",
                "O agente encerrou esta etapa"
            ),
            Phase::Interrupted => tr!("Work stopped", "Trabalho interrompido"),
            Phase::Failed => tr!(
                "The agent ran into a problem",
                "O agente encontrou um problema"
            ),
            Phase::Disconnected => tr!(
                "This step lost its connection",
                "Esta etapa perdeu a conexão"
            ),
            _ => tr!("Agent activity", "Atividade do agente"),
        }
    }

    pub fn observe(&mut self, event: &Value, root: &Path) {
        if self.phase != Phase::Working {
            return;
        }
        let method = event["method"].as_str().unwrap_or("");
        let params = &event["params"];
        let (item, acp) = match method {
            "forge/toolActivity" => (params, true),
            "item/started" | "item/completed" => (&params["item"], false),
            _ => return,
        };
        let Some(id) = item[if acp { "toolCallId" } else { "id" }]
            .as_str()
            .filter(|id| !id.is_empty())
        else {
            return;
        };
        let label = if acp {
            item.get("kind")
                .map(|kind| match kind.as_str().unwrap_or("") {
                    "read" => tr!("Reading files", "Lendo arquivos"),
                    "edit" => tr!("Changing files", "Alterando arquivos"),
                    "delete" => tr!("Removing files", "Removendo arquivos"),
                    "move" => tr!("Organizing files", "Organizando arquivos"),
                    "search" => tr!("Searching", "Pesquisando"),
                    "execute" => tr!("Running a command", "Executando comando"),
                    "fetch" => tr!("Looking up information", "Consultando informações"),
                    _ => tr!("Running a tool", "Executando ferramenta"),
                })
        } else {
            Some(match item["type"].as_str().unwrap_or("") {
                "commandExecution" => tr!("Running a command", "Executando comando"),
                "fileChange" => tr!("Changing files", "Alterando arquivos"),
                "webSearch" => tr!("Searching", "Pesquisando"),
                "mcpToolCall" | "dynamicToolCall" => tr!("Running a tool", "Executando ferramenta"),
                "imageGeneration" => tr!("Creating an image", "Criando imagem"),
                _ => return,
            })
        };
        let file_field = if acp { "locations" } else { "changes" };
        let file = item.get(file_field).map(|locations| {
            locations
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v["path"].as_str())
                .map(|path| display_path(root, Path::new(path)))
        });
        let mut status = item
            .get("status")
            .map(|v| match v.as_str().unwrap_or("") {
                "completed" => Status::Completed,
                "failed" | "declined" => Status::Failed,
                "cancelled" | "interrupted" => Status::Unconfirmed,
                _ => Status::Running,
            })
            .or_else(|| {
                (!acp).then_some(if method == "item/completed" {
                    Status::Completed
                } else {
                    Status::Running
                })
            });
        if !acp
            && (item["exitCode"].as_i64().is_some_and(|code| code != 0)
                || item["success"] == false
                || !item["error"].is_null())
        {
            status = Some(Status::Failed);
        }
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            if let Some(label) = label {
                entry.label = label.into();
            }
            if let Some(file) = file {
                entry.file = file;
            }
            if let Some(status) = status
                && (entry.status == Status::Running || status != Status::Running)
            {
                entry.status = status;
            }
        } else {
            if self.entries.len() == 16 {
                let index = self
                    .entries
                    .iter()
                    .position(|e| e.status != Status::Running)
                    .unwrap_or(0);
                self.entries.remove(index);
            }
            self.entries.push_back(Entry {
                id: id.into(),
                label: label
                    .unwrap_or(tr!("Running a tool", "Executando ferramenta"))
                    .into(),
                file: file.flatten(),
                status: status.unwrap_or(Status::Running),
            });
        }
    }
}

pub(super) fn display_path(root: &Path, path: &Path) -> String {
    let relative = if path.is_absolute() {
        path.strip_prefix(root)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
    } else {
        Some(path)
    };
    let path = relative
        .filter(|p| {
            !p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        })
        .unwrap_or_else(|| Path::new(path.file_name().unwrap_or_default()));
    path.to_string_lossy()
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::json;

    #[test]
    fn activity_handles_partial_parallel_terminal_and_bounded_updates() {
        forge_desktop::i18n::set(forge_desktop::i18n::Lang::En);
        let root = Path::new("D:/project");
        let mut activity = Activity::default();
        activity.start();
        let update = |params| json!({"method":"forge/toolActivity","params":params});
        activity.observe(&update(json!({"toolCallId":"a","kind":"edit","locations":[{"path":"D:/project/index.html"}],"status":"in_progress"})), root);
        activity.observe(
            &update(json!({"toolCallId":"b","kind":"execute","status":"in_progress"})),
            root,
        );
        activity.observe(
            &update(json!({"toolCallId":"a","status":"completed"})),
            root,
        );
        assert!(activity.entries[0].status == Status::Completed);
        assert_eq!(activity.entries[0].label, "Changing files");
        assert_eq!(activity.entries[0].file.as_deref(), Some("index.html"));
        assert_eq!(activity.headline(), "Running a command");
        activity.observe(
            &update(json!({"toolCallId":"a","status":"in_progress"})),
            root,
        );
        assert!(
            activity.entries[0].status == Status::Completed,
            "Late updates cannot revive completed work"
        );
        activity.finish(Phase::Disconnected);
        assert!(activity.entries[1].status == Status::Unconfirmed);
        activity.observe(
            &update(json!({"toolCallId":"b","status":"completed"})),
            root,
        );
        assert!(activity.entries[1].status == Status::Unconfirmed);
        activity.start();
        for n in 0..40 {
            activity.observe(&json!({"method":"item/completed","params":{"item":{"id":n.to_string(),"type":"commandExecution","status":if n==39 {"failed"}else{"completed"}}}}),root);
        }
        assert_eq!(activity.entries.len(), 16);
        assert!(activity.entries.back().unwrap().status == Status::Failed);
        activity.observe(
            &json!({"method":"item/agentMessage/delta","params":{"delta":"private text"}}),
            root,
        );
        assert_eq!(activity.entries.len(), 16);
        assert_eq!(
            display_path(root, Path::new("D:/elsewhere/private.txt")),
            "private.txt"
        );
        assert_eq!(
            display_path(root, Path::new("../private.txt")),
            "private.txt"
        );
        activity.start();
        activity.observe(&json!({"method":"item/started","params":{"item":{"id":"unknown","type":"newFutureTool"}}}), root);
        assert!(activity.entries.is_empty());
    }
}
