use super::*;
use forge_desktop::connection::{Agent, Connection, PROVIDERS};
use gpui_kit::component::input::{Input, InputState};

#[derive(Clone, PartialEq)]
pub(super) struct Editor {
    pub selected: Connection,
    pub executable: Entity<InputState>,
    pub model: Entity<InputState>,
    pub key: Entity<InputState>,
}
impl Forge {
    pub(super) fn open_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let selected = Connection::read(&self.appearance);
        let executable = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("Detect automatically", "Detectar automaticamente"))
        });
        executable.update(cx, |s, cx| s.set_value(&selected.executable, window, cx));
        let model = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!(
                "Model ID from the provider",
                "Identificador do modelo no provedor"
            ))
        });
        model.update(cx, |s, cx| s.set_value(&selected.model, window, cx));
        let key = cx.new(|cx| {
            InputState::new(window, cx).masked(true).placeholder(tr!(
                "New key; leave empty to keep the saved one",
                "Nova chave; deixe vazio para manter a salva"
            ))
        });
        self.connection_editor = Some(Editor {
            selected,
            executable,
            model,
            key,
        });
        cx.notify();
    }
    pub(super) fn apply_connection(
        &mut self,
        new_conversation: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(editor) = self.connection_editor.clone() else {
            return;
        };
        if !self.save_draft(cx) {
            return;
        }
        let mut selected = editor.selected;
        selected.executable = editor.executable.read(cx).value().trim().to_owned();
        selected.model = editor.model.read(cx).value().trim().to_owned();
        let result: Result<()> = (|| {
            selected.validate()?;
            if !new_conversation && let Some(work) = &self.work {
                forge_desktop::connection::check_session(&self.store, &work.id, &selected)?;
            }
            if selected.agent != Agent::Codex {
                selected.resolve()?;
            }
            let key = editor.key.read(cx).value().trim().to_owned();
            if selected.agent == Agent::Api && key.is_empty() {
                anyhow::ensure!(
                    selected.key()?.is_some(),
                    tr!(
                        "Enter an API key before connecting",
                        "Informe uma chave de API antes de conectar"
                    )
                );
            }
            if selected.agent == Agent::Api && !key.is_empty() {
                forge_desktop::connection::vault::write(&selected.provider, &key)?;
            }
            let mut preferences = self.appearance.clone();
            preferences["connection"] = serde_json::to_value(&selected)?;
            std::fs::write(
                self.data.join("preferences.json"),
                serde_json::to_vec(&preferences)?,
            )?;
            self.appearance = preferences;
            Ok(())
        })();
        if let Err(error) = result {
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        editor.key.update(cx, |s, cx| s.set_value("", window, cx));
        self.connection_editor = None;
        self.disconnect();
        self.account = None;
        self.models.clear();
        self.model = None;
        if new_conversation {
            let previous = self.work.as_ref().map(|w| w.id.clone());
            let root = self.work.as_ref().map(|w| PathBuf::from(&w.root));
            self.create(root, window, cx);
            if self.work.as_ref().map(|w| w.id.clone()) == previous {
                return;
            }
        }
        self.connect(cx);
        cx.notify();
    }
}
impl panes::Conversation {
    pub(super) fn connection_panel(&self, editor: &Editor) -> AnyElement {
        let mut choices = div().flex().flex_wrap().gap_2();
        for (id, label, agent) in [
            ("connection-codex", "Codex", Agent::Codex),
            ("connection-claude", "Claude Code", Agent::Claude),
            (
                "connection-api",
                tr!("API key", "API com chave"),
                Agent::Api,
            ),
        ] {
            let button = Button::new(id)
                .label(label)
                .selected(editor.selected.agent == agent)
                .on_click(self.owner.listener(move |this, _, window, cx| {
                    if let Some(editor) = &mut this.connection_editor
                        && editor.selected.agent != agent
                    {
                        editor.selected.agent = agent.clone();
                        editor
                            .executable
                            .update(cx, |s, cx| s.set_value("", window, cx));
                        editor.model.update(cx, |s, cx| s.set_value("", window, cx));
                        editor.key.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    cx.notify();
                }));
            choices = choices.child(div().debug_selector(move || id.into()).child(button));
        }
        let mut panel=div().debug_selector(||"connection-editor".into()).flex().flex_col().gap_2().p_3()
            .child(tr!("Agent connection", "Conexão do agente"))
            .child(choices)
            .child(match editor.selected.agent {
                Agent::Codex=>tr!("Uses the Codex you have installed and the account connected to it.", "Usa o Codex instalado e a conta conectada nele."),
                Agent::Claude=>tr!("Uses the Claude Agent ACP adapter you have installed and your Claude sign-in. Needs Node.js for npm installs.", "Usa o adaptador Claude Agent ACP instalado e a autenticação do Claude. Requer Node.js para instalações npm."),
                Agent::Api=>tr!("Uses the OpenCode you have installed to run tools with the provider you choose. The key is stored in Windows Credential Manager.", "Usa o OpenCode instalado para executar ferramentas com o provedor escolhido. A chave fica no Gerenciador de Credenciais do Windows."),
            });
        if editor.selected.agent == Agent::Api {
            let label = editor.selected.label().to_owned();
            panel = panel
                .child(
                    Button::new("connection-provider")
                        .label(tf!("Provider: {label}", "Provedor: {label}"))
                        .on_click(self.owner.listener(|this, _, window, cx| {
                            if let Some(editor) = &mut this.connection_editor {
                                let index = PROVIDERS
                                    .iter()
                                    .position(|p| p.0 == editor.selected.provider)
                                    .unwrap_or(0);
                                editor.selected.provider =
                                    PROVIDERS[(index + 1) % PROVIDERS.len()].0.into();
                                editor.key.update(cx, |s, cx| s.set_value("", window, cx));
                                editor.model.update(cx, |s, cx| s.set_value("", window, cx));
                            }
                            cx.notify();
                        })),
                )
                .child(Input::new(&editor.model).aria_label(tr!("API model", "Modelo da API")))
                .child(Input::new(&editor.key).aria_label(tr!("API key", "Chave de API")));
        }
        let path = editor.executable.clone();
        panel
            .child(Input::new(&editor.executable).aria_label(tr!(
                "Agent path; leave empty to detect",
                "Caminho do agente; vazio para detectar"
            )))
            .child(
                Button::new("connection-executable")
                    .label(tr!("Choose installed agent", "Escolher agente instalado"))
                    .on_click(self.owner.listener(move |_, _, window, cx| {
                        let picker = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some(
                                tr!(
                                    "Agent program or the adapter's .js script",
                                    "Executável do agente ou script .js do adaptador"
                                )
                                .into(),
                            ),
                        });
                        let path = path.clone();
                        cx.spawn_in(window, async move |_, cx| {
                            if let Ok(Ok(Some(paths))) = picker.await
                                && let Some(selected) = paths.first()
                            {
                                let _ = cx.update(|window, cx| {
                                    path.update(cx, |s, cx| {
                                        s.set_value(
                                            selected.to_string_lossy().to_string(),
                                            window,
                                            cx,
                                        )
                                    })
                                });
                            }
                        })
                        .detach();
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("connection-save")
                            .primary()
                            .label(tr!("Save and connect", "Salvar e conectar"))
                            .on_click(self.owner.listener(|this, _, window, cx| {
                                this.apply_connection(false, window, cx)
                            })),
                    )
                    .child(
                        Button::new("connection-new")
                            .label(tr!("Use in a new conversation", "Usar em nova conversa"))
                            .on_click(self.owner.listener(|this, _, window, cx| {
                                this.apply_connection(true, window, cx)
                            })),
                    )
                    .child(
                        Button::new("connection-cancel")
                            .label(tr!("Cancel", "Cancelar"))
                            .on_click(self.owner.listener(|this, _, _, cx| {
                                this.connection_editor = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }
}
