use super::*;
use anyhow::{Context, ensure};
use core::prelude::v1::test;
use forge_desktop::connection::{Agent, Connection};
use serde_json::{Value, json};

fn until(rx: &mpsc::Receiver<Event>, mut predicate: impl FnMut(Event) -> bool) -> Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(12);
    while std::time::Instant::now() < deadline {
        if let Ok(event) = rx.recv_timeout(Duration::from_millis(100)) {
            if let Event::Error(error) = &event {
                return Err(anyhow::anyhow!(error.clone()));
            }
            if predicate(event) {
                return Ok(());
            }
        }
    }
    anyhow::bail!("ACP fixture timed out")
}
fn peer(project: &Path) -> Value {
    for _ in 0..30 {
        if let Ok(bytes) = std::fs::read(project.join(".acp-peer.json"))
            && let Ok(value) = serde_json::from_slice(&bytes)
        {
            return value;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("Cannot read peer counters")
}
#[test]
#[ignore = "Controlled ACP subprocess; run -Area Providers"]
fn acp_permissions_interruption_and_unknown_sends_preserve_work() -> Result<()> {
    let fixture =
        PathBuf::from(std::env::var_os("FORGE_ACP_TEST_HOST").context("Run -Area Providers")?);
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    for scenario in ["allow", "deny", "interrupt", "lost_reply", "model"] {
        let directory = tempfile::tempdir()?;
        let data = directory.path().to_owned();
        let project = data.join("project");
        std::fs::create_dir(&project)?;
        std::fs::write(project.join("keep.txt"), "Existing work")?;
        std::fs::write(
            project.join(".acp-peer.json"),
            serde_json::to_vec(&json!({"scenario":scenario,"prompts":0,"loads":0,"cancels":0}))?,
        )?;
        let store = Arc::new(Store::open(&data.join("forge.sqlite3"))?);
        let work = store.create(&project, "Keep work")?;
        store.update_session(&work.id, |s| {
            s.draft = "Keep existing files".into();
            Ok(())
        })?;
        let selected = Connection {
            agent: if scenario == "model" {
                Agent::Api
            } else {
                Agent::Claude
            },
            executable: fixture.to_string_lossy().into(),
            provider: "deepseek".into(),
            model: "deepseek-chat".into(),
        };
        let start = || {
            let (events, rx) = mpsc::channel();
            let (tx, commands) = tokio::sync::mpsc::unbounded_channel();
            let store = store.clone();
            let id = work.id.clone();
            let data = data.clone();
            let selected = selected.clone();
            let task = runtime.spawn(async move {
                forge_desktop::acp::run(
                    selected,
                    (scenario == "model").then(|| "test-not-a-real-key".into()),
                    store,
                    id,
                    &data,
                    events,
                    commands,
                )
                .await
            });
            (rx, tx, task)
        };
        let (rx, tx, task) = start();
        until(&rx, |e| matches!(e, Event::Ready { .. }))?;
        if scenario == "model" {
            ensure!(peer(&project)["model"] == "deepseek/deepseek-chat");
        }
        tx.send(Command::Send {
            text: "Keep existing files".into(),
            model: None,
        })?;
        if scenario == "lost_reply" {
            until(
                &rx,
                |e| matches!(e,Event::Protocol(p) if p["method"]=="forge/disconnected"),
            )?;
            ensure!(runtime.block_on(task)?.is_err());
            ensure!(store.session(&work.id)?.pending.is_some());
            let (rx, tx, task) = start();
            let mut restored = false;
            until(&rx, |e| {
                if let Event::Ready { messages, .. } = e {
                    restored = messages.iter().any(|m| m.text == "Partial work");
                    true
                } else {
                    false
                }
            })?;
            ensure!(restored && store.session(&work.id)?.pending.is_some());
            tx.send(Command::Send {
                text: "Keep existing files".into(),
                model: None,
            })?;
            until(&rx, |e| matches!(e, Event::SendFailed(_)))?;
            ensure!(
                peer(&project)["prompts"] == 1,
                "Reconnect replayed an unknown request"
            );
            tx.send(Command::Close)?;
            runtime.block_on(task)??;
        } else {
            let mut updates = vec![];
            until(&rx, |event| {
                if let Event::Protocol(event) = event
                    && event["method"] == "forge/toolActivity"
                {
                    updates.push(event["params"].clone());
                }
                updates.len() == 2
            })?;
            ensure!(
                updates[0]["kind"] == "edit" && updates[0]["locations"][0]["path"] == "partial.txt"
            );
            ensure!(updates[0].get("rawInput").is_none());
            ensure!(
                updates[1]["status"] == "completed" && updates[1].get("kind").is_none(),
                "Partial activity updates must preserve omitted fields"
            );
            if scenario == "interrupt" {
                tx.send(Command::Interrupt)?;
            } else {
                let mut permission = String::new();
                until(&rx, |e| {
                    if let Event::Protocol(p) = e
                        && p["method"] == "forge/permission"
                    {
                        permission = p["params"]["id"].as_str().unwrap().into();
                        true
                    } else {
                        false
                    }
                })?;
                ensure!(
                    !project.join("partial.txt").exists(),
                    "No effect may precede explicit permission"
                );
                tx.send(Command::Permission {
                    id: permission,
                    allow: matches!(scenario, "allow" | "model"),
                })?;
            }
            until(
                &rx,
                |e| matches!(e,Event::Protocol(p) if p["method"]=="turn/completed"),
            )?;
            ensure!(store.session(&work.id)?.pending.is_none());
            ensure!(project.join("partial.txt").exists() == matches!(scenario, "allow" | "model"));
            if scenario != "interrupt" {
                ensure!(
                    peer(&project)["decision"]["optionId"]
                        == if matches!(scenario, "allow" | "model") {
                            "once"
                        } else {
                            "deny"
                        }
                );
            } else {
                ensure!(peer(&project)["cancels"] == 1);
            }
            tx.send(Command::Close)?;
            runtime.block_on(task)??;
        }
        ensure!(store.read(&work.id)? == work);
        ensure!(std::fs::read_to_string(project.join("keep.txt"))? == "Existing work");
        eprintln!("ACP {scenario}: PASS");
    }
    Ok(())
}
