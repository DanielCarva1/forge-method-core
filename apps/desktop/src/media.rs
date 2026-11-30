use super::*;
use forge_desktop::attachments::is_image;

pub(super) fn embedded_image(reference: &str) -> Result<Arc<Image>> {
    anyhow::ensure!(
        reference.len() <= 24 * 1024 * 1024,
        tr!(
            "Image is too large for the conversation.",
            "Imagem grande demais para a conversa."
        )
    );
    let data = data_url::DataUrl::process(reference).map_err(|_| {
        anyhow::anyhow!(tr!(
            "Invalid image reference.",
            "Referência de imagem inválida."
        ))
    })?;
    anyhow::ensure!(
        data.mime_type().type_ == "image",
        tr!(
            "That reference isn't an image.",
            "A referência não é uma imagem."
        )
    );
    let (bytes, _) = data.decode_to_vec().map_err(|_| {
        anyhow::anyhow!(tr!(
            "Couldn't read the image from the conversation.",
            "Não foi possível ler a imagem da conversa."
        ))
    })?;
    let format = ImageFormat::from_mime_type(image::guess_format(&bytes)?.to_mime_type())
        .ok_or_else(|| {
            anyhow::anyhow!(tr!(
                "Unsupported image format.",
                "Formato de imagem não suportado."
            ))
        })?;
    Ok(Arc::new(Image::from_bytes(format, bytes)))
}

pub(super) struct EmbeddedImage;

impl Asset for EmbeddedImage {
    type Source = Arc<str>;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            embedded_image(&source)?
                .to_image_data(renderer)
                .map_err(Into::into)
        }
    }
}

pub(super) fn conversation_image(reference: &str) -> ImageSource {
    if reference.starts_with("data:") {
        let source: Arc<str> = reference.into();
        ImageSource::Custom(Arc::new(move |window, cx| {
            window.use_asset::<EmbeddedImage>(&source, cx)
        }))
    } else if reference.starts_with("https://") || reference.starts_with("http://") {
        reference.to_owned().into()
    } else {
        PathBuf::from(reference).into()
    }
}

enum Source {
    File(PathBuf),
    Image(Vec<u8>),
}

fn import(data: &Path, id: &str, sources: Vec<Source>, store: &Store) -> Result<()> {
    let parent = data.join("Attachments").join(id);
    std::fs::create_dir_all(&parent)?;
    // A failed batch is removed by TempDir; only a complete batch enters the draft.
    let batch = tempfile::tempdir_in(parent)?;
    let mut kept = Vec::new();
    for (index, source) in sources.into_iter().enumerate() {
        let folder = batch.path().join(index.to_string());
        std::fs::create_dir(&folder)?;
        let path = match source {
            Source::File(source) => {
                anyhow::ensure!(
                    source.is_file(),
                    tr!("Choose files to attach.", "Escolha arquivos para anexar.")
                );
                let path = folder.join(source.file_name().unwrap_or_default());
                std::fs::copy(source, &path)?;
                path
            }
            Source::Image(bytes) => {
                let format = image::guess_format(&bytes)?;
                let path = folder.join(tf!(
                    "pasted-image.{}",
                    "imagem-colada.{}",
                    format.extensions_str()[0]
                ));
                anyhow::ensure!(
                    is_image(&path.to_string_lossy()),
                    tr!(
                        "Unsupported image format for pasting. Save the reference as PNG or JPEG.",
                        "Formato de imagem não suportado para colar. Salve a referência como PNG ou JPEG."
                    )
                );
                std::fs::write(&path, bytes)?;
                path
            }
        };
        if is_image(&path.to_string_lossy()) {
            image::ImageReader::open(&path)?
                .with_guessed_format()?
                .decode()?;
        }
        kept.push(path.canonicalize()?.to_string_lossy().into_owned());
    }
    store.update_session(id, |s| {
        s.attachments.extend(kept);
        Ok(())
    })?;
    let _ = batch.keep();
    Ok(())
}

impl Forge {
    pub(super) fn request_close(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.save_draft(cx) {
            return false;
        }
        self.close_after_import = self.importing.is_some();
        cx.notify();
        !self.close_after_import
    }

    pub(super) fn attachments_loading(&self) -> bool {
        self.work
            .as_ref()
            .is_some_and(|w| self.importing.as_ref() == Some(&w.id))
    }

    fn import_attachments(
        &mut self,
        id: &str,
        sources: Vec<Source>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            return;
        }
        if self.busy || self.importing.is_some() {
            self.error = Some(
                tr!(
                    "Wait for the attachments to finish preparing, or for the current send to end.",
                    "Aguarde o preparo dos anexos ou o envio atual terminar."
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let id = id.to_owned();
        self.importing = Some(id.clone());
        self.error = None;
        let data = self.data.clone();
        let store = self.store.clone();
        let task = cx
            .background_executor()
            .spawn(async move { import(&data, &id, sources, &store) });
        cx.spawn_in(window, async move |view, cx| {
            let result = task.await;
            let _ = view.update_in(cx, |this, window, cx| {
                this.importing = None;
                if let Err(error) = result {
                    this.close_after_import = false;
                    this.error = Some(tf!("Couldn't prepare the attachments. None of the files in this batch were added: {error}", "Não foi possível preparar os anexos. Nenhum arquivo deste lote foi adicionado: {error}"));
                    this.show_pane(0, cx);
                } else if this.close_after_import {
                    this.close_after_import = false;
                    if this.save_draft(cx) { window.remove_window(); }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn attach_paths(
        &mut self,
        id: &str,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.import_attachments(
            id,
            paths.iter().cloned().map(Source::File).collect(),
            window,
            cx,
        );
    }

    pub(super) fn paste_attachments(
        &mut self,
        clipboard: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let sources: Vec<_> = clipboard
            .entries()
            .iter()
            .flat_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => {
                    paths.0.iter().cloned().map(Source::File).collect()
                }
                ClipboardEntry::Image(image) => vec![Source::Image(image.bytes.clone())],
                _ => vec![],
            })
            .collect();
        if sources.is_empty() {
            return false;
        }
        if let Some(id) = self.work.as_ref().map(|w| w.id.clone()) {
            self.import_attachments(&id, sources, window, cx);
        }
        true
    }
}
