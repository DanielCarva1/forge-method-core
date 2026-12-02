use super::panes::*;
use super::*;
use forge_desktop::attachments::is_image;
use gpui_kit::component::{
    Icon, IconName, Sizable,
    menu::{PopupMenu, PopupMenuItem},
    popover::Popover,
};
use gpui_kit::prelude::FluentBuilder;
use workspace::icon;
impl Render for Conversation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
            let shown = self.messages.last().map_or(0, |m| m.text.len());
            self.rendered = Some((std::time::Instant::now(), shown));
            cx.spawn(async |this, cx| {
                let at = std::time::Instant::now();
                let _ = this.update(cx, |this, _| this.drawn = Some(at));
            })
            .detach();
        }
        let scale = (f32::from(window.viewport_size().width) / 1700.).clamp(1., 1.35);
        let style = appearance::Style::read(&self.appearance);
        let muted = cx.theme().muted_foreground;
        let show_setup = !self.ready
            && !self.busy
            && !self.has_session
            && self.login.is_none()
            && (!self.connected || self.error.is_some());
        let has_notices = self.error.is_some()
            || self.connection_editor.is_some()
            || show_setup
            || !self.permission.is_empty()
            || self.login.is_some()
            || (self.pending.is_some() && !self.busy)
            || !self.question.is_empty()
            || !self.attachments.is_empty();
        let top = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .flex_shrink_0()
            .text_sm()
            .text_color(muted)
            .child(div().flex_1().child(self.status.clone()))
            .child(
                icon(
                    "connect",
                    IconName::RefreshCw,
                    if self.has_session || self.connected {
                        tr!("Reconnect", "Reconectar")
                    } else {
                        tr!("Connect agent", "Conectar agente")
                    },
                )
                .disabled(self.busy)
                .on_click(self.owner.listener(|this, _, window, cx| {
                    if this.work.is_none() {
                        this.create(None, window, cx);
                    }
                    this.disconnect();
                    this.connect(cx);
                })),
            )
            .child(
                icon(
                    "login",
                    IconName::CircleUser,
                    self.account.clone().unwrap_or_else(|| {
                        if self.connection.agent == forge_desktop::connection::Agent::Codex {
                            tr!("Sign in", "Entrar").into()
                        } else {
                            self.connection.label().into()
                        }
                    }),
                )
                .disabled(self.ready || self.busy)
                .on_click(self.owner.listener(|this, _, window, cx| {
                    if forge_desktop::connection::Connection::read(&this.appearance).agent
                        != forge_desktop::connection::Agent::Codex
                    {
                        this.open_connection(window, cx);
                        return;
                    }
                    if this.work.is_none() {
                        this.create(None, window, cx);
                    }
                    if this.task.is_none() {
                        this.connect(cx);
                    }
                    this.command(Command::Login);
                })),
            )
            .child(
                icon(
                    "connection-settings",
                    IconName::Settings,
                    tr!("Connection settings", "Configurar conexão"),
                )
                .disabled(self.busy)
                .on_click(
                    self.owner
                        .listener(|this, _, window, cx| this.open_connection(window, cx)),
                ),
            );
        let mut conversation = div()
            .id("conversation")
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap_5()
            .px_2()
            .py_2()
            .when(has_notices, gpui_kit::Styled::py_0);
        if self.messages.is_empty() {
            conversation = conversation.justify_center().child(
                div()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .pb_8()
                    .child(
                        div()
                            .font_family(style.title_font())
                            .text_size(px(38. * scale))
                            .line_height(rems(2.6))
                            .child(tr!("What do you want to create?", "O que você quer criar?")),
                    )
                    .child(
                        div()
                            .max_w(px(360. * scale))
                            .text_color(muted)
                            .child(tr!("Describe your idea in the conversation. The agent helps you shape the result and the next step.", "Descreva sua ideia na conversa. O agente ajuda a definir o resultado e o próximo passo.")),
                    ),
            );
        }
        // Long replies become several rows, so a stream lays out only the rows in view.
        // A message still held by the last render keeps its rows: splitting every text
        // again was most of this render (~0.4 ms for 2,000 messages, every frame).
        let held = |at: usize, m: &Arc<Message>| {
            let rows = self.rows.get(at..).unwrap_or_default();
            rows.iter().take_while(|(o, _)| Arc::ptr_eq(o, m)).count()
        };
        let (mut rows, mut old) = (Vec::with_capacity(self.rows.len() + 1), 0);
        for m in self.messages.iter() {
            let same = held(old, m);
            if same > 0 {
                rows.extend_from_slice(&self.rows[old..old + same]);
            } else {
                // Skip the rows of the message this one replaced (a streamed reply).
                old += self
                    .rows
                    .get(old)
                    .map_or(0, |(replaced, _)| held(old, replaced));
                let split = forge_desktop::history::rows(&m.text).into_iter();
                rows.extend(split.map(|r| (m.clone(), r)));
            }
            old += same;
        }
        let count = self.scroll.item_count();
        for (ix, ((a, ra), (b, rb))) in self.rows.iter().zip(&rows).enumerate().take(count) {
            let same = Arc::ptr_eq(a, b)
                || (a.text[ra.range.clone()] == b.text[rb.range.clone()]
                    && a.images == b.images
                    && a.role == b.role);
            if ra != rb || !same {
                self.scroll.remeasure_items(ix..ix + 1);
            }
        }
        self.rows = rows;
        if !self.messages.is_empty() {
            if count < self.rows.len() {
                self.scroll.splice(count..count, self.rows.len() - count);
            } else if count > self.rows.len() {
                self.scroll.splice(self.rows.len()..count, 0);
            }
            let owner = cx.entity().downgrade();
            conversation = conversation.child(
                list(self.scroll.clone(), move |index, window, cx| {
                    owner
                        .update(cx, |this, cx| this.render_message(index, window, cx))
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .size_full(),
            );
        }
        let mut body = div()
            .id("chat-body")
            .on_drop(
                self.owner
                    .listener(|this, paths: &ExternalPaths, window, cx| {
                        if !this.busy
                            && let Some(id) = this.work.as_ref().map(|w| w.id.clone())
                        {
                            this.attach_paths(&id, &paths.0, window, cx);
                        }
                    }),
            )
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p_3()
            .gap_2()
            .child(top)
            .child(conversation);
        let mut notices = div().flex().flex_col().gap_2().flex_shrink_0();
        if let Some(editor) = &self.connection_editor {
            notices = notices.child(self.connection_panel(editor));
        }
        if let Some(error) = &self.error {
            notices = notices.child(
                div()
                    .debug_selector(|| "connection-error".into())
                    .p_3()
                    .bg(rgb(0x4a2c2f))
                    .text_color(rgb(0xffffff))
                    .rounded_md()
                    .child(error.clone()),
            );
        }
        if show_setup
            && self.connection_editor.is_none()
            && self.connection.agent != forge_desktop::connection::Agent::Codex
        {
            notices =
                notices.child(
                    div()
                        .debug_selector(|| "connection-setup".into())
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(tf!(
                            "Connect {} to get started. Your draft is saved.",
                            "Conecte {} para começar. Seu rascunho fica salvo.",
                            self.connection.label()
                        ))
                        .child(
                            Button::new("setup-connection")
                                .label(tr!("Connection settings", "Configurar conexão"))
                                .on_click(self.owner.listener(|this, _, window, cx| {
                                    this.open_connection(window, cx)
                                })),
                        ),
                );
        }
        if show_setup
            && self.connection_editor.is_none()
            && self.connection.agent == forge_desktop::connection::Agent::Codex
        {
            notices = notices.child(div().debug_selector(|| "connection-setup".into()).flex().flex_col().gap_2().p_3()
                .child(tr!("Connect your account to get started", "Conecte sua conta para começar"))
                .child(div().text_sm().child(tr!("Forge works with the agent you already use. Codex is set up here; to use Claude or an API key instead, open Connection settings (the gear above). Your draft is saved.", "O Forge funciona com o agente que você já usa. Aqui está configurado o Codex; para usar Claude ou uma chave de API, abra Configurar conexão (a engrenagem acima). Seu rascunho fica salvo.")))
                .child(div().flex().flex_wrap().gap_2()
                    .child(Button::new("setup-login").primary().label(tr!("Connect account", "Conectar conta"))
                        .on_click(self.owner.listener(|this, _, window, cx| {
                            if this.work.is_none() { this.create(None, window, cx); }
                            if this.task.as_ref().is_none_or(tokio::task::JoinHandle::is_finished) {
                                this.disconnect(); this.connect(cx);
                            }
                            this.command(Command::Login);
                        })))
                    .child(Button::new("setup-install").ghost().label(tr!("Install Codex", "Instalar Codex"))
                        .on_click(self.owner.listener(|this, _, _, cx| {
                            if let Err(e) = open::that_detached("https://learn.chatgpt.com/docs/windows/windows-app") {
                                this.error = Some(e.to_string()); cx.notify();
                            }
                        })))
                    ));
        }
        if let Some((id, detail)) = self.permission.front() {
            let yes = id.clone();
            let no = id.clone();
            notices = notices.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0()
                    .gap_2()
                    .p_3()
                    .child(tr!(
                        "The agent needs your permission for this action:",
                        "O agente precisa da sua autorização para esta ação:"
                    ))
                    .child(
                        div()
                            .id("permission-detail-scroll")
                            .debug_selector(|| "permission-detail-scroll".into())
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .child(TextView::markdown("permission-detail", detail.clone())),
                    )
                    .child(
                        div().debug_selector(|| "permission-allow".into()).child(
                            Button::new("allow-once")
                                .label(tr!("Allow this action", "Permitir esta ação"))
                                .on_click(self.owner.listener(move |this, _, _, _| {
                                    this.command(Command::Permission {
                                        id: yes.clone(),
                                        allow: true,
                                    });
                                })),
                        ),
                    )
                    .child(
                        div().debug_selector(|| "permission-deny".into()).child(
                            Button::new("deny")
                                .label(tr!("Don't allow", "Não permitir"))
                                .on_click(self.owner.listener(move |this, _, _, _| {
                                    this.command(Command::Permission {
                                        id: no.clone(),
                                        allow: false,
                                    });
                                })),
                        ),
                    ),
            );
        }
        if let Some((url, code)) = &self.login {
            let url = url.clone();
            notices = notices.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(tf!("Code: {code}", "Código: {code}"))
                    .child(
                        Button::new("login-browser")
                            .label(tr!("Open sign-in", "Abrir entrada"))
                            .on_click(move |_, _, _| {
                                let _ = open::that_detached(&url);
                            }),
                    )
                    .child(
                        div().debug_selector(|| "login-cancel".into()).child(
                            Button::new("cancel-login")
                                .label(tr!("Cancel", "Cancelar"))
                                .on_click(self.owner.listener(|this, _, _, _| {
                                    this.command(Command::CancelLogin);
                                    this.login = None;
                                    this.queued = None;
                                    this.busy = false;
                                })),
                        ),
                    ),
            );
        }
        if self.pending.is_some() && !self.busy {
            notices=notices.child(div().debug_selector(|| "pending-send".into()).p_3().bg(rgb(0x493c23)).text_color(rgb(0xffffff)).child(tr!("A message may not have arrived. Reconnect to check the history. Nothing will be resent automatically.", "Há uma mensagem sem confirmação de recebimento. Reconecte para conferir o histórico. Nada será reenviado automaticamente."))
                .child(div().flex().flex_wrap().gap_2()
                    .child(Button::new("reconcile-received").label(tr!("It shows in the history", "Já aparece no histórico")).disabled(!self.ready).on_click(self.owner.listener(|this,_,_,cx|this.resolve_pending(true,cx))))
                    .child(Button::new("reconcile-unsent").label(tr!("It doesn't show; keep the draft", "Não aparece; manter rascunho")).disabled(!self.ready).on_click(self.owner.listener(|this,_,_,cx|this.resolve_pending(false,cx))))));
        }
        let question_id = self.question.front().map(|(id, _)| id.clone());
        if self.question_id != question_id {
            self.answers.clear();
            self.question_id = question_id;
        }
        if let Some((id, request)) = self.state.question.front() {
            if self.answers.len() != request.questions.len() {
                self.answers = request
                    .questions
                    .iter()
                    .map(|_| cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 3)))
                    .collect();
            }
            let mut panel = div()
                .p_3()
                .rounded_md()
                .bg(rgb(0x293347))
                .text_color(rgb(0xffffff))
                .flex()
                .flex_col()
                .gap_2();
            for (index, q) in request.questions.iter().enumerate() {
                panel = panel.child(q.question.clone());
                if let Some(options) = &q.options {
                    let mut row = div().flex().flex_wrap().gap_2();
                    for (n, option) in options.iter().enumerate() {
                        let answer = self.answers[index].clone();
                        let label = option.label.clone();
                        row = row.child(
                            Button::new(("option", index * 20 + n))
                                .label(label.clone())
                                .on_click(move |_, window, cx| {
                                    answer
                                        .update(cx, |s, cx| s.set_value(label.clone(), window, cx));
                                }),
                        );
                    }
                    panel = panel.child(row);
                }
                panel =
                    panel.child(Textarea::new(&self.answers[index]).aria_label(q.question.clone()));
            }
            let id = id.clone();
            let ids = request
                .questions
                .iter()
                .map(|q| q.id.clone())
                .collect::<Vec<_>>();
            let answer_inputs = self.answers.clone();
            panel = panel.child(
                Button::new("answer")
                    .primary()
                    .label(tr!("Answer", "Responder"))
                    .on_click(self.owner.listener(move |this, _, _, cx| {
                        let answers = ids
                            .iter()
                            .zip(&answer_inputs)
                            .map(|(id, input)| (id.clone(), input.read(cx).value().to_string()))
                            .collect();
                        this.command(Command::Answer {
                            id: id.clone(),
                            answers,
                        });
                    })),
            );
            notices = notices.child(panel);
        }
        let mut footer = div().flex().items_center().gap_2().child(
            icon(
                "attach",
                IconName::Plus,
                tr!("Add a reference", "Adicionar referência"),
            )
            .disabled(self.busy || self.importing.is_some())
            .on_click(self.owner.listener(|this, _, window, cx| {
                let Some(id) = this.work.as_ref().map(|w| w.id.clone()) else {
                    return;
                };
                let picker = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: Some(
                        tr!(
                            "References for this creation",
                            "Referências para esta criação"
                        )
                        .into(),
                    ),
                });
                cx.spawn_in(window, async move |view, cx| {
                    if let Ok(Ok(Some(paths))) = picker.await {
                        let _ = view.update_in(cx, |this, window, cx| {
                            this.attach_paths(&id, &paths, window, cx);
                        });
                    }
                })
                .detach();
            })),
        );
        if self.importing.is_some() {
            footer = footer.child(div().text_sm().child(if self.close_after_import {
                tr!(
                    "Finishing references before closing…",
                    "Concluindo referências para fechar…"
                )
            } else {
                tr!("Preparing references…", "Preparando referências…")
            }));
        }
        if let Some(work) = &self.work
            && !work.attachments.is_empty()
        {
            footer = footer.child(tf!(
                "{} reference(s)",
                "{} referência(s)",
                work.attachments.len()
            ));
        }
        if !self.models.is_empty() {
            footer = footer.child(self.model_picker(window, cx));
        }
        footer = footer
            .child(div().flex_1())
            .child(
                icon(
                    "send",
                    IconName::ArrowUp,
                    tr!(
                        "Send (Enter); Shift+Enter for a new line",
                        "Enviar (Enter); Shift+Enter para nova linha"
                    ),
                )
                .debug_selector(|| "composer-send".into())
                .primary()
                .with_size(px(44. * scale))
                .rounded(px(24. * scale))
                .disabled(
                    (self.busy && !self.reply_requested)
                        || self.importing.is_some()
                        || !self.question.is_empty(),
                )
                .on_click(
                    self.owner
                        .listener(|this, _, window, cx| this.send(window, cx)),
                ),
            )
            .when(self.busy, |footer| {
                footer.child(
                    icon("interrupt", IconName::Square, tr!("Stop", "Interromper"))
                        .on_click(self.owner.listener(|this, _, _, _| this.interrupt())),
                )
            });
        let paste_owner = self.owner.0.clone();
        if has_notices {
            body = body.child(
                div()
                    .id("conversation-notices")
                    .debug_selector(|| "conversation-notices".into())
                    .min_h(px(24.))
                    .max_h(relative(0.6))
                    .overflow_y_scroll()
                    .child(notices.child(self.attachment_strip(cx))),
            );
        }
        body = body.child(
            div()
                .debug_selector(|| "composer".into())
                .flex_shrink_0()
                .rounded(px(22.))
                .p_3()
                .bg(cx.theme().background.opacity(0.28))
                .border_1()
                .border_color(cx.theme().border.opacity(0.65))
                .child(
                    Textarea::new(&self.input)
                        .aria_label(tr!("Message to the agent. Enter sends; Shift+Enter adds a new line.", "Mensagem para o agente. Enter envia; Shift+Enter insere uma nova linha."))
                        .appearance(false)
                        .bordered(false)
                        .on_paste(move |clipboard, window, cx| {
                            paste_owner
                                .update(cx, |this, cx| {
                                    this.paste_attachments(clipboard, window, cx)
                                })
                                .unwrap_or(false)
                        }),
                )
                .child(footer),
        );

        body.size_full()
    }
}
impl Render for Creations {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let muted = cx.theme().muted_foreground;
        let mut side = div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h_0()
            .flex_shrink_0()
            .p_4()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .child(tr!("Your creations", "Suas criações")),
            )
            .child(div().text_sm().text_color(muted).child(tr!(
                "Pick up a conversation or start a new one.",
                "Retome uma conversa ou comece outra."
            )))
            .child(
                div().debug_selector(|| "create-work".into()).child(
                    Button::new("new")
                        .primary()
                        .label(tr!("Create something new", "Criar algo novo"))
                        .disabled(self.busy)
                        .on_click(
                            self.owner
                                .listener(|this, _, window, cx| this.create(None, window, cx)),
                        ),
                ),
            )
            .child(
                Button::new("folder")
                    .accessibility_label(tr!("Open folder", "Abrir pasta"))
                    .child(
                        div()
                            .debug_selector(|| "open-folder-label".into())
                            .flex_shrink_0()
                            .child(tr!("Open folder", "Abrir pasta")),
                    )
                    .disabled(self.busy)
                    .on_click(self.owner.listener(|this, _, window, cx| {
                        let picker = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some(tr!("Project folder", "Pasta do projeto").into()),
                        });
                        cx.spawn_in(window, async move |view, cx| {
                            if let Ok(Ok(Some(paths))) = picker.await
                                && let Some(path) = paths.first()
                            {
                                let path = path.clone();
                                let _ = view.update_in(cx, |this, window, cx| {
                                    if this.busy {
                                        return;
                                    }
                                    match this.store.open_project(&path) {
                                        Ok(work) => {
                                            this.select(work, window, cx);
                                            this.refresh();
                                        }
                                        Err(e) => this.error = Some(e.to_string()),
                                    }
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                        this.error = None;
                    })),
            );
        let mut recent = div()
            .id("recent")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        for work in &self.works {
            let selected = self.selected.as_ref() == Some(&work.id);
            let work = work.clone();
            let title = if work.objective.is_empty() {
                tr!("New creation", "Nova criação").to_string()
            } else {
                work.objective.chars().take(55).collect()
            };
            recent = recent.child(
                Button::new(SharedString::from(work.id.clone()))
                    .ghost()
                    .label(title)
                    .selected(selected)
                    .disabled(self.busy)
                    .on_click(self.owner.listener(move |this, _, window, cx| {
                        match this.store.read(&work.id) {
                            Ok(work) => this.select(work, window, cx),
                            Err(e) => this.error = Some(e.to_string()),
                        }
                    })),
            );
        }
        side = side.child(recent);

        side
    }
}
impl Render for Agreement {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let mut record_content = div().into_any_element();
        if let Some(work) = &self.work {
            let mut record = div()
                .id("record")
                .size_full()
                .flex_1()
                .min_h_0()
                .flex_shrink_0()
                .p_5()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_lg().child(tr!("The agreement", "O combinado")))
                .child(if work.objective.is_empty() {
                    tr!(
                        "The goal will be recorded as you talk.",
                        "O objetivo será registrado conforme vocês conversam."
                    )
                    .into()
                } else {
                    work.objective.clone()
                });
            for criterion in &work.done_when {
                record = record.child(format!("• {criterion}"));
            }
            record = record.child(match work.status {
                forge_core::Status::Active => tr!("In progress", "Em andamento"),
                forge_core::Status::Paused => tr!("Paused", "Pausado"),
                forge_core::Status::Waiting => tr!("Waiting for a reply", "Aguardando resposta"),
                forge_core::Status::Completed => tr!("Delivery recorded", "Entrega registrada"),
                forge_core::Status::Cancelled => tr!("Cancelled", "Cancelado"),
            });
            let path = work.root.clone();
            record = record.child(
                Button::new("project-files")
                    .label(tr!("Project files", "Arquivos do projeto"))
                    .on_click(move |_, _, _| {
                        let _ = open::that_detached(dunce::simplified(Path::new(&path)));
                    }),
            );
            record = record.child(
                Button::new("work-history")
                    .label(tr!("Agreement history", "Histórico do combinado"))
                    .on_click(self.owner.listener(|this, _, _, cx| this.show_history(cx))),
            );
            for (i, attachment) in work.attachments.iter().enumerate() {
                let path = attachment.clone();
                record = record.child(
                    Button::new(("attachment", i))
                        .label(
                            Path::new(attachment)
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                        )
                        .on_click(
                            self.owner
                                .listener(move |this, _, _, cx| this.open_reference(&path, cx)),
                        ),
                );
            }
            if let Some(delivery) = &work.delivery {
                record = record
                    .child(div().text_lg().child(tr!("Delivery", "Entrega")))
                    .child(delivery.summary.clone());
                for observation in &delivery.observations {
                    record = record.child(observation.clone());
                }
                for limitation in &delivery.limitations {
                    record =
                        record.child(tf!("Limitation: {limitation}", "Limitação: {limitation}"));
                }
                for (i, artifact) in delivery.artifacts.iter().enumerate() {
                    let target = artifact.clone();
                    record =
                        record.child(
                            Button::new(("artifact", i))
                                .label(
                                    Path::new(artifact)
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .to_string(),
                                )
                                .on_click(self.owner.listener(move |this, _, _, cx| {
                                    this.open_reference(&target, cx)
                                })),
                        );
                }
            }
            record_content = record.into_any_element();
        }

        record_content
    }
}
impl Render for ResultPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let scale = (f32::from(window.viewport_size().width) / 1700.).clamp(1., 1.35);
        let style = appearance::Style::read(&self.appearance);
        let dark = appearance::is_dark(&self.appearance, cx);
        let muted = cx.theme().muted_foreground;
        self.warm_browser(window, cx);
        self.prepare_browser(window, cx);
        let image = match &self.preview.content {
            preview::Content::Image(image) => Some(image.clone()),
            _ => None,
        };
        if let Some(old) = self
            .shown_image
            .take_if(|old| image.as_ref().is_none_or(|new| !Arc::ptr_eq(old, new)))
        {
            cx.drop_image(old, Some(window));
        }
        self.shown_image = image;
        let owner = cx.entity().downgrade();
        let preview_ink = if dark {
            rgb(0xe8ede6).into()
        } else {
            cx.theme().foreground
        };
        let preview_content = div()
            .id("preview-content")
            .debug_selector(|| "preview-content".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(if let preview::Content::Image(image) = &self.preview.content {
                div().size_full().p_3().child(img(ImageSource::Render(image.clone())).size_full().object_fit(ObjectFit::Contain))
            } else if let preview::Content::Text(content) = &self.preview.content {
                div().p_5().child(
                    TextView::markdown("artifact-preview", content.clone()).selectable(true)
                        .on_link_click(move |url, _, _, cx| {
                            let _ = owner.update(cx, |this, cx| this.open_reference(url, cx));
                        }),
                )
            } else if let Some(browser) = &self.preview.browser {
                div().size_full().child(browser.clone())
            } else if !matches!(self.preview.content, preview::Content::Empty) {
                div().p_5().child(match &self.preview.content {
                    preview::Content::Loading => tr!("Loading preview…", "Carregando prévia…").to_owned(),
                    preview::Content::Error(message) => message.clone(),
                    preview::Content::External => tr!("Use Open outside Forge to view this format in the right app.", "Use Abrir fora do Forge para ver este formato no aplicativo apropriado.").to_owned(),
                    _ => tr!("Preparing preview…", "Preparando prévia…").to_owned(),
                })
            } else {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_5()
                    .text_color(if dark {
                        rgb(0xe8ede6).into()
                    } else {
                        cx.theme().foreground
                    })
                    .child(
                        div()
                            .relative()
                            .w(px(240. * scale))
                            .h(px(235. * scale))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(20.))
                                    .top(px(8.))
                                    .w(px(180. * scale))
                                    .h(px(190. * scale))
                                    .rounded(px(18.))
                                    .border_1()
                                    .border_color(style.chrome().opacity(0.2))
                                    .bg(style.chrome().opacity(0.035)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(38.))
                                    .top(px(27.))
                                    .w(px(180. * scale))
                                    .h(px(190. * scale))
                                    .rounded(px(18.))
                                    .border_1()
                                    .border_color(style.chrome().opacity(0.3))
                                    .bg(linear_gradient(
                                        140.,
                                        linear_color_stop(style.chrome().opacity(0.17), 0.),
                                        linear_color_stop(style.canvas(true).opacity(0.9), 1.),
                                    ))
                                    .shadow_lg()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .text_size(px(72. * scale))
                                            .font_family("Georgia")
                                            .text_color(style.chrome())
                                            .child("f."),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .font_family(style.title_font())
                            .text_size(px(30. * scale))
                            .child(tr!("Preview of your creation", "Prévia da sua criação")),
                    )
                    .child(
                        div()
                            .max_w(px(340. * scale))
                            .text_center()
                            .text_sm()
                            .text_color(if dark {
                                style.chrome().opacity(0.75)
                            } else {
                                muted
                            })
                            .child(tr!("A preview of what we are creating will appear here. Ask for changes in the conversation.", "A prévia do que estamos criando aparecerá aqui. Peça alterações na conversa.")),
                    )
            });
        let mut preview = div().flex().flex_col().size_full().min_h_0();
        if self.activity.phase != activity::Phase::Idle || self.preview.last_change.is_some() {
            let headline = if self.activity_waiting {
                tr!(
                    "Waiting for your reply in the conversation",
                    "Aguardando sua resposta na conversa"
                )
            } else if self.activity.phase == activity::Phase::Idle {
                tr!(
                    "Change detected in the project",
                    "Alteração detectada no projeto"
                )
            } else {
                self.activity.headline()
            };
            let mut activity = div()
                .debug_selector(|| "result-activity".into())
                .flex()
                .flex_col()
                .flex_shrink_0()
                .min_w_0()
                .px_3()
                .py_2()
                .gap_1()
                .bg(cx.theme().muted.opacity(0.35))
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_ellipsis()
                                .child(headline.to_owned()),
                        )
                        .when(!self.activity.entries.is_empty(), |row| {
                            row.child(
                                Button::new("activity-toggle")
                                    .debug_selector(|| "activity-toggle".into())
                                    .ghost()
                                    .small()
                                    .label(if self.activity_expanded {
                                        tr!("Hide", "Ocultar")
                                    } else {
                                        tr!("Activity", "Atividade")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.activity_expanded = !this.activity_expanded;
                                        cx.notify();
                                    })),
                            )
                        }),
                );
            if let Some(file) = &self.preview.last_change {
                activity = activity.child(
                    div()
                        .debug_selector(|| "result-file-change".into())
                        .text_xs()
                        .text_color(muted)
                        .text_ellipsis()
                        .child(tf!(
                            "Change detected: {file}",
                            "Alteração detectada: {file}"
                        )),
                );
            }
            if self.activity_expanded {
                let mut details = div()
                    .id("activity-details")
                    .debug_selector(|| "activity-details".into())
                    .max_h(px(120.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1();
                for entry in self.activity.entries.iter().rev() {
                    let status = match entry.status {
                        activity::Status::Running => tr!("In progress", "Em andamento"),
                        activity::Status::Completed => tr!("Done", "Concluído"),
                        activity::Status::Failed => tr!("Failed", "Falhou"),
                        activity::Status::Unconfirmed => {
                            tr!("Not confirmed as done", "Sem confirmação de conclusão")
                        }
                    };
                    let file = entry.file.as_ref().map_or_default(|f| format!(" · {f}"));
                    let line = format!("{}{file} · {status}", entry.label);
                    details = details.child(div().text_xs().child(line));
                }
                activity = activity.child(details);
            }
            preview = preview.child(activity);
        }
        if let Some(delivery) = self.work.as_ref().and_then(|w| w.delivery.as_ref())
            && (delivery.artifacts.len() > 1
                || self
                    .preview
                    .reference
                    .as_ref()
                    .is_some_and(|r| !delivery.artifacts.contains(r)))
        {
            let mut files = div().flex().flex_wrap().gap_1().px_3();
            for (i, target) in delivery.artifacts.iter().enumerate() {
                let target = target.clone();
                let label = Path::new(&target)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                files = files.child(
                    Button::new(("result-file", i))
                        .ghost()
                        .text_color(preview_ink)
                        .label(label)
                        .selected(self.preview.reference.as_ref() == Some(&target))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_reference(&target, cx)),
                        ),
                );
            }
            preview = preview.child(files);
        }
        preview.child(preview_content)
    }
}
impl Conversation {
    fn model_picker(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.owner.0.clone();
        let models = self.models.clone();
        let selected = self.model.clone();
        let menu_state = window.use_keyed_state("model-menu", cx, |_, _| None::<Entity<PopupMenu>>);
        let reset_menu = menu_state.clone();
        let refresh_owner = owner.clone();
        Popover::new("model-popover")
            .appearance(false)
            .anchor(Anchor::BottomLeft)
            .trigger_style(
                StyleRefinement::default()
                    .min_w_0()
                    .max_w(px(180.))
                    .flex_1(),
            )
            .on_open_change(move |open, _, cx| {
                if !open {
                    reset_menu.update(cx, |menu, _| *menu = None);
                    let _ = refresh_owner.update(cx, |_, cx| cx.notify());
                }
            })
            .trigger(
                Button::new("model")
                    .debug_selector(|| "model-picker".into())
                    .accessibility_label(tr!("Choose a model", "Escolher modelo"))
                    .tooltip(
                        self.model
                            .clone()
                            .unwrap_or_else(|| tr!("Default model", "Modelo padrão").into()),
                    )
                    .w_full()
                    .min_w_0()
                    .max_w(px(180.))
                    .disabled(self.busy)
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(div().min_w_0().text_ellipsis().child(
                                self.model.clone().unwrap_or_else(|| {
                                    tr!("Default model", "Modelo padrão").into()
                                }),
                            ))
                            .child(
                                Icon::new(IconName::ChevronDown)
                                    .with_size(px(14.))
                                    .flex_shrink_0(),
                            ),
                    ),
            )
            .content(move |_, window, cx| {
                let menu = menu_state.read(cx).clone().unwrap_or_else(|| {
                    let owner = owner.clone();
                    let models = models.clone();
                    let selected = selected.clone();
                    let menu = PopupMenu::build(window, cx, move |menu, _, _| {
                        let mut menu = menu
                            .min_w(px(220.))
                            .max_w(px(280.))
                            .max_h(px(320.))
                            .scrollable(true);
                        for model in std::iter::once(None).chain(models.into_iter().map(Some)) {
                            let owner = owner.clone();
                            let label = model
                                .clone()
                                .unwrap_or_else(|| tr!("Default model", "Modelo padrão").into());
                            menu = menu.item(
                                PopupMenuItem::new(label)
                                    .checked(model == selected)
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |this, cx| {
                                            if this.busy
                                                || model.as_ref().is_some_and(|model| {
                                                    !this.models.contains(model)
                                                })
                                            {
                                                return;
                                            }
                                            this.model.clone_from(&model);
                                            this.publish(cx);
                                            cx.notify();
                                        });
                                    }),
                            );
                        }
                        menu
                    });
                    menu.focus_handle(cx).focus(window, cx);
                    let popover = cx.entity().downgrade();
                    window
                        .subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
                            let _ = popover.update(cx, |state, cx| state.dismiss(window, cx));
                        })
                        .detach();
                    menu_state.update(cx, |state, _| *state = Some(menu.clone()));
                    menu
                });
                div()
                    .relative()
                    .debug_selector(|| "model-menu".into())
                    .child(menu)
                    .child(workspace::browser_overlay(owner.clone()))
            })
    }

    fn render_message(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((message, row)) = self.rows.get(index).cloned() else {
            return div().into_any_element();
        };
        let range = row.range.clone();
        let (first, last) = (range.start == 0, range.end == message.text.len());
        // Code split across rows reads as one block: the border and padding where the
        // block continues (15 px: `pt`/`pb` 14 and the border) are clipped.
        let code_continues = self
            .rows
            .get(index + 1)
            .is_some_and(|(next, row)| Arc::ptr_eq(next, &message) && row.fence.is_some());
        let text = match &row.fence {
            Some(fence) => format!(
                "{}
{}",
                &message.text[fence.clone()],
                &message.text[range.clone()]
            ),
            None => message.text[range.clone()].to_owned(),
        };
        let scale = (f32::from(window.viewport_size().width) / 1700.).clamp(1., 1.35);
        let muted = cx.theme().muted_foreground;
        let owner = self.owner.0.clone();
        let mut message_images = div().flex().flex_wrap().gap_2();
        for (i, path) in message.images.iter().enumerate() {
            let target = path.clone();
            let source = media::chat_image(path, &self.thumbnails, size(px(280.), px(190.)));
            message_images = message_images.child(
                div()
                    .id((SharedString::from(format!("image-{}", message.id)), i))
                    .cursor_pointer()
                    .on_click(
                        self.owner
                            .listener(move |this, _, _, cx| this.open_reference(&target, cx)),
                    )
                    .child(
                        img(source)
                            .w(px(280.))
                            .h(px(190.))
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        }
        div()
            .debug_selector(move || format!("message-{index}"))
            .when(first, Styled::pt_4)
            // A row continuing a reply keeps the paragraph gap its text view leaves out.
            .when(!first && !row.joined, |row| row.pt(rems(0.75)))
            .when(last, Styled::pb_4)
            .flex()
            .flex_col()
            .gap_3()
            .when(first, |row| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .size(px(32. * scale))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(cx.theme().primary.opacity(0.18))
                                .text_color(cx.theme().foreground)
                                .child(if message.role == Role::User {
                                    tr!("Y", "V")
                                } else {
                                    "F"
                                }),
                        )
                        .child(div().text_sm().text_color(muted).child(
                            if message.role == Role::User {
                                tr!("You", "Você")
                            } else {
                                "FORGE"
                            },
                        )),
                )
            })
            .child(
                div()
                    .when(row.fence.is_some() || code_continues, |clip| {
                        clip.overflow_hidden()
                    })
                    .child(
                        div()
                            .when(row.fence.is_some(), |text| text.mt(px(-15.)))
                            .when(code_continues, |text| text.mb(px(-15.)))
                            .child(
                                TextView::markdown(
                                    SharedString::from(format!(
                                        "msg-{}-{}",
                                        message.id, range.start
                                    )),
                                    text,
                                )
                                .selectable(true)
                                .on_link_click(
                                    move |url, _, _, cx| {
                                        let _ = owner
                                            .update(cx, |this, cx| this.open_reference(url, cx));
                                    },
                                ),
                            ),
                    ),
            )
            .when(last, |row| row.child(message_images))
            .into_any_element()
    }
}

impl Conversation {
    pub(super) fn attachment_strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(work) = &self.work else {
            return div().into_any_element();
        };
        let id = work.id.clone();
        let paths = self.attachments.clone();
        let mut row = div()
            .id("draft-attachments")
            .flex()
            .gap_2()
            .overflow_x_scroll()
            .flex_shrink_0();
        for (i, path) in paths.iter().enumerate() {
            let target = path.clone();
            let remove = path.clone();
            let id = id.clone();
            let label = Path::new(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let content = if is_image(path) {
                img(media::chat_image(
                    path,
                    &self.thumbnails,
                    size(px(104.), px(72.)),
                ))
                .w(px(104.))
                .h(px(72.))
                .object_fit(ObjectFit::Contain)
                .into_any_element()
            } else {
                div().w(px(104.)).text_sm().child(label).into_any_element()
            };
            row =
                row.child(
                    div()
                        .id(("draft-attachment", i))
                        .flex()
                        .items_start()
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .id(("open-attachment", i))
                                .cursor_pointer()
                                .on_click(self.owner.listener(move |this, _, _, cx| {
                                    this.open_reference(&target, cx)
                                }))
                                .child(content),
                        )
                        .child(
                            workspace::icon(
                                ("remove-attachment", i),
                                gpui_kit::component::IconName::Close,
                                tr!("Remove attachment", "Remover anexo"),
                            )
                            .disabled(self.busy)
                            .on_click(self.owner.listener(
                                move |this, _, _, cx| {
                                    if let Err(e) = this.store.update_session(&id, |s| {
                                        s.attachments.retain(|p| p != &remove);
                                        Ok(())
                                    }) {
                                        this.error = Some(e.to_string());
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                );
        }
        row.into_any_element()
    }
}
