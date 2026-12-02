#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod activity;
mod appearance;
mod connections;
mod drafts;
mod events;
#[cfg(test)]
mod journey_tests;
mod media;
mod panes;
mod preview;
#[cfg(test)]
mod provider_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod ui_tests;
mod view;
mod workspace;
use anyhow::Result;
use forge_core::{Store, Work};
use forge_desktop::{
    history::{Message, Role},
    host::{self, Command, Event},
    questions,
};
use forge_desktop::{tf, tr};
use gpui_kit::base::{Disableable, Selectable};
use gpui_kit::component::{
    ActiveTheme, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    input::{InputEvent, Textarea, TextareaState},
    text::TextView,
};
use gpui_kit::*;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};

struct Forge {
    store: Arc<Store>,
    drafts: Arc<drafts::Drafts>,
    data: PathBuf,
    runtime: Arc<tokio::runtime::Runtime>,
    works: Vec<Work>,
    work: Option<Work>,
    input: Entity<TextareaState>,
    messages: Vec<Arc<Message>>,
    rx: Option<mpsc::Receiver<Event>>,
    commands: Option<tokio::sync::mpsc::UnboundedSender<Command>>,
    task: Option<tokio::task::JoinHandle<()>>,
    ready: bool,
    busy: bool,
    activity: activity::Activity,
    reply_requested: bool,
    importing: Option<String>,
    close_after_import: bool,
    status: String,
    error: Option<String>,
    models: Vec<String>,
    account: Option<String>,
    model: Option<String>,
    clear_draft: bool,
    question: VecDeque<(String, questions::Questions)>,
    login: Option<(String, String)>,
    scroll: ListState,
    permission: VecDeque<(String, String)>,
    queued: Option<String>,
    layout: workspace::Layout,
    drag_start: std::rc::Rc<std::cell::Cell<Point<Pixels>>>,
    layout_dragging: bool,
    appearance: serde_json::Value,
    connection_editor: Option<connections::Editor>,
    materials: [Arc<Image>; 2],
    panes: Option<panes::Panes>,
    chrome: (Option<String>, bool, serde_json::Value),
    result_chrome: (Option<EntityId>, Option<String>, String, bool),
    _subscriptions: [Subscription; 2],
}

impl Forge {
    fn new(
        data: PathBuf,
        store: Arc<Store>,
        runtime: Arc<tokio::runtime::Runtime>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr!(
                    "Tell me what you want to create…",
                    "Conte o que você quer criar…"
                ))
                .submit_on_enter(true)
                .auto_grow(1, 2)
        });
        // Quitting writes keystroke drafts still queued for the background writer.
        let quit = cx.on_app_quit(|this, cx| {
            this.save_draft(cx);
            async {}
        });
        let owner = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            owner.update(cx, Forge::request_close).unwrap_or(true)
        });
        let subscription = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.send(window, cx);
            }
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                if let Some(work) = &this.work
                    && this.drafts.save(&work.id, text)
                {
                    let (drafts, store) = (this.drafts.clone(), this.store.clone());
                    let written = cx
                        .background_executor()
                        .spawn(async move { drafts.write_queued(&store) });
                    cx.spawn(async move |view, cx| {
                        if let Err(e) = written.await {
                            let _ = view.update(cx, |this, cx| {
                                this.error =
                                    Some(tf!("Draft not saved: {e}", "Rascunho não salvo: {e}"));
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
            }
        });
        let works = store.list().unwrap_or_default();
        let work = works.first().cloned();
        if let Some(work) = &work
            && let Ok(session) = store.session(&work.id)
        {
            input.update(cx, |s, cx| s.set_value(session.draft, window, cx));
        }
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                if view
                    .update(cx, |this, cx| {
                        if this.poll() {
                            this.publish(cx);
                            if this.clear_draft {
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let appearance = std::fs::read(data.join("preferences.json"))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_else(
                || serde_json::json!({"style":"obsidiana","theme":"system","contrast":false,"solid":false}),
            );
        if cfg!(test) && appearance["language"].is_null() {
            // Tests assert English copy; only an explicit saved language overrides.
            forge_desktop::i18n::set(forge_desktop::i18n::Lang::En);
        } else {
            forge_desktop::i18n::apply_preference(&appearance);
        }
        appearance::apply(&appearance, cx);
        cx.observe_window_appearance(window, |this, _window, cx| {
            if !matches!(this.appearance["theme"].as_str(), Some("dark" | "light")) {
                appearance::apply(&this.appearance, cx);
                cx.notify();
            }
        })
        .detach();
        let layout = workspace::Layout::load(&data.join("layout.json"));
        let scroll = ListState::new(0, ListAlignment::Bottom, px(300.));
        scroll.set_follow_mode(FollowMode::Tail);
        let mut app = Self {
            store,
            data,
            runtime,
            works,
            work,
            input,
            drafts: Default::default(),
            messages: vec![],
            rx: None,
            commands: None,
            task: None,
            ready: false,
            busy: false,
            activity: activity::Activity::default(),
            reply_requested: false,
            importing: None,
            close_after_import: false,
            status: tr!("Agent not connected", "Agente não conectado").into(),
            error: None,
            models: vec![],
            account: None,
            model: None,
            clear_draft: false,
            question: VecDeque::new(),
            login: None,
            permission: VecDeque::new(),
            queued: None,
            layout,
            drag_start: Default::default(),
            layout_dragging: false,
            appearance,
            connection_editor: None,
            materials: [
                Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    include_bytes!("../design/materials/obsidian-glass.png").to_vec(),
                )),
                Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    include_bytes!("../design/materials/mare-glass.png").to_vec(),
                )),
            ],
            panes: None,
            chrome: (None, false, serde_json::Value::Null),
            result_chrome: (None, None, String::new(), false),
            scroll,
            _subscriptions: [subscription, quit],
        };
        app.panes = Some(panes::Panes::new(&app, cx));
        cx.observe_self(Forge::publish).detach();
        cx.observe(&app.result(), |this, result, cx| {
            let preview = &result.read(cx).preview;
            let chrome = (
                preview.browser.as_ref().map(|b| b.entity_id()),
                preview.reference.clone(),
                preview.title.clone(),
                preview.loading(),
            );
            if this.result_chrome != chrome {
                this.result_chrome = chrome;
                cx.notify();
            }
        })
        .detach();
        app.resume_saved(cx);
        app.publish(cx);
        app
    }
    fn resume_saved(&mut self, cx: &mut Context<Self>) {
        if self.work.as_ref().is_some_and(|work| {
            self.store
                .session(&work.id)
                .is_ok_and(|s| s.thread.is_some())
        }) {
            self.connect(cx);
        }
    }
    fn refresh(&mut self) {
        if let Ok(works) = self.store.list() {
            self.works = works;
        }
        if let Some(work) = &self.work
            && let Ok(work) = self.store.read(&work.id)
        {
            self.work = Some(work);
        }
    }

    fn disconnect(&mut self) {
        self.activity.finish(activity::Phase::Disconnected);
        self.commands = None;
        // Closing the command channel lets host::run release its stdio process.
        // Dropping the handle detaches cleanup; it does not block the UI.
        self.task = None;
        self.rx = None;
        self.ready = false;
        self.busy = false;
        self.reply_requested = false;
        self.question.clear();
        self.permission.clear();
        self.login = None;
        self.queued = None;
    }
    fn save_draft(&mut self, cx: &mut Context<Self>) -> bool {
        // An acknowledged send may still be waiting for the next render to clear the
        // input: keep its text out, but still write keystrokes queued since.
        let text = (!self.clear_draft).then(|| self.input.read(cx).value().to_string());
        if let Some(work) = &self.work
            && let Err(error) = self.drafts.flush(&self.store, || match text {
                Some(text) => self.store.update_session(&work.id, |s| {
                    s.draft = text;
                    Ok(())
                }),
                None => Ok(()),
            })
        {
            self.error = Some(tf!(
                "Couldn't save the draft. The conversation stays open: {error}",
                "Não foi possível salvar o rascunho. A conversa continua aberta: {error}"
            ));
            cx.notify();
            return false;
        }
        true
    }

    fn select(&mut self, work: Work, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_draft(cx) {
            return;
        }
        self.disconnect();
        self.messages.clear();
        self.activity = activity::Activity::default();
        self.scroll.reset(0);

        self.error = None;
        let draft = self.store.session(&work.id).map_or_default(|s| s.draft);
        self.work = Some(work);
        self.input
            .update(cx, |s, cx| s.set_value(draft, window, cx));
        self.status = tr!(
            "Tell me what you want to create.",
            "Conte o que você quer criar."
        )
        .into();
        self.show_pane(0, cx);
        self.resume_saved(cx);
        cx.notify();
    }
    fn create(&mut self, root: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let result: Result<Work> = (|| {
            let root = root.unwrap_or_else(|| {
                self.data
                    .join("Projects")
                    .join(uuid::Uuid::new_v4().to_string())
            });
            std::fs::create_dir_all(&root)?;
            self.store.create(&root, "")
        })();
        match result {
            Ok(work) => {
                self.select(work, window, cx);
                self.refresh();
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.task.as_ref().is_some_and(|task| task.is_finished()) {
            self.task = None;
        }
        let Some(work) = &self.work else {
            return;
        };
        if self.task.is_some() {
            return;
        }
        self.error = None;
        self.status = tr!("Connecting…", "Conectando…").into();
        let (tx, rx) = mpsc::channel();
        let (commands, incoming) = tokio::sync::mpsc::unbounded_channel();
        let store = self.store.clone();
        let id = work.id.clone();
        let selected = self.appearance["host_executable"]
            .as_str()
            .map(PathBuf::from);
        let connection = forge_desktop::connection::Connection::read(&self.appearance);
        let data = self.data.clone();
        self.task = Some(self.runtime.spawn(async move {
            let result = async {
                if connection.agent != forge_desktop::connection::Agent::Codex {
                    forge_desktop::connection::check_session(&store, &id, &connection)?;
                    let key = connection.key()?;
                    return forge_desktop::acp::run(
                        connection,
                        key,
                        store,
                        id,
                        &data,
                        tx.clone(),
                        incoming,
                    )
                    .await;
                }
                let path = host::discover(
                    if connection.executable.is_empty() {
                        selected.as_deref()
                    } else {
                        Some(Path::new(&connection.executable))
                    },
                    std::env::var_os("FORGE_CODEX_EXE").as_deref(),
                    std::env::var_os("LOCALAPPDATA").as_deref(),
                    std::env::var_os("PATH").as_deref(),
                )?;
                host::run_with_executable(path, store, id, tx.clone(), incoming).await
            }
            .await;
            if let Err(e) = result {
                let _ = tx.send(Event::Error(e.to_string()));
            }
        }));
        self.rx = Some(rx);
        self.commands = Some(commands);
        cx.notify();
    }
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clear_draft || (self.busy && !self.reply_requested) {
            return;
        }
        // The host clears the stored draft only when it equals the sent text.
        let flushed = self
            .work
            .as_ref()
            .map(|w| self.drafts.flush(&self.store, || self.store.session(&w.id)));
        let session = match flushed.transpose() {
            Ok(session) => session,
            Err(e) => {
                // Nothing is sent; the text stays in the composer.
                self.error = Some(tf!("Draft not saved: {e}", "Rascunho não salvo: {e}"));
                cx.notify();
                return;
            }
        };
        if session.as_ref().is_some_and(|s| s.pending.is_some()) {
            self.error = Some(tr!("The previous send wasn't confirmed. Reconnect to check the history before sending again.", "O envio anterior não foi confirmado. Reconecte para conferir o histórico antes de reenviar.").into());
            cx.notify();
            return;
        }
        let mut text = self.input.read(cx).value().to_string();
        let has_attachments = session.is_some_and(|s| !s.attachments.is_empty());
        if (text.trim().is_empty() && !has_attachments)
            || self.attachments_loading()
            || !self.question.is_empty()
        {
            return;
        }
        if text.trim().is_empty() {
            text = "See the attachment.".into();
        }
        if self.work.is_none() {
            self.create(None, window, cx);
            self.input
                .update(cx, |s, cx| s.set_value(text.clone(), window, cx));
        }
        if !self.ready {
            if self.task.as_ref().is_some_and(|t| t.is_finished()) {
                self.disconnect();
            }
            self.queued = Some(text);
            self.connect(cx);
            self.busy = true;
            return;
        }
        self.error = None;
        self.reply_requested = false;
        self.busy = true;
        self.activity.start();
        self.status = tr!("Working…", "Trabalhando…").into();
        self.command(Command::Send {
            text,
            model: self.model.clone(),
        });
        cx.notify();
    }
    fn command(&mut self, command: Command) {
        if self
            .commands
            .as_ref()
            .is_none_or(|tx| tx.send(command).is_err())
        {
            self.error = Some(
                tr!(
                    "The connection closed. Reconnect to continue.",
                    "Conexão encerrada. Reconecte para continuar."
                )
                .into(),
            );
            self.busy = false;
            self.ready = false;
            self.activity.finish(activity::Phase::Disconnected);
        }
    }

    fn resolve_pending(&mut self, received: bool, cx: &mut Context<Self>) {
        if !self.ready || self.busy {
            return;
        }
        if let Some(work) = &self.work {
            let result = self.store.update_session(&work.id, |session| {
                let pending = session.pending.take();
                let context = session.pending_context.take();
                if received {
                    if pending.as_ref().is_some_and(|text| *text == session.draft) {
                        session.draft.clear();
                    }
                    if context.is_some_and(|context| context.attachments == session.attachments) {
                        session.attachments.clear();
                    }
                }
                Ok(())
            });
            match result {
                Ok(()) => {
                    self.error = None;
                    self.clear_draft = received;
                }
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        cx.notify();
    }

    fn interrupt(&mut self) {
        if !self.ready {
            self.disconnect();
            self.status = tr!(
                "Send cancelled. Your draft was kept.",
                "Envio cancelado. Seu rascunho foi preservado."
            )
            .into();
        } else {
            self.command(Command::Interrupt);
        }
    }
    fn poll(&mut self) -> bool {
        let events = self
            .rx
            .as_ref()
            .map_or_default(|rx| rx.try_iter().collect::<Vec<_>>());
        let changed = !events.is_empty();
        for event in events {
            match event {
                Event::Ready {
                    thread: _,
                    messages,
                } => {
                    // A lost acknowledgement may have cleared the saved draft before
                    // its UI event arrived. Reconnect restores the durable composer.
                    self.clear_draft = true;
                    self.scroll.reset(messages.len());
                    self.messages = messages.into_iter().map(Arc::new).collect();
                    self.ready = true;
                    self.status = tr!("Agent connected", "Agente conectado").into();
                    self.error = None;
                    self.login = None;
                    if let Some(text) = self.queued.take() {
                        self.busy = true;
                        self.command(Command::Send {
                            text,
                            model: self.model.clone(),
                        });
                    }
                }
                Event::Models(models) => self.models = models,
                Event::Account(account) => self.account = Some(account),
                Event::Error(error) => {
                    self.error = Some(error);
                    if !self.ready {
                        self.busy = false;
                        self.activity.finish(activity::Phase::Failed);
                    }
                }
                Event::SendFailed(error) => {
                    self.error = Some(error);
                    self.busy = false;
                    self.activity.finish(activity::Phase::Failed);
                }
                Event::Sent => {
                    self.clear_draft = true;
                }
                Event::Login { url, code } => {
                    self.login = Some((url, code));
                    self.status = tr!(
                        "Finish signing in in your browser",
                        "Conclua a entrada no navegador"
                    )
                    .into();
                }
                Event::Protocol(event) => self.protocol_event(&event),
            }
        }
        changed
    }

    fn show_history(&mut self, cx: &mut Context<Self>) {
        let Some(work) = &self.work else {
            return;
        };
        match self.store.history(&work.id) {
            Ok(mut history) => {
                history.push(work.clone());
                let content = history
                    .iter()
                    .map(|w| {
                        tf!(
                            "## Revision {}\n\n{}\n\n{}\n\n{}",
                            "## Revisão {}\n\n{}\n\n{}\n\n{}",
                            w.revision,
                            w.objective,
                            w.done_when
                                .iter()
                                .map(|c| format!("- {c}"))
                                .collect::<Vec<_>>()
                                .join("\n"),
                            w.delivery
                                .as_ref()
                                .map(|d| d.summary.as_str())
                                .unwrap_or(tr!(
                                    "No delivery in this revision.",
                                    "Sem entrega nesta revisão."
                                ))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n---\n\n");
                self.result().update(cx, |view, cx| {
                    view.preview = preview::Preview::text(
                        tr!("Agreement history", "Histórico do combinado").into(),
                        content,
                    );
                    cx.notify();
                });
                self.show_pane(1, cx);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        cx.notify();
    }
}

fn local_artifact_path(root: &Path, target: &str) -> PathBuf {
    // Markdown links commonly spell Windows drives as /C:/folder/file.txt.
    forge_desktop::artifacts::local_path(root, target)
}

fn open_artifact(root: &Path, target: &str) -> Result<()> {
    if target.starts_with("https://") || target.starts_with("http://") {
        open::that_detached(target)?;
        return Ok(());
    }
    let path = local_artifact_path(root, target).canonicalize()?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    anyhow::ensure!(
        path.is_dir()
            || [
                "html", "htm", "pdf", "txt", "md", "png", "jpg", "jpeg", "webp", "svg", "csv",
                "xlsx", "docx", "pptx", "mp3", "wav", "mp4"
            ]
            .contains(&ext.as_str()),
        tr!(
            "Use the project folder to inspect this file",
            "Use a pasta do projeto para inspecionar este arquivo"
        )
    );
    open::that_detached(dunce::simplified(&path))?;
    Ok(())
}

fn main() {
    let arguments = std::env::args().collect::<Vec<_>>();
    if arguments.get(1).is_some_and(|s| s == "--work-server") {
        if arguments.len() != 4
            || forge_desktop::work_server::run(Path::new(&arguments[2]), &arguments[3]).is_err()
        {
            std::process::exit(1);
        }
        return;
    }
    configure_native_renderer();
    if let Err(error) = run() {
        startup_error(&error);
    }
}

fn configure_native_renderer() {
    // GPUI's DirectComposition target sits above child HWNDs and hides WebView2.
    // Its HWND swap-chain renderer keeps the native artifact preview visible.
    #[cfg(windows)]
    // SAFETY: called first in `main`, before any thread exists that could read the environment.
    unsafe {
        std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1");
    }
}

fn startup_error(error: &anyhow::Error) {
    let message = tf!(
        "Forge couldn't open.\n\nIf it is already open, close the other window and try again. Check that there is free disk space and that the data folder is accessible. Don't delete your projects to fix this error.\n\nDetails: {error:#}",
        "Não foi possível abrir o Forge.\n\nSe ele já estiver aberto, feche a outra janela e tente novamente. Confira se há espaço em disco e acesso à pasta de dados. Não apague seus projetos para resolver este erro.\n\nDetalhes: {error:#}"
    );
    #[cfg(windows)]
    {
        use windows::{
            Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
            core::{HSTRING, w},
        };
        // SAFETY: both strings are NUL-terminated and live for the duration of the call.
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(message),
                w!("Forge"),
                MB_OK | MB_ICONERROR,
            )
        };
    }
    #[cfg(not(windows))]
    eprintln!("{message}");
}

fn run() -> Result<()> {
    let data = std::env::var_os("FORGE_DATA_DIR").map_or_else(
        || PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("ForgeNative"),
        PathBuf::from,
    );
    let store = Arc::new(Store::open(&data.join("forge.sqlite3"))?);
    if store.list()?.is_empty() {
        let root = data.join("Projects").join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&root)?;
        store.create(&root, "")?;
    }
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let opened = gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("Forge".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1280.), px(850.)),
                        cx,
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Forge::new(data, store, runtime, window, cx)),
            );
            if let Err(error) = opened {
                startup_error(&error);
                cx.quit();
                return;
            }
            cx.activate(true);
        });
    Ok(())
}
