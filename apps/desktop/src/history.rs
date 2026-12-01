//! Read projection only: Codex remains the owner of persisted conversations.
use crate::tr;
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;
use std::{ops::Range, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Agent,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Message {
    pub id: String,
    pub role: Role,
    pub text: String,
    pub incomplete: bool,
    pub images: Vec<String>,
}

/// Splits a long reply after blank lines outside code fences. A boundary depends only
/// on the text before it, so appending never moves the rows already shown.
pub fn rows(text: &str) -> Vec<Range<usize>> {
    const ROW: usize = 4096;
    let (mut rows, mut start, mut end, mut fence) = (vec![], 0, 0, false);
    for line in text.split_inclusive('\n').filter(|_| text.len() > ROW) {
        end += line.len();
        let code = line.trim_start();
        if code.starts_with("```") || code.starts_with("~~~") {
            fence = !fence;
        } else if !fence && code.is_empty() && line.ends_with('\n') && end - start >= ROW {
            rows.push(start..end);
            start = end;
        }
    }
    if start < text.len() || rows.is_empty() {
        rows.push(start..text.len());
    }
    rows
}

pub fn validate(thread: &Value, root: &str, expected: Option<&str>) -> Result<String> {
    let id = thread["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .context(tr!(
            "Codex didn't report the conversation.",
            "O Codex não informou a conversa."
        ))?;
    if expected.is_some_and(|expected| expected != id) {
        bail!(tr!(
            "Codex returned a different conversation. Nothing was resumed.",
            "O Codex retornou outra conversa. Nada foi retomado."
        ));
    }
    let returned = thread["cwd"]
        .as_str()
        .and_then(|p| Path::new(p).canonicalize().ok());
    let requested = Path::new(root).canonicalize().ok();
    if requested.is_none() || returned != requested {
        bail!(tr!(
            "This conversation belongs to another folder, or the folder isn't available.",
            "Esta conversa pertence a outra pasta ou a pasta não está disponível."
        ));
    }
    Ok(id.to_owned())
}

pub fn messages_from_turns(turns: &[Value]) -> Result<Vec<Message>> {
    let mut messages = Vec::new();
    for turn in turns {
        match turn.get("itemsView") {
            None => {}
            Some(Value::String(view)) if view == "full" => {}
            _ => bail!(tr!(
                "The history received is incomplete.",
                "O histórico recebido está incompleto."
            )),
        }
        for item in turn["items"].as_array().context(tr!(
            "The history received is incomplete.",
            "O histórico recebido está incompleto."
        ))? {
            let text = match item["type"].as_str() {
                Some("agentMessage") => item["text"].as_str().map(str::to_owned),
                Some("imageGeneration")
                    if item["status"] == "completed" && item["savedPath"].is_string() =>
                {
                    Some(tr!("Image created", "Imagem criada").into())
                }
                Some("userMessage") => item["content"].as_array().map(|content| {
                    content
                        .iter()
                        .filter_map(|part| part["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                }),
                _ => continue, // Tool traces are not conversation bubbles.
            }
            .context(tr!(
                "The history received is incomplete.",
                "O histórico recebido está incompleto."
            ))?;
            messages.push(Message {
                incomplete: item["type"] == "agentMessage" && turn["status"] != "completed",
                id: item["id"]
                    .as_str()
                    .context(tr!(
                        "The history received is incomplete.",
                        "O histórico recebido está incompleto."
                    ))?
                    .into(),
                role: if item["type"] == "userMessage" {
                    Role::User
                } else {
                    Role::Agent
                },
                text,
                images: crate::attachments::message_images(item),
            });
        }
    }
    Ok(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn history_preserves_partial_text_without_replaying_tools() {
        let result = messages_from_turns(json!([{"status":"interrupted","items":[
            {"type":"userMessage","id":"u","content":[{"type":"text","text":"Keep this decision"}]},
            {"type":"commandExecution","id":"tool","command":"never replay"},
            {"type":"agentMessage","id":"a","text":"Partial reply"}
        ]}]).as_array().unwrap())
        .unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].role, Role::User);
        assert_eq!(result[1].text, "Partial reply");
        assert!(result[1].incomplete);
        assert!(messages_from_turns(&[json!({})]).is_err());
    }

    #[test]
    fn rejects_wrong_thread_or_directory_before_resume() {
        let root = std::env::current_dir().unwrap();
        let root = root.to_str().unwrap();
        let thread = json!({"id":"one","cwd":root});
        assert!(validate(&thread, root, Some("one")).is_ok());
        assert!(validate(&thread, root, Some("two")).is_err());
        assert!(validate(&thread, "missing-directory", Some("one")).is_err());
    }

    #[test]
    fn long_replies_split_after_blank_lines_outside_code_and_keep_shown_rows() {
        let text = format!(
            "{}\n\n```\n{}\n\n```\n\nend",
            "a".repeat(5000),
            "b".repeat(5000)
        );
        let rows = rows(&text);
        assert_eq!(rows, [0..5002, 5002..10013, 10013..text.len()]);
        assert_eq!(rows[..1], super::rows(&text[..5100])[..1]);
        assert_eq!(super::rows("short\n\ntext"), vec![0..11]);
    }
}
