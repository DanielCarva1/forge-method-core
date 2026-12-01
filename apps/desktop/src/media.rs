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

type Loaded = Result<Arc<RenderImage>, ImageCacheError>;
type Key = (u64, Option<std::time::SystemTime>, u32, u32);

/// Chat images decoded once, in the background, at the size they are drawn.
/// gpui's own asset cache would keep each one decoded at full size (and in the
/// GPU atlas) for the whole session; this keeps only recent small bitmaps.
pub(super) struct Thumbnails {
    this: WeakEntity<Self>,
    /// Least recently drawn first; `None` while decoding.
    entries: VecDeque<(Key, Option<Loaded>)>,
}

impl Thumbnails {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            this: cx.weak_entity(),
            entries: VecDeque::new(),
        }
    }

    pub fn get(
        &mut self,
        reference: &str,
        size: Size<Pixels>,
        window: &Window,
        cx: &mut App,
    ) -> Option<Loaded> {
        const KEEP: usize = 48;
        // Clamped to a positive texture size before the cast.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let device = |p: Pixels| {
            (f32::from(p) * window.scale_factor())
                .ceil()
                .clamp(1., 16384.) as u32
        };
        let (width, height) = (device(size.width), device(size.height));
        let modified = (!reference.starts_with("data:"))
            .then(|| std::fs::metadata(reference).and_then(|m| m.modified()).ok())
            .flatten();
        let key = (hash(&reference), modified, width, height);
        if let Some(index) = self.entries.iter().position(|(k, _)| *k == key) {
            let entry = self.entries.remove(index)?;
            let image = entry.1.clone();
            self.entries.push_back(entry);
            return image;
        }
        let (this, view, source, loading) = (
            self.this.clone(),
            window.current_view(),
            reference.to_owned(),
            key,
        );
        let decoded = cx
            .background_executor()
            .spawn(async move { thumbnail(&source, width, height) });
        cx.spawn(async move |cx| {
            let image = decoded.await.map_err(Into::into);
            let _ = this.update(cx, |this, cx| {
                if let Some(entry) = this.entries.iter_mut().find(|(k, _)| *k == loading) {
                    entry.1 = Some(image);
                    App::notify(cx, view);
                }
            });
        })
        .detach();
        self.entries.push_back((key, None));
        while self.entries.len() > KEEP {
            if let Some((_, Some(Ok(old)))) = self.entries.pop_front() {
                // After this frame, which may still draw it.
                cx.defer(move |cx| cx.drop_image(old, None));
            }
        }
        None
    }
}

/// A chat image drawn from a thumbnail no larger than `size` (logical pixels).
pub(super) fn chat_image(
    reference: &str,
    thumbnails: &Entity<Thumbnails>,
    size: Size<Pixels>,
) -> ImageSource {
    if reference.starts_with("https://") || reference.starts_with("http://") {
        return reference.to_owned().into();
    }
    let (reference, thumbnails) = (reference.to_owned(), thumbnails.clone());
    ImageSource::Custom(Arc::new(move |window, cx| {
        thumbnails.update(cx, |thumbnails, cx| {
            thumbnails.get(&reference, size, window, cx)
        })
    }))
}

/// Decodes a file or `data:` image, scaled down (keeping its aspect) to fit
/// `width` x `height` device pixels. Animated images keep their first frame.
pub(super) fn thumbnail(reference: &str, width: u32, height: u32) -> Result<Arc<RenderImage>> {
    use image::ImageDecoder as _;
    let bytes = if reference.starts_with("data:") {
        embedded_image(reference)?.bytes.clone()
    } else {
        std::fs::read(reference)?
    };
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = image::DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    if image.width() > width || image.height() > height {
        image = image.resize(width, height, image::imageops::FilterType::Triangle);
    }
    let mut data = image.into_rgba8();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2); // gpui draws BGRA
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(data)])))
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
