use super::*;
use forge_desktop::artifacts::{self, Target};
use notify::Watcher;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Default)]
pub(super) enum Content {
    #[default]
    Empty,
    Loading,
    Image(Arc<RenderImage>),
    Text(SharedString),
    Web,
    External,
    Error(String),
}

pub(super) struct Preview {
    pub reference: Option<String>,
    pub title: String,
    pub content: Content,
    pub browser: Option<Entity<WebView>>,
    browser_task: Option<Task<()>>,
    pub covers: Vec<([f32; 4], f32)>,
    pub frame: ([f32; 4], f32),
    target: Option<Target>,
    request: uuid::Uuid,
    dirty: Arc<AtomicBool>,
    discovered: Arc<std::sync::Mutex<Option<PathBuf>>>,
    loading: Arc<AtomicBool>,
    shown_loading: bool,
    watch: Option<notify::RecommendedWatcher>,
    last_refresh: Instant,
    changes: Arc<std::sync::Mutex<Option<String>>>,
    pub last_change: Option<String>,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            reference: None,
            title: String::new(),
            content: Content::Empty,
            browser: None,
            browser_task: None,
            covers: vec![],
            frame: ([0.; 4], 0.),
            target: None,
            request: uuid::Uuid::new_v4(),
            dirty: Arc::new(AtomicBool::new(false)),
            discovered: Arc::new(std::sync::Mutex::new(None)),
            loading: Arc::new(AtomicBool::new(false)),
            shown_loading: false,
            watch: None,
            last_refresh: Instant::now(),
            changes: Default::default(),
            last_change: None,
        }
    }
}

impl Preview {
    fn watch_creation(&mut self, root: &Path) {
        let discovered = self.discovered.clone();
        let changes = self.changes.clone();
        let root = root.to_owned();
        let observed_root = root.clone();
        if let Ok(mut watcher) =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(event) = event
                    && matches!(
                        event.kind,
                        notify::EventKind::Create(_) | notify::EventKind::Modify(_)
                    )
                {
                    for path in event.paths {
                        if !visible(&observed_root, &path) {
                            continue;
                        }
                        *changes.lock().unwrap_or_else(PoisonError::into_inner) =
                            Some(activity::display_path(&observed_root, &path));
                        let name = path.to_string_lossy();
                        if forge_desktop::attachments::is_image(&name)
                            || [".html", ".htm"]
                                .iter()
                                .any(|e| name.to_ascii_lowercase().ends_with(e))
                        {
                            *discovered.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
                        }
                    }
                }
            })
            && watcher
                .watch(&root, notify::RecursiveMode::Recursive)
                .is_ok()
        {
            self.watch = Some(watcher);
        }
    }

    pub fn text(title: String, content: String) -> Self {
        Self {
            title,
            content: Content::Text(content.into()),
            ..Self::default()
        }
    }

    fn watch(&mut self, data: &Path) {
        let Some(target) = &self.target else {
            return;
        };
        let Some(root) = target.watch_root() else {
            return;
        };
        let changed = self.dirty.clone();
        let changes = self.changes.clone();
        let observed_root = root.to_owned();
        let browser_cache = data.join("PreviewBrowser");
        let filter = match target {
            Target::Image(p) | Target::Text(p) => Some(p.clone()),
            _ => None,
        };
        let relevant = move |p: &PathBuf| {
            !dunce::simplified(p).starts_with(dunce::simplified(&browser_cache))
                && filter.as_ref().is_none_or(|f| f == p)
                && !p.components().any(|c| {
                    matches!(
                        c.as_os_str().to_str(),
                        Some(".git" | "node_modules" | "target")
                    )
                })
        };
        if let Ok(mut watcher) =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(event) = event
                    && matches!(
                        event.kind,
                        notify::EventKind::Create(_)
                            | notify::EventKind::Modify(_)
                            | notify::EventKind::Remove(_)
                    )
                    && event.paths.iter().any(&relevant)
                {
                    changed.store(true, Ordering::Relaxed);
                    if let Some(path) = event
                        .paths
                        .iter()
                        .find(|p| relevant(p) && visible(&observed_root, p))
                    {
                        *changes.lock().unwrap_or_else(PoisonError::into_inner) =
                            Some(activity::display_path(&observed_root, path));
                    }
                }
            })
        {
            let mode = if matches!(target, Target::Web { .. }) {
                notify::RecursiveMode::Recursive
            } else {
                notify::RecursiveMode::NonRecursive
            };
            if watcher.watch(root, mode).is_ok() {
                self.watch = Some(watcher);
            }
        }
    }

    pub fn loading(&self) -> bool {
        self.loading.load(Ordering::Relaxed)
    }
}

/// WebView2 started when an agent turn starts (or a web-previewable file changes), so the first
/// preview reuses a running browser instead of a cold start (~1.6-2.2 s). Released when the turn
/// ends without a preview (~130 MiB across its processes) and warmed again by the next turn.
#[derive(Default)]
pub(super) enum Warmup {
    #[default]
    Idle,
    /// Owns the task, which is cancelled with the window.
    Starting {
        _task: Task<()>,
    },
    Ready(wry::WebView),
    Released,
    Done,
}

impl panes::ResultPane {
    pub(super) fn warm_browser(&mut self, window: &Window, cx: &mut Context<Self>) {
        let web = |file: &str| {
            Path::new(file)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(artifacts::is_web)
        };
        let working = self.activity.phase == activity::Phase::Working;
        if matches!(self.warmup, Warmup::Ready(_))
            && !working
            && !matches!(self.preview.content, Content::Web | Content::Loading)
            && let Warmup::Ready(warm) = std::mem::replace(&mut self.warmup, Warmup::Released)
        {
            // WebView2's synchronous teardown (8-27 ms) runs on the UI thread after this frame.
            cx.spawn(async move |_, _| drop(warm)).detach();
        }
        let file = self
            .activity
            .entries
            .iter()
            .any(|e| e.file.as_deref().is_some_and(web))
            || self.preview.last_change.as_deref().is_some_and(web);
        let wanted = match self.warmup {
            Warmup::Idle => working || file,
            Warmup::Released => working,
            _ => false,
        };
        if !wanted || self.preview.browser.is_some() || self.preview.browser_task.is_some() {
            return;
        }
        let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) else {
            self.warmup = Warmup::Done;
            return;
        };
        let parent = handle.as_raw();
        let data = self.data.clone();
        self.warmup = Warmup::Starting {
            _task: cx.spawn_in(window, async move |view, cx| {
                // SAFETY: the HWND belongs to this window, which owns this task and cancels it on close.
                let parent = unsafe { raw_window_handle::WindowHandle::borrow_raw(parent) };
                let mut context = wry::WebContext::new(Some(data.join("PreviewBrowser")));
                let result = wry::WebViewBuilder::new_with_web_context(&mut context)
                    .with_focused(false)
                    .with_visible(false)
                    .with_incognito(true)
                    .build_as_child_async(&parent)
                    .await;
                let _ = view.update(cx, |this, cx| {
                    this.warmup = match result {
                        Ok(warm) if this.preview.browser.is_none() => Warmup::Ready(warm),
                        _ => Warmup::Done,
                    };
                    cx.notify();
                });
            }),
        };
    }

    pub(super) fn prepare_browser(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.preview.browser.is_some()
            || self.preview.browser_task.is_some()
            || self.preview.loading()
            || matches!(self.warmup, Warmup::Starting { .. })
            || !matches!(self.preview.content, Content::Web)
        {
            return;
        }
        let Some(Target::Web { url, root }) = &self.preview.target else {
            return;
        };
        let parent = match raw_window_handle::HasWindowHandle::window_handle(window) {
            Ok(handle) => handle.as_raw(),
            Err(error) => {
                self.preview.content = Content::Error(tf!(
                    "Couldn't open the preview: {error}",
                    "Não foi possível abrir a prévia: {error}"
                ));
                return;
            }
        };
        let url = url.clone();
        let root = root.clone();
        let runtime = self.runtime.clone();
        let data = self.data.clone();
        let request = self.preview.request;
        let loading = self.preview.loading.clone();
        loading.store(true, Ordering::Relaxed);
        let environment = match &self.warmup {
            Warmup::Ready(warm) => Some(wry::WebViewExtWindows::environment(warm)),
            _ => None,
        };
        self.preview.browser_task = Some(cx.spawn_in(window, async move |view, cx| {
        // The task belongs to this window's Forge entity and is cancelled with the preview.
        // Await WebView2 outside a GPUI update: its synchronous builder pumps messages
        // while GPUI is already borrowed by render, causing reentrant entity updates.
        // SAFETY: the HWND belongs to this window, which owns this task and cancels it on close.
        let parent = unsafe { raw_window_handle::WindowHandle::borrow_raw(parent) };
        let mut context = wry::WebContext::new(Some(data.join("PreviewBrowser")));
        let mut builder = wry::WebViewBuilder::new_with_web_context(&mut context);
        if let Some(environment) = environment {
            builder = wry::WebViewBuilderExtWindows::with_environment(builder, environment);
        }
        let result = builder
            .with_url(&url)
            .with_focused(false)
            .with_visible(false)
            .with_incognito(true)
            .with_navigation_handler(|url| {
                url.starts_with("http://")
                    || url.starts_with("https://")
                    || url.starts_with("forge-preview://localhost/")
            })
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_on_page_load_handler(move |event, _| {
                loading.store(
                    matches!(event, wry::PageLoadEvent::Started),
                    Ordering::Relaxed,
                )
            })
            .with_asynchronous_custom_protocol(
                "forge-preview".into(),
                move |_, request, responder| {
                    #[cfg(test)]
                    eprintln!("preview request {}", request.uri());
                    let root = root.clone();
                    runtime.spawn_blocking(move || {
                        let result = root
                            .as_ref()
                            .ok_or_else(|| anyhow::anyhow!(tr!("No project", "Sem projeto")))
                            .and_then(|root| artifacts::resource(root, &request.uri().to_string()));
                        #[cfg(test)]
                        if let Err(e) = &result {
                            eprintln!("preview resource failed: {e}");
                        }
                        let (status, bytes, mime) = match result {
                            Ok((bytes, mime)) => (200, bytes, mime),
                            Err(_) => (
                                404,
                                tr!("File unavailable in this preview.", "Arquivo indisponível nesta prévia.").as_bytes().to_vec(),
                                "text/plain; charset=utf-8".into(),
                            ),
                        };
                        responder.respond(
                            wry::http::Response::builder()
                                .status(status)
                                .header("Content-Type", mime)
                                .header("Cache-Control", "no-store")
                                .header("X-Content-Type-Options", "nosniff")
                                .body(bytes)
                                .expect("fixed headers and a mime_guess type are valid"),
                        );
                    });
                },
            )
            .build_as_child_async(&parent).await;
        let _ = view.update_in(cx, |this, _, cx| {
            if this.preview.request != request {
                return;
            }
            this.preview.browser_task = None;
            this.warmup = Warmup::Done;
            match result {
                Ok(browser) => this.preview.browser = Some(cx.new(|_| WebView::new(browser))),
                Err(e) => {
                    this.preview.loading.store(false, Ordering::Relaxed);
                    this.preview.content = Content::Error(tf!(
                        "Couldn't open the web preview. Check that Microsoft Edge WebView2 is installed, or use Open outside Forge. {e}",
                        "Não foi possível abrir a prévia web. Confira a instalação do Microsoft Edge WebView2 ou use Abrir fora do Forge. {e}"
                    ));
                }
            }
            cx.notify();
        });
        }));
    }
}

/// Wry's native WebView2 child window, kept over the GPUI element that renders it.
pub(super) struct WebView {
    webview: wry::WebView,
    visible: bool,
    bounds: Bounds<Pixels>,
}

impl WebView {
    fn new(webview: wry::WebView) -> Self {
        let _ = webview.set_bounds(wry::Rect::default());
        Self {
            webview,
            visible: true,
            bounds: Bounds::default(),
        }
    }

    pub(super) fn show(&mut self) {
        let _ = self.webview.set_visible(true);
        self.visible = true;
    }

    pub(super) fn hide(&mut self) {
        let _ = self.webview.focus_parent();
        let _ = self.webview.set_visible(false);
        self.visible = false;
    }

    pub(super) fn visible(&self) -> bool {
        self.visible
    }

    pub(super) fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }
}

impl std::ops::Deref for WebView {
    type Target = wry::WebView;

    fn deref(&self) -> &wry::WebView {
        &self.webview
    }
}

impl Render for WebView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let blur = view.clone();
        canvas(
            move |bounds, _, cx| {
                view.update(cx, |this, _| {
                    this.bounds = bounds;
                    if this.visible {
                        let at = |v: Pixels| f64::from(f32::from(v));
                        let _ = this.webview.set_bounds(wry::Rect {
                            position: wry::dpi::LogicalPosition::new(
                                at(bounds.origin.x),
                                at(bounds.origin.y),
                            )
                            .into(),
                            size: wry::dpi::LogicalSize::new(
                                at(bounds.size.width),
                                at(bounds.size.height),
                            )
                            .into(),
                        });
                    }
                });
            },
            move |bounds, (), window, _| {
                // A click elsewhere in GPUI takes keyboard focus back from the page.
                window.on_mouse_event(move |event: &MouseDownEvent, _, _, cx| {
                    if !bounds.contains(&event.position) {
                        let _ = blur.read(cx).webview.focus_parent();
                    }
                });
            },
        )
        .size_full()
    }
}

// Wry is a native child window. Clip it to the visible portions of its GPUI
// pane so floating panels above it keep their pixels and mouse input.
#[cfg(windows)]
pub(super) fn clip_browser(
    browser: &WebView,
    frame: ([f32; 4], f32),
    covers: &[([f32; 4], f32)],
    scale: f32,
) {
    use windows::Win32::{Foundation::HWND, Graphics::Gdi::*};
    use wry::WebViewExtWindows;
    let bounds = browser.bounds();
    let x = f32::from(bounds.origin.x);
    let y = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    #[allow(clippy::cast_possible_truncation)] // `as` saturates; pixels fit in i32.
    let px = |v: f32| v as i32;
    let shape = |([cx, cy, cw, ch], radius): ([f32; 4], f32)| {
        let (l, t) = (
            px(((cx - x) * scale).floor()),
            px(((cy - y) * scale).floor()),
        );
        let (r, b) = (
            px(((cx + cw - x) * scale).ceil()),
            px(((cy + ch - y) * scale).ceil()),
        );
        let d = px((2. * radius * scale).ceil());
        // SAFETY: GDI region constructors take plain integers; callers delete or hand off the result.
        unsafe {
            if radius > 0. {
                CreateRoundRectRgn(l, t, r, b, d, d)
            } else {
                CreateRectRgn(l, t, r, b)
            }
        }
    };
    // SAFETY: the controller is live for `browser`; its parent is Wry's owned child, never the
    // GPUI root HWND. SetWindowRgn takes ownership of `region` on success; others are deleted here.
    unsafe {
        let mut child = HWND::default();
        if browser.controller().ParentWindow(&raw mut child).is_err() || child.0.is_null() {
            return;
        }
        let region = CreateRectRgn(0, 0, px((w * scale).ceil()), px((h * scale).ceil()));
        let outline = shape(frame);
        CombineRgn(Some(region), Some(region), Some(outline), RGN_AND);
        let _ = DeleteObject(outline.into());
        for cover in covers {
            let cut = shape(*cover);
            CombineRgn(Some(region), Some(region), Some(cut), RGN_DIFF);
            let _ = DeleteObject(cut.into());
        }
        if SetWindowRgn(child, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

impl panes::ResultPane {
    pub(super) fn open_reference(&mut self, reference: &str, cx: &mut Context<Self>) {
        self.preview = Preview {
            reference: Some(reference.to_owned()),
            title: if reference.starts_with("data:") {
                tr!("Image from the conversation", "Imagem da conversa").into()
            } else {
                Path::new(reference)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            },
            content: Content::Loading,
            changes: self.preview.changes.clone(),
            last_change: self.preview.last_change.clone(),
            ..Preview::default()
        };
        self.reload_preview(cx);
        self.request_show(cx);
    }

    pub(super) fn reload_preview(&mut self, cx: &mut Context<Self>) {
        let Some(reference) = self.preview.reference.clone() else {
            return;
        };
        let root = self
            .work
            .as_ref()
            .map_or_default(|w| PathBuf::from(&w.root));
        self.preview.last_refresh = Instant::now();
        self.preview.browser_task = None;
        self.preview.loading.store(true, Ordering::Relaxed);
        let request = uuid::Uuid::new_v4();
        self.preview.request = request;
        // Decoded here rather than by gpui's asset cache, which would keep every
        // previewed image for the whole session.
        let renderer = cx.svg_renderer();
        let load = cx.background_executor().spawn(async move {
            if reference.starts_with("data:") {
                let image = media::embedded_image(&reference)?.to_image_data(renderer)?;
                return Ok((None, Content::Image(image)));
            }
            let target = Target::resolve(&root, &reference)?;
            let content = match &target {
                Target::Image(path) => {
                    anyhow::ensure!(
                        path.metadata()?.len() <= 64 * 1024 * 1024,
                        tr!(
                            "Image is too large to preview.",
                            "Imagem grande demais para a prévia."
                        )
                    );
                    let bytes = std::fs::read(path)?;
                    let mime = image::guess_format(&bytes)?.to_mime_type();
                    let format = ImageFormat::from_mime_type(mime).ok_or_else(|| {
                        anyhow::anyhow!(tr!(
                            "Unsupported image format",
                            "Formato de imagem não suportado"
                        ))
                    })?;
                    Content::Image(Image::from_bytes(format, bytes).to_image_data(renderer)?)
                }
                Target::Text(path) => Content::Text(artifacts::read_text(path)?.into()),
                Target::Web { .. } => Content::Web,
                Target::External(_) => Content::External,
            };
            Ok::<_, anyhow::Error>((Some(target), content))
        });
        cx.spawn(async move |view, cx| {
            let result = load.await;
            let _ = view.update(cx, |this, cx| {
                if this.preview.request != request {
                    return;
                }
                this.preview.loading.store(false, Ordering::Relaxed);
                match result {
                    Ok((target, content)) => {
                        if this.preview.target != target {
                            this.preview.browser = None;
                            this.preview.watch = None;
                            this.preview.target = target;
                            this.preview.watch(&this.data);
                        } else if let Some(browser) = &this.preview.browser
                            && let Err(e) = browser.read(cx).reload()
                        {
                            this.preview.content = Content::Error(tf!(
                                "Couldn't refresh the preview: {e}",
                                "Não foi possível atualizar a prévia: {e}"
                            ));
                            cx.notify();
                            return;
                        }
                        this.preview.content = content;
                    }
                    Err(e) => {
                        this.preview.browser = None;
                        this.preview.content = Content::Error(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn follow_preview(&mut self, cx: &mut Context<Self>) {
        let change = self
            .preview
            .changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(change) = change {
            self.preview.last_change = Some(change);
            cx.notify();
        }
        if self.preview.reference.is_none() {
            if self.preview.watch.is_none()
                && let Some(work) = &self.work
            {
                self.preview.watch_creation(Path::new(&work.root));
            }
            let discovered = self
                .preview
                .discovered
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(path) = discovered
                && path.is_file()
            {
                self.open_reference(&path.to_string_lossy(), cx);
            }
        }
        let loading = self.preview.loading();
        if loading != self.preview.shown_loading {
            self.preview.shown_loading = loading;
            cx.notify();
        }
        let seen = self
            .preview_delivery
            .as_ref()
            .map(|(id, r)| (id.as_str(), *r));
        let delivery = self.work.as_ref().and_then(|w| {
            let d = w
                .delivery
                .as_ref()
                .filter(|_| seen != Some((w.id.as_str(), w.revision)))?;
            Some(((w.id.clone(), w.revision), d.artifacts.clone()))
        });
        if let Some((key, artifacts)) = delivery {
            self.preview_delivery = Some(key);
            if let Some(first) = artifacts.first()
                && self
                    .preview
                    .reference
                    .as_ref()
                    .is_none_or(|r| !artifacts.contains(r))
            {
                self.open_reference(first, cx);
            }
        }
        if self.preview.last_refresh.elapsed() >= Duration::from_millis(600)
            && self.preview.dirty.swap(false, Ordering::Relaxed)
        {
            self.reload_preview(cx);
        }
    }
}

/// A supported file inside `root`, outside hidden, dependency and build folders.
fn visible(root: &Path, path: &Path) -> bool {
    let hidden = |s: &str| s.starts_with('.') || matches!(s, "node_modules" | "target");
    path.strip_prefix(root).is_ok_and(|relative| {
        !relative
            .components()
            .any(|c| c.as_os_str().to_str().is_some_and(hidden))
    }) && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "html"
                | "htm"
                | "css"
                | "js"
                | "jsx"
                | "ts"
                | "tsx"
                | "json"
                | "svg"
                | "png"
                | "jpg"
                | "jpeg"
                | "webp"
                | "gif"
                | "bmp"
                | "md"
                | "txt"
        )
    })
}
