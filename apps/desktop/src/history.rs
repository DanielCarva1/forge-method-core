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

/// One list row of a reply: the part of its text shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub range: Range<usize>,
    /// The fence to reopen, as a range of the text, when the row starts inside fenced code.
    pub fence: Option<Range<usize>>,
    /// The row continues the previous one without a paragraph break.
    pub joined: bool,
}

/// Splits a long reply into rows of about 4 KB, so a stream lays out only a bounded
/// part of it: after a blank line outside code; between code lines, reopening the
/// fence; at any line after 6 KB; after a space in a line already over 1 KB outside
/// code; at 8 KB inside any line. A boundary depends only on the text before it, so
/// appending never moves the rows already shown.
pub fn rows(text: &str) -> Vec<Row> {
    const ROW: usize = 4096;
    const MAX: usize = 2 * ROW;
    const LINE: usize = ROW + ROW / 2;
    let (mut rows, mut row) = (vec![], Row::default());
    // The open fence (marker range, character, length), and whether this row holds code of it.
    let (mut fence, mut code, mut blank, mut at) =
        (None::<(Range<usize>, u8, usize)>, false, false, 0);
    for line in text.split_inclusive('\n').filter(|_| text.len() > ROW) {
        let trimmed = line.trim_start();
        let run = |c: u8| trimmed.bytes().take_while(|&b| b == c).count();
        // A line that is, or may still become, the closing fence stays with the code it closes.
        let closing = fence.as_ref().is_some_and(|&(_, c, len)| {
            let rest = &trimmed[run(c)..];
            (run(c) >= len || !line.ends_with('\n')) && rest.trim().is_empty()
        });
        let size = at - row.range.start;
        let split = match fence {
            Some(_) => code && !closing && size >= ROW,
            None => size >= LINE || (blank && size >= ROW),
        };
        if split {
            let joined = fence.is_some() || !blank;
            rows.push(Row {
                range: row.range.start..at,
                ..row
            });
            row = Row {
                range: at..at,
                fence: fence.as_ref().map(|f| f.0.clone()),
                joined,
            };
            code = false;
        }
        let end = at + line.len();
        loop {
            // Prose wraps anyway, so a long line breaks after a word; code only at the limit.
            let from = text.ceil_char_boundary((row.range.start + ROW).max(at + 1024));
            let until = text.floor_char_boundary(end.min(row.range.start + MAX));
            let cut = match text.get(from..until).and_then(|s| s.find(' ')) {
                Some(space) if fence.is_none() => from + space + 1,
                _ if end - row.range.start > MAX => text.ceil_char_boundary(
                    text.floor_char_boundary(row.range.start + MAX).max(at + 1),
                ),
                _ => break,
            };
            rows.push(Row {
                range: row.range.start..cut,
                ..row
            });
            row = Row {
                range: cut..cut,
                fence: fence.as_ref().map(|f| f.0.clone()),
                joined: true,
            };
        }
        blank = fence.is_none() && trimmed.is_empty();
        if closing && line.ends_with('\n') {
            fence = None;
        } else if fence.is_some() {
            code = true;
        } else if let Some(c) = (*b"`~")
            .into_iter()
            .find(|&c| run(c) >= 3 && (c == b'~' || !trimmed[run(c)..].contains('`')))
        {
            let indent = line.len() - trimmed.len();
            fence = Some((at..at + indent + run(c), c, run(c)));
            code = false;
        }
        at = end;
    }
    if row.range.start < text.len() || rows.is_empty() {
        rows.push(Row {
            range: row.range.start..text.len(),
            ..row
        });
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
            "{}

```
{}

```

end",
            "a".repeat(5000),
            "b".repeat(5000)
        );
        let ranges: Vec<_> = rows(&text).into_iter().map(|r| r.range).collect();
        assert_eq!(ranges, [0..5002, 5002..10007, 10007..text.len()]);
        assert_eq!(rows(&text)[2].fence, Some(5002..5005));
        assert_eq!(
            super::rows(
                "short

text"
            )
            .len(),
            1
        );
    }

    /// Rows of any shape stay bounded, cover the text, keep fences and never move once shown.
    #[test]
    fn replies_without_blank_lines_split_into_bounded_stable_rows() {
        let paragraph = "One long sentence with **bold** text. ".repeat(3000);
        let lines = (0..3000)
            .map(|n| {
                format!(
                    "log line {n}
"
                )
            })
            .collect::<String>();
        let code = format!(
            "Intro

~~~~json
{}~~~~
After the code.
",
            (0..3000)
                .map(|n| format!(
                    "  {{\"id\": {n}}},
```
"
                ))
                .collect::<String>()
        );
        let json = format!(
            "```json
{{{}}}
```
",
            (0..3000)
                .map(|n| format!("\"k{n}\":\"é{n}\","))
                .collect::<String>()
        );
        let prose = rows(&paragraph);
        assert!(
            prose
                .iter()
                .all(|r| r.range.len() <= 4200 && paragraph[r.range.clone()].ends_with(' '))
        );
        for text in [paragraph, lines, code, json] {
            let all = rows(&text);
            assert!(all.len() > 4, "{}", &text[..40]);
            assert_eq!(all.last().unwrap().range.end, text.len());
            for pair in all.windows(2) {
                assert_eq!(pair[0].range.end, pair[1].range.start);
            }
            for row in &all {
                assert!(row.range.len() <= 8192 + 64, "{row:?}");
                if let Some(fence) = &row.fence {
                    let marker = text[fence.clone()].trim_start();
                    assert!(marker == "```" || marker == "~~~~", "{marker:?}");
                    assert!(row.joined);
                }
            }
            for end in (0..text.len())
                .step_by(997)
                .filter(|&end| text.is_char_boundary(end))
            {
                let shown = rows(&text[..end]);
                assert_eq!(shown[..shown.len() - 1], all[..shown.len() - 1]);
            }
        }
    }
}
