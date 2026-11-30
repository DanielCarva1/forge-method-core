//! Connection selection is presentation/integration state, never a core workflow.
use crate::{tf, tr};
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
    #[default]
    Codex,
    Claude,
    Api,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    #[serde(default)]
    pub agent: Agent,
    #[serde(default)]
    pub executable: String,
    #[serde(default = "default_provider")]
    pub provider: String,
    #[serde(default)]
    pub model: String,
}
fn default_provider() -> String {
    "openrouter".into()
}
impl Default for Connection {
    fn default() -> Self {
        Self {
            agent: Agent::Codex,
            executable: String::new(),
            provider: default_provider(),
            model: String::new(),
        }
    }
}

pub const PROVIDERS: [(&str, &str, &str); 4] = [
    ("anthropic", "Claude (Anthropic)", "ANTHROPIC_API_KEY"),
    ("openrouter", "OpenRouter", "OPENROUTER_API_KEY"),
    ("deepseek", "DeepSeek", "DEEPSEEK_API_KEY"),
    ("moonshotai", "Kimi (Moonshot)", "MOONSHOT_API_KEY"),
];
impl Connection {
    pub fn read(preferences: &serde_json::Value) -> Self {
        Self::deserialize(&preferences["connection"]).unwrap_or_default()
    }
    pub fn label(&self) -> &str {
        match self.agent {
            Agent::Codex => "Codex",
            Agent::Claude => "Claude Code",
            Agent::Api => PROVIDERS
                .iter()
                .find(|p| p.0 == self.provider)
                .map_or("API", |p| p.1),
        }
    }
    pub fn identity(&self) -> String {
        match self.agent {
            Agent::Codex => "codex".into(),
            Agent::Claude => "acp:claude".into(),
            Agent::Api => format!("acp:opencode:{}", self.provider),
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.agent == Agent::Api {
            ensure!(
                PROVIDERS.iter().any(|p| p.0 == self.provider),
                tr!(
                    "Choose a supported provider",
                    "Escolha um provedor compatível"
                )
            );
            ensure!(
                !self.model.trim().is_empty() && !self.model.contains(char::is_whitespace),
                tr!(
                    "Enter the model ID from the provider",
                    "Informe o identificador do modelo no provedor"
                )
            );
        }
        Ok(())
    }
    pub fn resolve(&self) -> Result<PathBuf> {
        let name = match self.agent {
            Agent::Codex => "codex",
            Agent::Claude => "claude-agent-acp",
            Agent::Api => "opencode",
        };
        if !self.executable.trim().is_empty() {
            let path = PathBuf::from(&self.executable);
            ensure!(
                path.is_absolute() && path.is_file(),
                tr!(
                    "Choose a program that exists",
                    "Escolha um executável existente"
                )
            );
            return Ok(path);
        }
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if path.is_file() {
                return Ok(path);
            }
            let npm = match self.agent {
                Agent::Claude => {
                    dir.join("node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js")
                }
                Agent::Api => dir.join(
                    "node_modules/opencode-ai/node_modules/opencode-windows-x64/bin/opencode.exe",
                ),
                Agent::Codex => continue,
            };
            if npm.is_file() {
                return Ok(npm);
            }
        }
        bail!(tf!(
            "{} was not found. Install the agent and choose its program in Connection settings.",
            "{} não foi encontrado. Instale o agente e selecione seu executável em Conexão.",
            if self.agent == Agent::Claude {
                tr!(
                    "The Claude Agent ACP adapter",
                    "O adaptador Claude Agent ACP"
                )
            } else {
                tr!("OpenCode", "O OpenCode")
            }
        ))
    }
    pub fn key(&self) -> Result<Option<String>> {
        if self.agent != Agent::Api {
            return Ok(None);
        }
        if let Some(key) = vault::read(&self.provider)? {
            return Ok(Some(key));
        }
        let variable = PROVIDERS
            .iter()
            .find(|p| p.0 == self.provider)
            .map_or("", |p| p.2);
        Ok(std::env::var(variable)
            .ok()
            .filter(|s| !s.trim().is_empty()))
    }
    pub fn opencode_config(&self) -> serde_json::Value {
        // Mirror the Codex defaults: edits inside the project proceed; shell
        // commands and paths outside the project need the person's approval in Forge.
        serde_json::json!({
            "model": self.qualified_model(),
            "enabled_providers": [self.provider],
            "provider": {self.provider.clone(): {"options": {"apiKey": "{env:FORGE_PROVIDER_KEY}"}}},
            "permission": {
                "edit": "allow",
                "bash": "ask",
                "webfetch": "allow",
                "external_directory": "ask",
                "doom_loop": "ask"
            }
        })
    }
    pub fn qualified_model(&self) -> String {
        if self.model.starts_with(&format!("{}/", self.provider)) {
            self.model.clone()
        } else {
            format!("{}/{}", self.provider, self.model)
        }
    }
}

pub fn check_session(store: &forge_core::Store, id: &str, selected: &Connection) -> Result<()> {
    let session = store.session(id)?;
    if session.thread.is_some() {
        ensure!(
            session.host.as_deref().unwrap_or("codex") == selected.identity(),
            tf!(
                "This conversation belongs to a different connection. Go back to the original connection, or start a new conversation to use {}. Your history was kept.",
                "Esta conversa pertence a outra conexão. Retome a conexão original ou crie uma nova conversa para usar {}. O histórico foi preservado.",
                selected.label()
            )
        );
    }
    Ok(())
}

#[cfg(windows)]
pub mod vault {
    use super::*;
    use windows::{
        Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*},
        core::{PCWSTR, PWSTR},
    };
    fn target(provider: &str) -> Vec<u16> {
        format!("Forge/provider/{provider}")
            .encode_utf16()
            .chain(Some(0))
            .collect()
    }
    pub fn write(provider: &str, key: &str) -> Result<()> {
        ensure!(
            PROVIDERS.iter().any(|p| p.0 == provider),
            tr!("Invalid provider", "Provedor inválido")
        );
        ensure!(
            !key.is_empty() && key.len() <= 2500,
            tr!("Invalid key", "Chave inválida")
        );
        let mut target = target(provider);
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: u32::try_from(key.len())?,
            // CredWriteW only reads the blob.
            CredentialBlob: key.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: every pointer in `credential` refers to a live buffer for the whole call.
        unsafe { CredWriteW(&raw const credential, 0) }.map_err(|_| {
            anyhow::anyhow!(tr!(
                "Couldn't save the key in Windows Credential Manager",
                "Não foi possível salvar a chave no Gerenciador de Credenciais do Windows"
            ))
        })
    }
    pub fn read(provider: &str) -> Result<Option<String>> {
        let target = target(provider);
        let mut credential = std::ptr::null_mut();
        // SAFETY: `target` is NUL-terminated and outlives the call; `credential` is an out pointer.
        match unsafe {
            CredReadW(
                PCWSTR(target.as_ptr()),
                CRED_TYPE_GENERIC,
                None,
                &raw mut credential,
            )
        } {
            Ok(()) => {
                // SAFETY: on success `credential` points to a valid CREDENTIALW until CredFree.
                // An empty blob may be null, which `from_raw_parts` does not allow.
                let value = String::from_utf8(unsafe {
                    let c = &*credential;
                    match c.CredentialBlobSize {
                        0 => Vec::new(),
                        n => std::slice::from_raw_parts(c.CredentialBlob, n as usize).to_vec(),
                    }
                });
                // SAFETY: allocated by CredReadW above and freed exactly once.
                unsafe { CredFree(credential.cast()) };
                Ok(Some(value.map_err(|_| {
                    anyhow::anyhow!(tr!(
                        "The saved key couldn't be read",
                        "A chave salva não pôde ser lida"
                    ))
                })?))
            }
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
            Err(_) => bail!(tr!(
                "Couldn't access the saved key in Windows",
                "Não foi possível acessar a chave salva no Windows"
            )),
        }
    }
}
#[cfg(not(windows))]
pub mod vault {
    use super::*;
    pub fn write(_: &str, _: &str) -> Result<()> {
        bail!(tr!(
            "Use the provider's environment variable on this platform",
            "Use a variável de ambiente do provedor nesta plataforma"
        ))
    }
    pub fn read(_: &str) -> Result<Option<String>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn providers_use_distinct_sessions_and_never_serialize_keys() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = forge_core::Store::open(&dir.path().join("state.db"))?;
        let work = store.create(dir.path(), "Keep context")?;
        store.update_session(&work.id, |s| {
            s.thread = Some("old-codex-thread".into());
            Ok(())
        })?;
        for (provider, _, _) in PROVIDERS {
            let selected = Connection {
                agent: Agent::Api,
                provider: provider.into(),
                model: "test-model".into(),
                ..Default::default()
            };
            selected.validate()?;
            ensure!(check_session(&store, &work.id, &selected).is_err());
            ensure!(
                selected.opencode_config()["provider"][provider]["options"]["apiKey"]
                    == "{env:FORGE_PROVIDER_KEY}"
            );
            let permission = &selected.opencode_config()["permission"];
            ensure!(permission["bash"] == "ask" && permission["external_directory"] == "ask");
            ensure!(!serde_json::to_string(&selected)?.contains("apiKey"));
        }
        check_session(&store, &work.id, &Connection::default())?;
        Ok(())
    }
}
