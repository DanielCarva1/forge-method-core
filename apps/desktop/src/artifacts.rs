//! File presentation and a read-only, project-scoped browser origin.
use crate::tr;
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Image(PathBuf),
    Text(PathBuf),
    Web { url: String, root: Option<PathBuf> },
    External(PathBuf),
}

/// A file extension the result pane shows in the WebView2 browser.
pub fn is_web(ext: &str) -> bool {
    ["html", "htm", "pdf", "svg", "mp3", "wav", "mp4"].contains(&ext.to_ascii_lowercase().as_str())
}

impl Target {
    pub fn resolve(root: &Path, reference: &str) -> Result<Self> {
        if reference.starts_with("http://") || reference.starts_with("https://") {
            let url = url::Url::parse(reference)?;
            ensure!(
                url.host_str().is_some(),
                tr!("Invalid preview address", "Endereço de prévia inválido")
            );
            return Ok(Self::Web {
                url: url.into(),
                root: None,
            });
        }
        let path = local_path(root, reference).canonicalize().context(tr!(
            "The file isn't available yet. Wait for it to be created, or choose another result.",
            "O arquivo ainda não está disponível. Aguarde a criação ou escolha outro resultado."
        ))?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        Ok(if crate::attachments::is_image(&path.to_string_lossy()) {
            Self::Image(path)
        } else if is_web(&ext) {
            let root = root
                .canonicalize()
                .ok()
                .filter(|r| path.starts_with(r))
                .unwrap_or_else(|| path.parent().unwrap_or(&path).to_path_buf());
            let mut url = url::Url::parse("http://forge-preview.localhost/")?;
            {
                let mut segments = url.path_segments_mut().expect("an http URL has a path");
                segments.clear();
                for component in path.strip_prefix(&root)?.components() {
                    segments.push(&component.as_os_str().to_string_lossy());
                }
            }
            Self::Web {
                url: url.into(),
                root: Some(root),
            }
        } else if matches!(
            ext.as_str(),
            "txt" | "md" | "json" | "yaml" | "yml" | "rs" | "py" | "js" | "ts" | "css" | "csv"
        ) {
            Self::Text(path)
        } else {
            Self::External(path)
        })
    }

    pub fn watch_root(&self) -> Option<&Path> {
        match self {
            Self::Web { root, .. } => root.as_deref(),
            Self::Image(path) | Self::Text(path) => path.parent(),
            _ => None,
        }
    }
}

pub fn local_path(root: &Path, target: &str) -> PathBuf {
    let bytes = target.as_bytes();
    let target = if bytes.len() >= 4
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && bytes[3] == b'/'
    {
        &target[1..]
    } else {
        target
    };
    root.join(target)
}

pub fn read_text(path: &Path) -> Result<String> {
    ensure!(
        path.metadata()?.len() <= 2 * 1024 * 1024,
        tr!(
            "This file is too large to preview. Use Open outside Forge.",
            "Este arquivo é grande para a prévia. Use Abrir fora do Forge."
        )
    );
    let text = std::fs::read_to_string(path)?;
    if path.extension().is_some_and(|e| e == "md") {
        return Ok(text);
    }
    let fence = "`".repeat(
        text.split(|c| c != '`')
            .map(str::len)
            .max()
            .unwrap_or(0)
            .max(2)
            + 1,
    );
    Ok(format!("{fence}text\n{text}\n{fence}"))
}

/// Every request is canonicalized: encoded traversal and symlinks cannot escape
/// the selected project. The browser receives bytes, never host tool access.
pub fn resource(root: &Path, uri: &str) -> Result<(Vec<u8>, String)> {
    let url = url::Url::parse(uri)?;
    ensure!(
        (url.scheme() == "forge-preview" && url.host_str() == Some("localhost"))
            || (url.scheme() == "http" && url.host_str() == Some("forge-preview.localhost")),
        tr!("Invalid origin", "Origem inválida")
    );
    let relative =
        percent_encoding::percent_decode_str(url.path().trim_start_matches('/')).decode_utf8()?;
    ensure!(
        !relative.contains('\\') && !relative.contains(':') && !relative.contains('\0'),
        tr!("Invalid path", "Caminho inválido")
    );
    let root = root.canonicalize()?;
    let path = root.join(relative.as_ref()).canonicalize()?;
    ensure!(
        path.starts_with(&root) && path.is_file(),
        tr!("File is outside the project", "Arquivo fora do projeto")
    );
    ensure!(
        path.metadata()?.len() <= 64 * 1024 * 1024,
        tr!(
            "File is too large to preview",
            "Arquivo grande demais para a prévia"
        )
    );
    Ok((
        std::fs::read(&path)?,
        mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_serves_unicode_assets_and_refuses_escape() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("project");
        std::fs::create_dir_all(&root)?;
        std::fs::write(root.join("página final.html"), "<h1>Olá</h1>")?;
        std::fs::write(dir.path().join("private.txt"), "outside")?;
        let Target::Web { url, .. } = Target::resolve(&root, "página final.html")? else {
            panic!("expected browser");
        };
        let (bytes, mime) = resource(&root, &url)?;
        assert_eq!(String::from_utf8(bytes)?, "<h1>Olá</h1>");
        assert_eq!(mime, "text/html");
        assert!(resource(&root, "forge-preview://localhost/p%C3%A1gina%20final.html").is_ok());
        for uri in [
            "http://forge-preview.localhost/%2e%2e%2fprivate.txt",
            "http://forge-preview.localhost/..%5cprivate.txt",
            "http://forge-preview.localhost/C:/private.txt",
            "https://other.example/private.txt",
        ] {
            assert!(resource(&root, uri).is_err(), "{uri}");
        }
        assert!(matches!(
            Target::resolve(&root, "http://localhost:3000")?,
            Target::Web { root: None, .. }
        ));
        Ok(())
    }
}
