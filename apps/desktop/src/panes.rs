use super::*;
use std::ops::Deref;

#[derive(Clone)]
pub(super) struct Owner(pub WeakEntity<Forge>);

impl Owner {
    pub fn listener<E: 'static>(
        &self,
        f: impl Fn(&mut Forge, &E, &mut Window, &mut Context<Forge>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let owner = self.0.clone();
        move |event, window, cx| {
            let _ = owner.update(cx, |this, cx| {
                f(this, event, window, cx);
                this.publish(cx);
            });
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct ConversationWork {
    pub id: String,
    pub attachments: Vec<String>,
}
#[derive(Clone, PartialEq)]
pub(super) struct CreationEntry {
    pub id: String,
    pub objective: String,
}

#[derive(Clone, PartialEq)]
pub(super) struct ConversationModel {
    pub work: Option<ConversationWork>,
    pub messages: Vec<Arc<Message>>,
    pub ready: bool,
    pub busy: bool,
    pub connected: bool,
    pub has_session: bool,
    pub connection_editor: Option<connections::Editor>,
    pub connection: forge_desktop::connection::Connection,
    pub reply_requested: bool,
    pub importing: Option<String>,
    pub close_after_import: bool,
    pub status: String,
    pub error: Option<String>,
    pub models: Vec<String>,
    pub account: Option<String>,
    pub model: Option<String>,
    pub question: VecDeque<(String, questions::Questions)>,
    pub permission: VecDeque<(String, String)>,
    pub login: Option<(String, String)>,
    pub pending: Option<String>,
    pub attachments: Vec<String>,
    pub appearance: serde_json::Value,
}

pub(super) struct Conversation {
    pub owner: Owner,
    pub state: ConversationModel,
    pub input: Entity<TextareaState>,
    pub scroll: ListState,
    pub answers: Vec<Entity<TextareaState>>,
    pub question_id: Option<String>,
    /// List rows: a message and the part of its text shown.
    pub rows: Vec<(Arc<Message>, forge_desktop::history::Row)>,
    pub thumbnails: Entity<media::Thumbnails>,
    #[cfg(test)]
    pub renders: usize,
    /// When the last frame rendered and the length of the last message it showed.
    #[cfg(test)]
    pub rendered: Option<(std::time::Instant, usize)>,
    /// The first main-thread turn after that frame finished drawing and presenting.
    #[cfg(test)]
    pub drawn: Option<std::time::Instant>,
}
impl Deref for Conversation {
    type Target = ConversationModel;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct CreationsModel {
    pub works: Vec<CreationEntry>,
    pub selected: Option<String>,
    pub busy: bool,
    pub appearance: serde_json::Value,
}
pub(super) struct Creations {
    pub owner: Owner,
    pub state: CreationsModel,
    #[cfg(test)]
    pub renders: usize,
}
impl Deref for Creations {
    type Target = CreationsModel;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct AgreementModel {
    pub work: Option<Work>,
    pub appearance: serde_json::Value,
}
pub(super) struct Agreement {
    pub owner: Owner,
    pub state: AgreementModel,
    #[cfg(test)]
    pub renders: usize,
}
impl Deref for Agreement {
    type Target = AgreementModel;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

pub(super) struct ResultPane {
    pub owner: Owner,
    pub work: Option<Work>,
    pub data: PathBuf,
    pub runtime: Arc<tokio::runtime::Runtime>,
    pub preview: preview::Preview,
    pub preview_delivery: Option<(String, u64)>,
    pub warmup: preview::Warmup,
    pub appearance: serde_json::Value,
    pub activity: activity::Activity,
    pub activity_waiting: bool,
    pub activity_expanded: bool,
    /// The previewed image last drawn, released from the GPU atlas once replaced.
    pub shown_image: Option<Arc<RenderImage>>,
    #[cfg(test)]
    pub renders: usize,
}

impl ResultPane {
    fn new(app: &Forge, owner: Owner, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                if view.update(cx, ResultPane::follow_preview).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            owner,
            work: app.work.clone(),
            data: app.data.clone(),
            runtime: app.runtime.clone(),
            preview: preview::Preview::default(),
            preview_delivery: None,
            warmup: preview::Warmup::default(),
            appearance: app.appearance.clone(),
            activity: app.activity.clone(),
            activity_waiting: false,
            activity_expanded: false,
            shown_image: None,
            #[cfg(test)]
            renders: 0,
        }
    }

    pub fn request_show(&self, cx: &mut Context<Self>) {
        // File watchers and browser tasks never borrow the workspace during its render.
        let owner = self.owner.0.clone();
        cx.defer(move |cx| {
            let _ = owner.update(cx, |app, cx| app.show_pane(1, cx));
        });
    }
}

pub(super) struct Panes {
    pub conversation: Entity<Conversation>,
    pub result: Entity<ResultPane>,
    pub creations: Entity<Creations>,
    pub agreement: Entity<Agreement>,
}

impl Panes {
    pub fn new(app: &Forge, cx: &mut Context<Forge>) -> Self {
        let owner = Owner(cx.entity().downgrade());
        Self {
            conversation: cx.new(|cx| Conversation {
                owner: owner.clone(),
                state: app.conversation_model(),
                input: app.input.clone(),
                scroll: app.scroll.clone(),
                answers: vec![],
                question_id: None,
                rows: vec![],
                thumbnails: cx.new(media::Thumbnails::new),
                #[cfg(test)]
                renders: 0,
                #[cfg(test)]
                rendered: None,
                #[cfg(test)]
                drawn: None,
            }),
            result: cx.new(|cx| ResultPane::new(app, owner.clone(), cx)),
            creations: cx.new(|_| Creations {
                owner: owner.clone(),
                state: app.creations_model(),
                #[cfg(test)]
                renders: 0,
            }),
            agreement: cx.new(|_| Agreement {
                owner,
                state: app.agreement_model(),
                #[cfg(test)]
                renders: 0,
            }),
        }
    }

    pub fn elements(&self) -> [AnyElement; 4] {
        let style = || StyleRefinement {
            flex_grow: Some(1.),
            flex_shrink: Some(1.),
            flex_basis: Some(px(0.).into()),
            min_size: SizeRefinement {
                width: Some(px(0.).into()),
                height: Some(px(0.).into()),
            },
            ..Default::default()
        };
        [
            AnyView::from(self.conversation.clone())
                .cached(style())
                .into_any_element(),
            AnyView::from(self.result.clone())
                .cached(style())
                .into_any_element(),
            AnyView::from(self.creations.clone())
                .cached(style())
                .into_any_element(),
            AnyView::from(self.agreement.clone())
                .cached(style())
                .into_any_element(),
        ]
    }
}

impl Forge {
    fn conversation_model(&self) -> ConversationModel {
        let session = self
            .work
            .as_ref()
            .and_then(|w| self.store.session(&w.id).ok())
            .unwrap_or_default();
        ConversationModel {
            work: self.work.as_ref().map(|w| ConversationWork {
                id: w.id.clone(),
                attachments: w.attachments.clone(),
            }),
            messages: self.messages.clone(),
            ready: self.ready,
            busy: self.busy,
            connected: self.task.is_some(),
            has_session: session.thread.is_some(),
            connection_editor: self.connection_editor.clone(),
            connection: forge_desktop::connection::Connection::read(&self.appearance),
            reply_requested: self.reply_requested,
            importing: self.importing.clone(),
            close_after_import: self.close_after_import,
            status: self.status.clone(),
            error: self.error.clone(),
            models: self.models.clone(),
            account: self.account.clone(),
            model: self.model.clone(),
            question: self.question.clone(),
            permission: self.permission.clone(),
            login: self.login.clone(),
            pending: session.pending,
            attachments: session.attachments,
            appearance: self.appearance.clone(),
        }
    }
    fn creations_model(&self) -> CreationsModel {
        CreationsModel {
            works: self
                .works
                .iter()
                .map(|w| CreationEntry {
                    id: w.id.clone(),
                    objective: w.objective.clone(),
                })
                .collect(),
            selected: self.work.as_ref().map(|w| w.id.clone()),
            busy: self.busy,
            appearance: self.appearance.clone(),
        }
    }
    fn agreement_model(&self) -> AgreementModel {
        AgreementModel {
            work: self.work.clone(),
            appearance: self.appearance.clone(),
        }
    }
    pub fn result(&self) -> Entity<ResultPane> {
        self.panes.as_ref().expect("built in new").result.clone()
    }

    pub(super) fn publish(&mut self, cx: &mut Context<Self>) {
        let Some(panes) = &self.panes else {
            return;
        };
        let conversation = self.conversation_model();
        panes.conversation.update(cx, |view, cx| {
            if view.state != conversation {
                view.state = conversation;
                cx.notify();
            }
        });
        let creations = self.creations_model();
        panes.creations.update(cx, |view, cx| {
            if view.state != creations {
                view.state = creations;
                cx.notify();
            }
        });
        let agreement = self.agreement_model();
        panes.agreement.update(cx, |view, cx| {
            if view.state != agreement {
                view.state = agreement;
                cx.notify();
            }
        });
        panes.result.update(cx, |view, cx| {
            fn selection(w: Option<&Work>) -> Option<(&str, &str, Option<&Vec<String>>)> {
                w.map(|w| (&*w.id, &*w.root, w.delivery.as_ref().map(|d| &d.artifacts)))
            }
            let changed = selection(view.work.as_ref()) != selection(self.work.as_ref())
                || view.appearance != self.appearance
                || view.activity != self.activity
                || view.activity_waiting
                    != (!self.permission.is_empty()
                        || !self.question.is_empty()
                        || self.reply_requested);
            if view.work.as_ref().map(|w| &w.id) != self.work.as_ref().map(|w| &w.id) {
                view.preview = preview::Preview::default();
                view.preview_delivery = None;
                view.activity_expanded = false;
            }
            view.work.clone_from(&self.work);
            view.appearance = self.appearance.clone();
            view.activity = self.activity.clone();
            view.activity_waiting =
                !self.permission.is_empty() || !self.question.is_empty() || self.reply_requested;
            if changed {
                view.follow_preview(cx);
                cx.notify();
            }
        });
        let chrome = (
            self.work.as_ref().map(|w| w.objective.clone()),
            !self.permission.is_empty()
                || !self.question.is_empty()
                || self.login.is_some()
                || self.error.is_some(),
            self.appearance.clone(),
        );
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
    }

    pub fn open_reference(&mut self, reference: &str, cx: &mut Context<Self>) {
        self.result()
            .update(cx, |view, cx| view.open_reference(reference, cx));
        self.show_pane(1, cx);
    }
    pub fn reload_preview(&mut self, cx: &mut Context<Self>) {
        self.result().update(cx, ResultPane::reload_preview);
    }

    #[cfg(test)]
    pub fn preview<'a>(&'a self, cx: &'a App) -> &'a preview::Preview {
        &self
            .panes
            .as_ref()
            .expect("set in Forge::new")
            .result
            .read(cx)
            .preview
    }
    #[cfg(test)]
    pub fn follow_preview(&mut self, cx: &mut Context<Self>) {
        self.publish(cx);
        self.result().update(cx, ResultPane::follow_preview);
    }
}

impl Render for Forge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = (f32::from(window.viewport_size().width) / 1700.).clamp(1., 1.35);
        window.set_rem_size(px(18. * scale));
        if self.clear_draft {
            self.clear_draft = false;
            if let Some(work) = &self.work
                && let Ok(session) = self.store.session(&work.id)
            {
                self.input
                    .update(cx, |s, cx| s.set_value(session.draft, window, cx));
            }
        }
        self.render_workspace(
            self.panes.as_ref().expect("built in new").elements(),
            window,
            cx,
        )
    }
}
