use super::panes::*;
use super::*;
use forge_desktop::attachments::is_image;
use gpui_kit::component::{IconName, Sizable};
use gpui_kit::prelude::FluentBuilder;
use workspace::icon;
impl Render for Conversation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let scale = (f32::from(window.viewport_size().width) / 1700.).clamp(1., 1.35);
        let style = appearance::Style::read(&self.appearance);
        let muted = cx.theme().muted_foreground;
        let top = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .text_sm()
            .text_color(muted)
            .child(div().flex_1().child(self.status.clone()))
            .child(
                icon(
                    "connect",
                    IconName::RefreshCw,
                    if self.connected {
                        "Reconectar"
                    } else {
                        "Conectar agente"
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
                    self.account.clone().unwrap_or_else(|| "Entrar".into()),
                )
                .disabled(self.ready || self.busy)
                .on_click(self.owner.listener(|this, _, window, cx| {
                    if this.work.is_none() {
                        this.create(None, window, cx);
                    }
                    if this.task.is_none() {
                        this.connect(cx);
                    }
                    this.command(Command::Login);
                })),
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
            .py_5();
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
                            .child("O que você quer criar?"),
                    )
                    .child(
                        div()
                            .max_w(px(360. * scale))
                            .text_color(muted)
                            .child("Descreva sua ideia na conversa. O agente ajuda a definir o resultado e o próximo passo."),
                    ),
            );
        }
        if !self.messages.is_empty() {
            let count = self.scroll.item_count();
            if count < self.messages.len() {
                self.scroll
                    .splice(count..count, self.messages.len() - count);
            } else if count > self.messages.len() {
                self.scroll.splice(self.messages.len()..count, 0);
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
            .p_5()
            .gap_3()
            .child(top)
            .child(conversation);
        if let Some(error) = &self.error {
            body = body.child(
                div()
                    .p_3()
                    .bg(rgb(0x4a2c2f))
                    .text_color(rgb(0xffffff))
                    .rounded_md()
                    .child(error.clone()),
            );
        }
        if !self.ready && !self.busy && self.login.is_none() {
            body = body.child(div().flex().flex_col().gap_2().p_3()
                .child("Conecte sua conta para começar")
                .child(div().text_sm().child("O Forge usa o agente Codex da sua conta. Se ainda não o instalou, use o instalador oficial; depois conecte aqui. Seu rascunho fica salvo."))
                .child(div().flex().flex_wrap().gap_2()
                    .child(Button::new("setup-login").primary().label("Conectar conta")
                        .on_click(self.owner.listener(|this, _, window, cx| {
                            if this.work.is_none() { this.create(None, window, cx); }
                            if this.task.as_ref().is_none_or(|task| task.is_finished()) {
                                this.disconnect(); this.connect(cx);
                            }
                            this.command(Command::Login);
                        })))
                    .child(Button::new("setup-install").ghost().label("Instalar Codex")
                        .on_click(self.owner.listener(|this, _, _, cx| {
                            if let Err(e) = open::that_detached("https://learn.chatgpt.com/docs/windows/windows-app") {
                                this.error = Some(e.to_string()); cx.notify();
                            }
                        })))
                    .child(Button::new("setup-executable").ghost().label("Escolher executável")
                        .on_click(self.owner.listener(|_, _, window, cx| {
                            let picker = cx.prompt_for_paths(PathPromptOptions { files:true, directories:false, multiple:false, prompt:Some("Escolha codex.exe".into()) });
                            cx.spawn_in(window, async move |view,cx| {
                                if let Ok(Ok(Some(paths))) = picker.await && let Some(path) = paths.first() {
                                    let path = path.clone();
                                    let _ = view.update_in(cx, |this,window,cx| {
                                        if this.busy { return; }
                                        match host::discover(Some(&path), None, None, None) {
                                            Ok(path) => {
                                                this.appearance["host_executable"] = serde_json::json!(path);
                                                this.save_appearance();
                                                if this.work.is_none() { this.create(None,window,cx); }
                                                this.disconnect(); this.connect(cx);
                                            }
                                            Err(e) => this.error = Some(e.to_string()),
                                        }
                                        cx.notify();
                                    });
                                }
                            }).detach();
                        })))));
        }
        if let Some((id, detail)) = self.permission.front() {
            let yes = id.clone();
            let no = id.clone();
            body =
                body.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_shrink_0()
                        .gap_2()
                        .p_3()
                        .child("O agente precisa da sua autorização para esta ação:")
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
                                    .label("Permitir esta ação")
                                    .on_click(self.owner.listener(move |this, _, _, _| {
                                        this.command(Command::Permission {
                                            id: yes.clone(),
                                            allow: true,
                                        });
                                    })),
                            ),
                        )
                        .child(div().debug_selector(|| "permission-deny".into()).child(
                            Button::new("deny").label("Não permitir").on_click(
                                self.owner.listener(move |this, _, _, _| {
                                    this.command(Command::Permission {
                                        id: no.clone(),
                                        allow: false,
                                    });
                                }),
                            ),
                        )),
                );
        }
        if let Some((url, code)) = &self.login {
            let url = url.clone();
            body = body.child(
                div()
                    .flex()
                    .gap_2()
                    .child(format!("Código: {code}"))
                    .child(
                        Button::new("login-browser")
                            .label("Abrir entrada")
                            .on_click(move |_, _, _| {
                                let _ = open::that_detached(&url);
                            }),
                    )
                    .child(Button::new("cancel-login").label("Cancelar").on_click(
                        self.owner.listener(|this, _, _, _| {
                            this.command(Command::CancelLogin);
                            this.login = None;
                            this.queued = None;
                            this.busy = false;
                        }),
                    )),
            );
        }
        if let Some(text) = self.pending.clone().filter(|_| !self.busy) {
            body=body.child(div().p_3().bg(rgb(0x493c23)).text_color(rgb(0xffffff)).child(format!("Não foi possível confirmar este envio: {text}. Reconecte e confira se ele aparece no histórico. Nada será reenviado automaticamente."))
                .child(div().flex().flex_wrap().gap_2()
                    .child(Button::new("reconcile-received").label("Já aparece no histórico").disabled(!self.ready).on_click(self.owner.listener(|this,_,_,cx|this.resolve_pending(true,cx))))
                    .child(Button::new("reconcile-unsent").label("Não aparece; manter rascunho").disabled(!self.ready).on_click(self.owner.listener(|this,_,_,cx|this.resolve_pending(false,cx))))));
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
                    let mut row = div().flex().gap_2();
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
            panel = panel.child(Button::new("answer").primary().label("Responder").on_click(
                self.owner.listener(move |this, _, _, cx| {
                    let answers = ids
                        .iter()
                        .zip(&answer_inputs)
                        .map(|(id, input)| (id.clone(), input.read(cx).value().to_string()))
                        .collect();
                    this.command(Command::Answer {
                        id: id.clone(),
                        answers,
                    });
                }),
            ));
            body = body.child(panel);
        }
        let mut footer = div().flex().items_center().gap_2().child(
            icon("attach", IconName::Plus, "Adicionar referência")
                .disabled(self.busy || self.importing.is_some())
                .on_click(self.owner.listener(|this, _, window, cx| {
                    let Some(id) = this.work.as_ref().map(|w| w.id.clone()) else {
                        return;
                    };
                    let picker = cx.prompt_for_paths(PathPromptOptions {
                        files: true,
                        directories: false,
                        multiple: true,
                        prompt: Some("Referências para esta criação".into()),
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
                "Concluindo referências para fechar…"
            } else {
                "Preparando referências…"
            }));
        }
        if let Some(work) = &self.work
            && !work.attachments.is_empty()
        {
            footer = footer.child(format!("{} referência(s)", work.attachments.len()));
        }
        if !self.models.is_empty() {
            footer = footer.child(
                Button::new("model")
                    .label(self.model.clone().unwrap_or_else(|| "Modelo padrão".into()))
                    .disabled(self.busy)
                    .on_click(self.owner.listener(|this, _, _, cx| {
                        let next = this
                            .model
                            .as_ref()
                            .and_then(|m| this.models.iter().position(|s| s == m))
                            .map(|n| n + 1)
                            .unwrap_or(0);
                        this.model = this.models.get(next).cloned();
                        cx.notify();
                    })),
            );
        }
        footer = footer
            .child(div().flex_1())
            .child(
                icon(
                    "send",
                    IconName::ArrowUp,
                    "Enviar (Enter); Shift+Enter para nova linha",
                )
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
                    icon("interrupt", IconName::Square, "Interromper")
                        .on_click(self.owner.listener(|this, _, _, _| this.interrupt())),
                )
            });
        let paste_owner = self.owner.0.clone();
        body = body.child(self.attachment_strip(cx)).child(
            div()
                .debug_selector(|| "composer".into())
                .rounded(px(22.))
                .p_3()
                .bg(cx.theme().background.opacity(0.28))
                .border_1()
                .border_color(cx.theme().border.opacity(0.65))
                .child(
                    Textarea::new(&self.input)
                        .aria_label("Mensagem para o agente. Enter envia; Shift+Enter insere uma nova linha.")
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
            .child(div().text_lg().child("Suas criações"))
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("Retome uma conversa ou comece outra."),
            )
            .child(
                div().debug_selector(|| "create-work".into()).child(
                    Button::new("new")
                        .primary()
                        .label("Criar algo novo")
                        .disabled(self.busy)
                        .on_click(
                            self.owner
                                .listener(|this, _, window, cx| this.create(None, window, cx)),
                        ),
                ),
            )
            .child(
                Button::new("folder")
                    .accessibility_label("Abrir pasta")
                    .child(
                        div()
                            .debug_selector(|| "open-folder-label".into())
                            .flex_shrink_0()
                            .child("Abrir pasta"),
                    )
                    .disabled(self.busy)
                    .on_click(self.owner.listener(|this, _, window, cx| {
                        let picker = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some("Pasta do projeto".into()),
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
                "Nova criação".to_string()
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
                .child(div().text_lg().child("O combinado"))
                .child(if work.objective.is_empty() {
                    "O objetivo será registrado conforme vocês conversam.".into()
                } else {
                    work.objective.clone()
                });
            for criterion in &work.done_when {
                record = record.child(format!("• {criterion}"));
            }
            record = record.child(match work.status {
                forge_core::Status::Active => "Em andamento",
                forge_core::Status::Paused => "Pausado",
                forge_core::Status::Waiting => "Aguardando resposta",
                forge_core::Status::Completed => "Entrega registrada",
                forge_core::Status::Cancelled => "Cancelado",
            });
            let path = work.root.clone();
            record = record.child(
                Button::new("project-files")
                    .label("Arquivos do projeto")
                    .on_click(move |_, _, _| {
                        let _ = open::that_detached(dunce::simplified(Path::new(&path)));
                    }),
            );
            record = record.child(
                Button::new("work-history")
                    .label("Histórico do combinado")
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
                    .child(div().text_lg().child("Entrega"))
                    .child(delivery.summary.clone());
                for observation in &delivery.observations {
                    record = record.child(observation.clone());
                }
                for limitation in &delivery.limitations {
                    record = record.child(format!("Limitação: {limitation}"));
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
        self.prepare_browser(window, cx);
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
                div().size_full().p_3().child(img(image.clone()).size_full().object_fit(ObjectFit::Contain))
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
                    preview::Content::Loading => "Carregando prévia…".to_owned(),
                    preview::Content::Error(message) => message.clone(),
                    preview::Content::External => "Use Abrir fora do Forge para ver este formato no aplicativo apropriado.".to_owned(),
                    _ => "Preparando prévia…".to_owned(),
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
                            .child("Prévia da sua criação"),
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
                            .child("A prévia do que estamos criando aparecerá aqui. Peça alterações na conversa."),
                    )
            });
        let mut preview = div().flex().flex_col().size_full().min_h_0();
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
        let preview = preview.child(preview_content);

        preview
    }
}
impl Conversation {
    fn render_message(&self, index: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(message) = self.messages.get(index) else {
            return div().into_any_element();
        };
        let scale = (f32::from(window.viewport_size().width) / 1700.).clamp(1., 1.35);
        let muted = cx.theme().muted_foreground;
        let owner = self.owner.0.clone();
        let mut message_images = div().flex().flex_wrap().gap_2();
        for (i, path) in message.images.iter().enumerate() {
            let target = path.clone();
            let source = media::conversation_image(path);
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
            .py_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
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
                            .child(if message.role == "user" { "V" } else { "F" }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(if message.role == "user" {
                                "Você"
                            } else {
                                "FORGE"
                            }),
                    ),
            )
            .child(
                TextView::markdown(
                    SharedString::from(format!("msg-{}", message.id)),
                    message.text.clone(),
                )
                .selectable(true)
                .on_link_click(move |url, _, _, cx| {
                    let _ = owner.update(cx, |this, cx| this.open_reference(url, cx));
                }),
            )
            .child(message_images)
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
                img(PathBuf::from(path))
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
                                "Remover anexo",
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
