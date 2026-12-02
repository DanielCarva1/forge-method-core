//! Durable work records. The host owns execution; Forge does not prescribe a method.
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Mutex, sync::PoisonError, time::Duration};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Paused,
    Waiting,
    Completed,
    Cancelled,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    pub summary: String,
    #[serde(default)]
    pub observations: Vec<String>,
    #[serde(default)]
    pub limitations: Vec<String>,
    #[serde(default)]
    pub artifacts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub id: String,
    pub root: String,
    pub revision: u64,
    pub objective: String,
    pub done_when: Vec<String>,
    pub status: Status,
    pub delivery: Option<Delivery>,
    /// User references and readable historical material; never active obligations.
    #[serde(default)]
    pub attachments: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PendingContext {
    /// Last user message observed before this submission; never match older repeats.
    pub after_user: Option<String>,
    pub expected_text: String,
    pub expected_images: Vec<String>,
    pub attachments: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub thread: Option<String>,
    /// Integration identity; old profiles without it belong to the original host.
    #[serde(default)]
    pub host: Option<String>,
    pub draft: String,
    /// Files attached to the unsent message; preserved across restart/failure.
    #[serde(default)]
    pub attachments: Vec<String>,
    /// Persisted BEFORE sending. Cleared only after a definite host response/reconciliation.
    pub pending: Option<String>,
    /// Optional for profiles saved by older versions; those need explicit review.
    #[serde(default)]
    pub pending_context: Option<PendingContext>,
}

/// A writer connection and a reader connection on the same WAL database. Reads
/// never wait for a write: a background draft write held the one connection for
/// 14-264 ms on a loaded machine, and the UI reads the session on every poll.
/// Reads see the last committed write; read-modify-writes stay on the writer.
pub struct Store(Mutex<Connection>, Mutex<Connection>);
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let version: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            version <= 1,
            "This Forge database needs a newer application; nothing was changed"
        );
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS work (id TEXT PRIMARY KEY, body TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS revision (id TEXT NOT NULL REFERENCES work(id), revision INTEGER NOT NULL, body TEXT NOT NULL, PRIMARY KEY(id, revision));
            CREATE TABLE IF NOT EXISTS session (id TEXT PRIMARY KEY REFERENCES work(id), body TEXT NOT NULL);
            PRAGMA user_version=1;")?;
        let reader = Connection::open(path)?;
        reader.busy_timeout(Duration::from_secs(5))?;
        reader.pragma_update(None, "query_only", true)?;
        Ok(Self(Mutex::new(conn), Mutex::new(reader)))
    }

    pub fn create(&self, root: &Path, objective: &str) -> Result<Work> {
        ensure!(root.is_dir(), "Choose an existing project folder");
        let work = Work {
            id: uuid::Uuid::new_v4().to_string(),
            root: root.canonicalize()?.to_string_lossy().into(),
            revision: 0,
            objective: objective.into(),
            done_when: vec![],
            status: Status::Active,
            delivery: None,
            attachments: vec![],
        };
        let conn = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        conn.execute(
            "INSERT INTO work VALUES (?1,?2)",
            params![work.id, serde_json::to_string(&work)?],
        )?;
        Ok(work)
    }

    pub fn list(&self) -> Result<Vec<Work>> {
        let conn = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stmt = conn.prepare("SELECT body FROM work ORDER BY rowid DESC")?;
        stmt.query_map([], |r| r.get::<_, String>(0))?
            .map(|r| Ok(serde_json::from_str(&r?)?))
            .collect()
    }

    /// Opening a known folder resumes its newest work; creating another is explicit.
    pub fn open_project(&self, root: &Path) -> Result<Work> {
        let root = root.canonicalize()?;
        if let Some(work) = self
            .list()?
            .into_iter()
            .find(|w| Path::new(&w.root) == root)
        {
            return Ok(work);
        }
        self.create(&root, "")
    }

    pub fn read(&self, id: &str) -> Result<Work> {
        let conn = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let body: String =
            conn.query_row("SELECT body FROM work WHERE id=?1", [id], |r| r.get(0))?;
        Ok(serde_json::from_str(&body)?)
    }

    /// Optimistic revision check and history snapshot commit in ONE SQLite transaction.
    pub fn save(&self, next: Work, expected: u64) -> Result<Work> {
        self.save_with_delivery(next, expected, None)
    }

    fn save_with_delivery(
        &self,
        mut next: Work,
        expected: u64,
        delivery: Option<Delivery>,
    ) -> Result<Work> {
        let mut conn = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let body: String = tx.query_row("SELECT body FROM work WHERE id=?1", [&next.id], |r| {
            r.get(0)
        })?;
        let previous: Work = serde_json::from_str(&body)?;
        ensure!(
            previous.revision == expected,
            "Work changed; read it again before updating"
        );
        ensure!(
            previous.root == next.root,
            "Cannot change the folder of an existing work record"
        );
        if next.status == Status::Completed {
            ensure!(
                next.delivery
                    .as_ref()
                    .is_some_and(|r| !r.summary.trim().is_empty()),
                "Completion needs an inspectable delivery summary"
            );
        }
        // A changed agreement never silently carries forward an earlier completion.
        if previous.objective != next.objective || previous.done_when != next.done_when {
            next.delivery = None;
            if next.status == Status::Completed {
                next.status = Status::Active;
            }
        }
        if let Some(delivery) = delivery {
            ensure!(
                !delivery.summary.trim().is_empty(),
                "Completion needs an inspectable delivery summary"
            );
            next.delivery = Some(delivery);
            next.status = Status::Completed;
        }
        next.revision = expected.checked_add(1).context("Revision overflow")?;
        tx.execute(
            "INSERT INTO revision VALUES (?1,?2,?3)",
            params![next.id, i64::try_from(expected)?, body],
        )?;
        tx.execute(
            "UPDATE work SET body=?2 WHERE id=?1",
            params![next.id, serde_json::to_string(&next)?],
        )?;
        tx.commit()?;
        Ok(next)
    }

    pub fn history(&self, id: &str) -> Result<Vec<Work>> {
        let conn = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stmt = conn.prepare("SELECT body FROM revision WHERE id=?1 ORDER BY revision")?;
        stmt.query_map([id], |r| r.get::<_, String>(0))?
            .map(|r| Ok(serde_json::from_str(&r?)?))
            .collect()
    }

    pub fn session(&self, id: &str) -> Result<Session> {
        let conn = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let value: Option<String> = conn
            .query_row("SELECT body FROM session WHERE id=?1", [id], |r| r.get(0))
            .optional()?;
        Ok(match value {
            Some(body) => serde_json::from_str(&body)?,
            None => Session::default(),
        })
    }

    pub fn update_session(
        &self,
        id: &str,
        change: impl FnOnce(&mut Session) -> Result<()>,
    ) -> Result<()> {
        let mut conn = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Self::write_session(&mut conn, id, change)
    }

    /// Per-keystroke draft save without waiting for the disk flush, which stalled
    /// typing for hundreds of ms under disk load. An app crash keeps the draft; an
    /// OS crash may lose the last keystrokes. Every other write stays fully synced.
    pub fn save_draft(&self, id: &str, text: String) -> Result<()> {
        Self::write_draft(
            &mut self.0.lock().unwrap_or_else(PoisonError::into_inner),
            id,
            text,
        )
    }

    /// A draft write never runs the WAL checkpoint: its disk flush took up to 400 ms
    /// on the UI thread every ~1,000 drafts. The next fully synced write checkpoints.
    fn write_draft(conn: &mut Connection, id: &str, text: String) -> Result<()> {
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "wal_autocheckpoint", 0)?;
        let saved = Self::write_session(conn, id, |s| {
            s.draft = text;
            Ok(())
        });
        conn.pragma_update(None, "wal_autocheckpoint", 1000)?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        saved
    }

    fn write_session(
        conn: &mut Connection,
        id: &str,
        change: impl FnOnce(&mut Session) -> Result<()>,
    ) -> Result<()> {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let value: Option<String> = tx
            .query_row("SELECT body FROM session WHERE id=?1", [id], |r| r.get(0))
            .optional()?;
        let mut session = match value {
            Some(body) => serde_json::from_str(&body)?,
            None => Session::default(),
        };
        change(&mut session)?;
        tx.execute(
            "INSERT INTO session VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET body=excluded.body",
            params![id, serde_json::to_string(&session)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Bound by the desktop to the selected work. The model cannot supply a different ID.
    pub fn tool(&self, id: &str, args: &serde_json::Value) -> Result<Work> {
        let mut work = self.read(id)?;
        let delivery = match args["operation"].as_str() {
            Some("read") => return Ok(work),
            Some("update") => {
                if let Some(s) = args["objective"].as_str() {
                    work.objective = s.into();
                }
                if let Some(v) = args.get("done_when") {
                    work.done_when = Vec::deserialize(v)?;
                }
                if let Some(v) = args.get("status") {
                    work.status = Status::deserialize(v)?;
                    ensure!(
                        work.status != Status::Completed,
                        "Use deliver to record completion"
                    );
                }
                None
            }
            Some("deliver") => {
                work.objective = args["objective"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .context("Include the latest agreed objective with the delivery")?
                    .into();
                work.done_when = Vec::deserialize(args.get("done_when").context(
                    "Include the latest done_when with the delivery; an empty list is allowed",
                )?)?;
                Some(Delivery::deserialize(&args["delivery"])?)
            }
            _ => bail!("Expected read, update or deliver"),
        };
        let revision = args["revision"]
            .as_u64()
            .context("Read the current revision before changing work")?;
        self.save_with_delivery(work, revision, delivery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_saves_skip_the_flush_but_other_writes_stay_fully_synced() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("state.db"))?;
        let work = store.create(dir.path(), "Poem")?;
        store.save_draft(&work.id, "First line".into())?;
        assert_eq!(store.session(&work.id)?.draft, "First line");
        let sync: u32 = store
            .0
            .lock()
            .unwrap()
            .pragma_query_value(None, "synchronous", |r| r.get(0))?;
        assert_eq!(sync, 2, "FULL must be restored after a draft save");
        let checkpoint: u32 =
            store
                .0
                .lock()
                .unwrap()
                .pragma_query_value(None, "wal_autocheckpoint", |r| r.get(0))?;
        assert_eq!(
            checkpoint, 1000,
            "Other writes must still checkpoint the WAL"
        );
        Ok(())
    }
    #[test]
    fn reads_do_not_wait_for_a_write_and_see_only_committed_data() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("state.db"))?;
        let work = store.create(dir.path(), "Poem")?;
        store.save_draft(&work.id, "Committed".into())?;
        // A write in progress holds the writer: it has not committed yet.
        let writer = store.0.lock().unwrap();
        writer.execute_batch("BEGIN IMMEDIATE; UPDATE session SET body='{}';")?;
        assert_eq!(store.session(&work.id)?.draft, "Committed");
        assert_eq!(store.read(&work.id)?.objective, "Poem");
        assert_eq!(store.list()?.len(), 1);
        writer.execute_batch("ROLLBACK;")?;
        drop(writer);
        store.save_draft(&work.id, "Newer".into())?;
        assert_eq!(store.session(&work.id)?.draft, "Newer");
        let reader = store.1.lock().unwrap();
        assert!(
            reader
                .execute_batch("UPDATE session SET body='{}';")
                .is_err()
        );
        Ok(())
    }
    #[test]
    fn reopening_folder_preserves_work_and_unchanged_agreement_preserves_delivery() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("state.db"))?;
        let work = store.create(dir.path(), "Poem")?;
        let same = store.open_project(&dir.path().join("."))?;
        assert_eq!(work.id, same.id);
        assert_eq!(store.list()?.len(), 1);
        store.tool(&work.id, &serde_json::json!({"operation":"deliver","revision":0,"objective":"Poem","done_when":[],"delivery":{"summary":"Written"}}))?;
        let same = store.tool(
            &work.id,
            &serde_json::json!({"operation":"update","revision":1,"objective":"Poem"}),
        )?;
        assert_eq!(same.status, Status::Completed);
        assert!(same.delivery.is_some());
        let changed = store.tool(
            &work.id,
            &serde_json::json!({"operation":"update","revision":2,"objective":"Song"}),
        )?;
        assert_eq!(changed.status, Status::Active);
        assert!(changed.delivery.is_none());
        Ok(())
    }
    #[test]
    fn stale_writer_cannot_overwrite_agreement_or_completion() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = Store::open(&dir.path().join("forge.db"))?;
        let b = Store::open(&dir.path().join("forge.db"))?;
        let work = a.create(dir.path(), "Write a poem")?;
        let mut changed = work.clone();
        changed.done_when = vec!["Four verses".into()];
        a.save(changed, 0)?;
        assert!(b.save(work.clone(), 0).is_err());
        let complete = a.tool(&work.id, &serde_json::json!({"operation":"deliver","revision":1,"objective":"Write a poem","done_when":["Four verses"],"delivery":{"summary":"Poem written","artifacts":["poem.txt"]}}))?;
        assert_eq!(complete.status, Status::Completed);
        let changed = a.tool(&work.id, &serde_json::json!({"operation":"update","revision":2,"objective":"Write a song","status":"active"}))?;
        assert!(changed.delivery.is_none());
        assert_eq!(a.history(&work.id)?.len(), 3);
        Ok(())
    }
    #[test]
    fn restart_keeps_draft_and_uncertain_send_separate_from_work_revision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("state.db");
        let a = Store::open(&path)?;
        let work = a.create(dir.path(), "A webpage")?;
        a.update_session(&work.id, |s| {
            *s = Session {
                thread: Some("thread-1".into()),
                host: Some("codex".into()),
                draft: "next idea".into(),
                attachments: vec!["reference.png".into()],
                pending: Some("sent idea".into()),
                pending_context: Some(PendingContext {
                    after_user: Some("last-confirmed-user".into()),
                    expected_text: "sent idea".into(),
                    expected_images: vec!["reference.png".into()],
                    attachments: vec!["reference.png".into()],
                }),
            };
            Ok(())
        })?;
        drop(a);
        let b = Store::open(&path)?;
        assert_eq!(b.session(&work.id)?.pending.as_deref(), Some("sent idea"));
        assert_eq!(
            b.session(&work.id)?
                .pending_context
                .unwrap()
                .after_user
                .as_deref(),
            Some("last-confirmed-user")
        );
        let legacy: Session = serde_json::from_value(
            serde_json::json!({"thread":"legacy","draft":"idea","pending":"sent idea"}),
        )?;
        assert!(legacy.pending_context.is_none());
        assert_eq!(legacy.pending.as_deref(), Some("sent idea"));
        assert_eq!(b.session(&work.id)?.attachments, ["reference.png"]);
        assert_eq!(b.read(&work.id)?.revision, 0);
        assert!(
            b.tool(
                &work.id,
                &serde_json::json!({"operation":"deliver","revision":0,"objective":"A webpage","done_when":[],"delivery":{"summary":" "}})
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn delivery_atomically_replaces_agreement_and_preserves_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("state.db"))?;
        let work = store.create(dir.path(), "Invitation at 18:30")?;
        let first = store.tool(
            &work.id,
            &serde_json::json!({
                "operation":"deliver", "revision":0,
                "objective":"Invitation at 18:30", "done_when":["Shows 18:30"],
                "delivery":{"summary":"Original invitation", "artifacts":["invitation.html"]}
            }),
        )?;
        let revised = serde_json::json!({
            "operation":"deliver", "revision":1,
            "objective":"Invitation at 23:00", "done_when":["Shows 23:00"],
            "delivery":{"summary":"Revised invitation", "artifacts":["invitation.html"]}
        });
        let next = store.tool(&work.id, &revised)?;
        assert_eq!(next.revision, first.revision + 1);
        assert_eq!(next.status, Status::Completed);
        assert_eq!(next.objective, "Invitation at 23:00");
        assert_eq!(next.done_when, ["Shows 23:00"]);
        assert_eq!(
            next.delivery.as_ref().unwrap().summary,
            "Revised invitation"
        );
        let history = store.history(&work.id)?;
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].objective, first.objective);
        assert_eq!(
            history[1].delivery.as_ref().unwrap().summary,
            "Original invitation"
        );
        assert!(store.tool(&work.id, &revised).is_err());
        for field in ["objective", "done_when", "delivery"] {
            let mut incomplete = revised.clone();
            incomplete["revision"] = serde_json::json!(2);
            incomplete.as_object_mut().unwrap().remove(field);
            assert!(store.tool(&work.id, &incomplete).is_err());
        }
        assert_eq!(
            serde_json::to_value(store.read(&work.id)?)?,
            serde_json::to_value(next)?
        );
        assert_eq!(store.history(&work.id)?.len(), 2);
        Ok(())
    }

    #[test]
    fn concurrent_draft_save_cannot_clear_host_reference_or_pending_send() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("state.db");
        let a = Store::open(&path)?;
        let b = Store::open(&path)?;
        let work = a.create(dir.path(), "A result")?;
        a.update_session(&work.id, |s| {
            s.thread = Some("host-thread".into());
            s.pending = Some("message".into());
            Ok(())
        })?;
        b.update_session(&work.id, |s| {
            s.draft = "next message".into();
            Ok(())
        })?;
        let session = a.session(&work.id)?;
        assert_eq!(session.thread.as_deref(), Some("host-thread"));
        assert_eq!(session.pending.as_deref(), Some("message"));
        assert_eq!(session.draft, "next message");
        assert!(
            b.update_session(&work.id, |s| {
                s.pending = None;
                bail!("simulate failed update")
            })
            .is_err()
        );
        assert!(a.session(&work.id)?.pending.is_some());
        Ok(())
    }
}
