//! Files attached to a message. No model strategy or separate transcript store.
use crate::tf;
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

pub fn is_image(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|ext| {
            ["png", "jpg", "jpeg", "webp", "gif", "bmp"]
                .contains(&ext.to_ascii_lowercase().as_str())
        })
}

pub fn input(text: &str, attachments: &[String]) -> Result<Vec<Value>> {
    let mut input = vec![json!({"type":"text","text":text})];
    for path in attachments {
        ensure!(
            Path::new(path).is_file(),
            tf!(
                "The attachment isn't available: {path}",
                "O anexo não está disponível: {path}"
            )
        );
        let path = dunce::simplified(Path::new(path)).to_string_lossy();
        if is_image(&path) {
            input.push(json!({"type":"localImage","path":path}));
        } else {
            input
                .push(json!({"type":"text","text":format!("Attached file for reference: {path}")}));
        }
    }
    Ok(input)
}

pub fn message_images(item: &Value) -> Vec<String> {
    if item["type"] == "imageGeneration" {
        return item["savedPath"]
            .as_str()
            .map(str::to_owned)
            .into_iter()
            .collect();
    }
    item["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            match part["type"].as_str() {
                Some("localImage") => part["path"].as_str(),
                Some("image") => part["url"].as_str(),
                _ => None,
            }
            .map(str::to_owned)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn images_are_multimodal_inputs_and_missing_files_are_not_silently_omitted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("image.png");
        std::fs::write(&path, include_bytes!("../design/materials/mare-glass.png")).unwrap();
        let paths = vec![path.to_string_lossy().into_owned()];
        let parts = input("Look", &paths).unwrap();
        assert_eq!(parts[1]["type"], "localImage");
        assert_eq!(message_images(&json!({"content":parts})), paths);
        assert!(input("Look", &["missing.png".into()]).is_err());
    }
}
