//! Device-local pane geometry. Themes never modify this state.
use super::*;
use gpui_kit::component::{
    Icon, IconName, Sizable,
    menu::{PopupMenu, PopupMenuItem},
    popover::Popover,
};
use gpui_kit::prelude::FluentBuilder;
use serde::{Deserialize, Serialize};
use std::{cell::Cell, rc::Rc};

pub fn pane_name(pane: usize) -> &'static str {
    match pane {
        0 => tr!("Conversation", "Conversa"),
        1 => tr!("Result", "Resultado"),
        2 => tr!("Creations", "Conversas"),
        _ => tr!("Agreement", "O combinado"),
    }
}
const ICONS: [IconName; 4] = [
    IconName::FileText,
    IconName::Eye,
    IconName::LayoutDashboard,
    IconName::Check,
];
pub(super) fn browser_overlay(owner: WeakEntity<Forge>) -> AnyElement {
    gpui_kit::canvas(
        |bounds, _, _| bounds,
        move |_, bounds, window, cx| {
            #[cfg(windows)]
            let _ = owner.update(cx, |this, cx| {
                let result = this.result();
                let preview = &result.read(cx).preview;
                if let Some(browser) = &preview.browser {
                    let mut covers = preview.covers.clone();
                    covers.push((
                        [
                            bounds.origin.x.into(),
                            bounds.origin.y.into(),
                            bounds.size.width.into(),
                            bounds.size.height.into(),
                        ],
                        8.,
                    ));
                    preview::clip_browser(
                        browser.read(cx),
                        preview.frame,
                        &covers,
                        window.scale_factor(),
                    );
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

pub fn icon(id: impl Into<ElementId>, name: IconName, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    let glyph = match &name {
        IconName::FileText => Some(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M21 11.5a8.3 8.3 0 0 1-8.6 8.1 10 10 0 0 1-4-.8L3 21l1.5-5A8 8 0 0 1 3 11.5a9 9 0 0 1 18 0Z"/><path d="M8 11h.01M12 11h.01M16 11h.01"/></svg>"#.as_slice()),
        IconName::Eye => Some(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="4"/><circle cx="8" cy="8" r="1.5"/><path d="m3 17 5-5 4 4 4-6 5 7"/></svg>"#.as_slice()),
        IconName::LayoutDashboard => Some(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h10"/></svg>"#.as_slice()),
        _ => None,
    };
    let mut glyph_view = Icon::new(name).with_size(px(20.));
    if let Some(bytes) = glyph {
        glyph_view = glyph_view.data(bytes);
    }
    Button::new(id)
        .ghost()
        .with_size(px(34.))
        .rounded(px(10.))
        .icon(glyph_view)
        .accessibility_label(label.clone())
        .tooltip(label)
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pane {
    pub rect: [f32; 4],
    pub hidden: bool,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default)]
    version: u8,
    pub panes: [Pane; 4],
    pub order: Vec<usize>,
    pub maximized: Option<usize>,
}
impl Default for Layout {
    fn default() -> Self {
        Self {
            version: 2,
            panes: [
                Pane {
                    rect: [0., 0., 0.40, 1.],
                    hidden: false,
                },
                Pane {
                    rect: [0.414, 0., 0.586, 1.],
                    hidden: false,
                },
                Pane {
                    rect: [0., 0., 0.28, 1.],
                    hidden: true,
                },
                Pane {
                    rect: [0.66, 0.08, 0.34, 0.8],
                    hidden: true,
                },
            ],
            order: vec![1, 0, 2, 3],
            maximized: None,
        }
    }
}
impl Layout {
    pub fn load(path: &Path) -> Self {
        let mut value: Self = std::fs::read(path)
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        if value.version < 2 {
            return Self::default();
        }
        let mut sorted = value.order.clone();
        sorted.sort_unstable();
        if sorted != [0, 1, 2, 3] {
            value.order = vec![0, 1, 2, 3];
        }
        for (i, pane) in value.panes.iter_mut().enumerate() {
            if pane
                .rect
                .iter()
                .any(|v| !v.is_finite() || *v < 0. || *v > 1.)
                || pane.rect[2] == 0.
                || pane.rect[3] == 0.
            {
                *pane = Self::default().panes[i];
            }
        }
        if value
            .maximized
            .is_some_and(|i| i >= 4 || value.panes[i].hidden)
        {
            value.maximized = None;
        }
        if value.panes.iter().all(|p| p.hidden) {
            value.panes[0].hidden = false;
        }
        value
    }
    pub fn raise(&mut self, pane: usize) {
        self.panes[pane].hidden = false;
        self.order.retain(|i| *i != pane);
        self.order.push(pane);
    }
    pub fn visible(&self, pane: usize, width: f32) -> bool {
        let active = self.maximized.or_else(|| {
            self.order
                .iter()
                .rev()
                .copied()
                .find(|i| !self.panes[*i].hidden)
        });
        !self.panes[pane].hidden
            && ((width >= 800. && self.maximized.is_none()) || active == Some(pane))
    }
    pub fn toggle(&mut self, pane: usize, width: f32) {
        if self.visible(pane, width) {
            self.panes[pane].hidden = true;
            if self.maximized == Some(pane) {
                self.maximized = None;
            }
        } else {
            self.maximized = None;
            self.raise(pane);
        }
    }
    pub fn bounds(&self, pane: usize, width: f32, height: f32) -> [f32; 4] {
        if self.maximized == Some(pane) || width < 800. {
            return [0., 0., width, height];
        }
        let area = width;
        let [x, y, w, h] = self.panes[pane].rect;
        let w = (w * area).clamp(300_f32.min(area * 0.38), area);
        let h = (h * height).clamp(300_f32.min(height), height);
        [
            (x * area).clamp(0., area - w),
            (y * height).clamp(0., height - h),
            w,
            h,
        ]
    }
}
fn resize_handles(w: f32, h: f32) -> [([i8; 2], [f32; 4]); 8] {
    let edge = 6.;
    let corner = 22.;
    [
        ([-1, 0], [0., corner, edge, h - 2. * corner]),
        ([1, 0], [w - edge, corner, edge, h - 2. * corner]),
        ([0, -1], [corner, 0., w - 2. * corner, edge]),
        ([0, 1], [corner, h - edge, w - 2. * corner, edge]),
        ([-1, -1], [0., 0., corner, corner]),
        ([1, -1], [w - corner, 0., corner, corner]),
        ([-1, 1], [0., h - corner, corner, corner]),
        ([1, 1], [w - corner, h - corner, corner, corner]),
    ]
}
#[derive(Clone)]
struct PanelDrag {
    pane: usize,
    resize: [i8; 2],
    bounds: [f32; 4],
    start: Rc<Cell<Point<Pixels>>>,
}
struct DragGhost;
impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
impl Forge {
    fn move_pane(&mut self, drag: &PanelDrag, position: Point<Pixels>, width: f32, height: f32) {
        let delta = position - drag.start.get();
        let mut rect = drag.bounds;
        let [dx, dy] = [f32::from(delta.x), f32::from(delta.y)];
        let min_w = 300_f32.min(width * 0.38);
        let min_h = 300_f32.min(height);
        if drag.resize == [0, 0] {
            rect[0] = (rect[0] + dx).clamp(0., width - rect[2]);
            rect[1] = (rect[1] + dy).clamp(0., height - rect[3]);
        } else {
            for (axis, change, limit, minimum) in [(0, dx, width, min_w), (1, dy, height, min_h)] {
                if drag.resize[axis] < 0 {
                    let end = rect[axis] + rect[axis + 2];
                    rect[axis] = (rect[axis] + change).clamp(0., end - minimum);
                    rect[axis + 2] = end - rect[axis];
                } else if drag.resize[axis] > 0 {
                    rect[axis + 2] = (rect[axis + 2] + change).clamp(minimum, limit - rect[axis]);
                }
            }
        }
        self.layout.panes[drag.pane].rect = [
            rect[0] / width,
            rect[1] / height,
            rect[2] / width,
            rect[3] / height,
        ];
    }
    fn reset_layout(&mut self, cx: &mut Context<Self>) {
        self.layout = Layout::default();
        self.save_layout();
        cx.notify();
    }
    pub(super) fn save_appearance(&mut self) {
        if let Err(e) = std::fs::write(
            self.data.join("preferences.json"),
            self.appearance.to_string(),
        ) {
            self.error = Some(tf!("Appearance not saved: {e}", "Aparência não salva: {e}"));
        }
    }
    pub(super) fn choose_style(&mut self, style: appearance::Style, cx: &mut Context<Self>) {
        self.appearance["style"] = serde_json::json!(style.id());
        appearance::apply(&self.appearance, cx);
        self.save_appearance();
        cx.notify();
    }
    pub(super) fn choose_language(
        &mut self,
        lang: forge_desktop::i18n::Lang,
        cx: &mut Context<Self>,
    ) {
        forge_desktop::i18n::set(lang);
        self.appearance["language"] = serde_json::json!(lang.id());
        self.save_appearance();
        cx.notify();
    }
    pub(super) fn save_layout(&mut self) {
        let result = (|| -> Result<()> {
            std::fs::write(
                self.data.join("layout.json"),
                serde_json::to_vec(&self.layout)?,
            )?;
            Ok(())
        })();
        if let Err(e) = result {
            self.error = Some(tf!("Position not saved: {e}", "Posição não salva: {e}"));
        }
    }
    pub(super) fn show_pane(&mut self, pane: usize, cx: &mut Context<Self>) {
        self.layout.maximized = None;
        self.layout.raise(pane);
        self.save_layout();
        cx.notify();
    }
    pub(super) fn render_workspace(
        &mut self,
        contents: [AnyElement; 4],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let result = self.result();
        let preview = &result.read(cx).preview;
        let browser = preview.browser.clone();
        let reference = preview.reference.clone();
        let preview_title = preview.title.clone();
        let preview_loading = preview.loading();
        let style = appearance::Style::read(&self.appearance);
        let dark = appearance::is_dark(&self.appearance, cx);
        let screen = window.viewport_size();
        let scale = (f32::from(screen.width) / 1700.).clamp(1., 1.35);
        let frame_w = (f32::from(screen.width) - 40. * scale).max(320.);
        let frame_h = (f32::from(screen.height) - 40. * scale).max(360.);
        let frame_x = (f32::from(screen.width) - frame_w) / 2.;
        let frame_y = (f32::from(screen.height) - frame_h) / 2.;
        let origin_x = frame_x + 94. * scale;
        let origin_y = frame_y + 76. * scale;
        let width = (frame_w - 114. * scale).max(1.);
        let height = (frame_h - 98. * scale).max(1.);
        if let Some(browser) = &browser {
            let visible = self.layout.visible(1, width);
            browser.update(cx, |view, _| {
                if visible && !view.visible() {
                    view.show();
                }
                if !visible && view.visible() {
                    view.hide();
                }
                // Newly constructed Wry views start hidden until their first layout.
                if visible {
                    let _ = view.set_visible(true);
                }
            });
        }
        let canvas = style.canvas(dark);
        let foreground = cx.theme().foreground;
        let edge = if dark {
            style.chrome()
        } else {
            rgb(0x2e5051).into()
        };
        let solid = self.appearance["solid"] == true || self.appearance["contrast"] == true;
        // Glass follows luminosity: dark tints under light text, pale tints
        // under dark text. A dark tint on a light canvas reads as murky gray.
        let (highlight, base): (Hsla, Hsla) = match (style == appearance::Style::Obsidian, dark) {
            (true, true) => (rgb(0x433a30).into(), canvas),
            (false, true) => (rgb(0x163b40).into(), canvas),
            (true, false) => (rgb(0xfbf8f2).into(), rgb(0xebe7df).into()),
            (false, false) => (rgb(0xf4f8f3).into(), rgb(0xdfeae5).into()),
        };
        let glass = if solid {
            linear_gradient(
                135.,
                linear_color_stop(base, 0.),
                linear_color_stop(base, 1.),
            )
        } else if dark {
            linear_gradient(
                135.,
                linear_color_stop(highlight.opacity(0.66), 0.),
                linear_color_stop(base.opacity(0.82), 1.),
            )
        } else {
            linear_gradient(
                135.,
                linear_color_stop(highlight.opacity(0.9), 0.),
                linear_color_stop(base.opacity(0.84), 1.),
            )
        };
        let active = self.layout.maximized.or_else(|| {
            self.layout
                .order
                .iter()
                .rev()
                .copied()
                .find(|i| !self.layout.panes[*i].hidden)
        });
        let mut stage = div()
            .id("workspace")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(canvas)
            .text_size(px(18. * scale))
            .font_family(cx.theme().font_family.clone())
            .text_color(foreground)
            .child(
                img(self.materials[style.material()].clone())
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .opacity(if dark { 0.58 } else { 0.35 }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(frame_x))
                    .top(px(frame_y))
                    .w(px(frame_w))
                    .h(px(frame_h))
                    .rounded(px(20. * scale))
                    .border_1()
                    .border_color(edge.opacity(0.36))
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(edge.opacity(0.08), 0.),
                        linear_color_stop(canvas.opacity(0.25), 1.),
                    ))
                    .shadow(vec![BoxShadow {
                        inset: false,
                        color: rgb(0x000000).opacity(0.45).into(),
                        offset: point(px(0.), px(18.)),
                        blur_radius: px(70.),
                        spread_radius: px(0.),
                    }]),
            )
            .child(
                div()
                    .absolute()
                    .top(px(frame_y + 25. * scale))
                    .left(px(frame_x + 34. * scale))
                    .text_base()
                    .font_family(style.title_font())
                    .text_color(rgb(if dark { 0xeeeae2 } else { 0x252525 }))
                    .child("F O R G E"),
            )
            .child(
                div()
                    .absolute()
                    .top(px(frame_y + 25. * scale))
                    .left(px(frame_x + 220. * scale))
                    .w(px((frame_w - 440. * scale).max(0.)))
                    .overflow_hidden()
                    .text_base()
                    .text_color(rgb(if dark { 0xc6c6bc } else { 0x454a45 }))
                    .child(
                        self.work
                            .as_ref()
                            .map(|w| {
                                if w.objective.is_empty() {
                                    tr!("New creation", "Nova criação").into()
                                } else {
                                    w.objective.chars().take(60).collect::<String>()
                                }
                            })
                            .unwrap_or_default(),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .right(px(frame_x + 22. * scale))
                    .top(px(frame_y + 16. * scale))
                    .debug_selector(|| "reset-layout".into())
                    .child(
                        Button::new("reset-layout")
                            .ghost()
                            .text_color(rgb(if dark { 0xeeeae2 } else { 0x252525 }))
                            .label(tr!("Reset layout", "Restaurar layout"))
                            .on_click(cx.listener(|this, _, _, cx| this.reset_layout(cx))),
                    ),
            )
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<PanelDrag>, _, cx| {
                    this.layout_dragging = true;
                    this.move_pane(event.drag(cx), event.event.position, width, height);
                    cx.notify();
                }),
            );
        let drag_owner = cx.entity().downgrade();
        stage = stage.child(
            gpui_kit::canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let owner = drag_owner.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            let _ = owner.update(cx, |this, cx| {
                                if this.layout_dragging {
                                    this.layout_dragging = false;
                                    this.save_layout();
                                    cx.notify();
                                }
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_full(),
        );
        let mut contents = contents.map(Some);
        for pane in self.layout.order.clone() {
            if !self.layout.visible(pane, width) {
                continue;
            }
            let rect = self.layout.bounds(pane, width, height);
            let drag = PanelDrag {
                pane,
                resize: [0, 0],
                bounds: rect,
                start: self.drag_start.clone(),
            };
            let paper = style == appearance::Style::Painting && pane != 1;
            let ink = if paper || !dark {
                foreground
            } else {
                rgb(0xe8ede6).into()
            };
            let mut header = div()
                .id(("pane-header", pane))
                .debug_selector(move || format!("pane-header-{pane}"))
                .relative()
                .flex()
                .items_center()
                .gap_1()
                .px_3()
                .h(px(52. * scale))
                .bg(cx.theme().background.opacity(0.0))
                .flex_shrink_0()
                .child(div().absolute().left(relative(0.5)).top(px(8.))
                    .child(Icon::new(IconName::Minus).with_size(px(14.)).text_color(ink.opacity(0.65))
                        .data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><circle cx="7" cy="5" r="1.5"/><circle cx="17" cy="5" r="1.5"/><circle cx="7" cy="12" r="1.5"/><circle cx="17" cy="12" r="1.5"/><circle cx="7" cy="19" r="1.5"/><circle cx="17" cy="19" r="1.5"/></svg>"#)))
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .font_family(style.title_font())
                        .text_color(ink)
                        .overflow_hidden()
                        .child(if pane == 1 && reference.is_some() {
                            tf!("Result · {}", "Resultado · {}", preview_title)
                        } else { pane_name(pane).to_owned() }),
                );
            if pane == 1
                && let Some(reference) = reference.clone()
            {
                let root = self
                    .work
                    .as_ref()
                    .map(|w| PathBuf::from(&w.root))
                    .unwrap_or_default();
                header = header
                    .when(preview_loading, |bar| {
                        bar.child(
                            div()
                                .text_xs()
                                .text_color(ink.opacity(0.7))
                                .child(tr!("Updating…", "Atualizando…")),
                        )
                    })
                    .child(
                        icon(
                            "refresh-preview",
                            IconName::Redo,
                            tr!(
                                "Auto-refresh is on · Refresh now",
                                "Atualização automática ativa · Atualizar agora"
                            ),
                        )
                        .text_color(ink)
                        .on_click(cx.listener(|this, _, _, cx| this.reload_preview(cx))),
                    )
                    .when(!reference.starts_with("data:"), |bar| {
                        bar.child(
                            icon(
                                "open-preview",
                                IconName::ExternalLink,
                                tr!("Open outside Forge", "Abrir fora do Forge"),
                            )
                            .text_color(ink)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Err(e) = open_artifact(&root, &reference) {
                                        this.error = Some(e.to_string());
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                    });
            }
            if width >= 800. && self.layout.maximized.is_none() {
                header = header
                    .cursor(CursorStyle::OpenHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, _| {
                            this.drag_start.set(event.position)
                        }),
                    )
                    .on_drag(drag.clone(), |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| DragGhost)
                    });
            }
            {
                header = header.child(
                    div()
                        .debug_selector(move || format!("maximize-{pane}"))
                        .child(
                            icon(
                                ("maximize", pane),
                                if self.layout.maximized == Some(pane) {
                                    IconName::Minimize
                                } else {
                                    IconName::Maximize
                                },
                                tr!("Expand or restore panel", "Ampliar ou restaurar painel"),
                            )
                            .text_color(ink)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.layout.maximized = if this.layout.maximized == Some(pane) {
                                        None
                                    } else {
                                        Some(pane)
                                    };
                                    this.save_layout();
                                    cx.notify();
                                },
                            )),
                        ),
                );
            }
            header = header.child(
                icon(
                    ("minimize", pane),
                    IconName::Minus,
                    tr!("Collapse panel", "Recolher painel"),
                )
                .text_color(ink)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.layout.panes[pane].hidden = true;
                    if this.layout.maximized == Some(pane) {
                        this.layout.maximized = None;
                    }
                    this.save_layout();
                    cx.notify();
                })),
            );
            let mut panel = div()
                .id(("pane", pane))
                .debug_selector(move || format!("pane-{pane}"))
                .occlude()
                .absolute()
                .left(px(rect[0] + origin_x))
                .top(px(rect[1] + origin_y))
                .w(px(rect[2]))
                .h(px(rect[3]))
                .rounded(px(18. * scale))
                .border_1()
                .border_color(if active == Some(pane) {
                    edge.opacity(0.5)
                } else {
                    edge.opacity(0.27)
                })
                .shadow(vec![BoxShadow {
                    inset: false,
                    color: rgb(0x000000).opacity(0.30).into(),
                    offset: point(px(0.), px(12.)),
                    blur_radius: px(36.),
                    spread_radius: px(0.),
                }])
                .bg(if paper {
                    linear_gradient(
                        135.,
                        linear_color_stop(rgb(0xf9f0e1), 0.),
                        linear_color_stop(rgb(0xece0cc), 1.),
                    )
                } else {
                    glass
                })
                .text_color(ink)
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.layout.raise(pane);
                        cx.notify();
                    }),
                )
                .child(header)
                .child(contents[pane].take().expect("each pane is drawn once"));
            if width >= 800. && self.layout.maximized.is_none() {
                for (index, (direction, [x, y, w, h])) in
                    resize_handles(rect[2], rect[3]).into_iter().enumerate()
                {
                    let resize = PanelDrag {
                        resize: direction,
                        ..drag.clone()
                    };
                    let cursor = match direction {
                        [0, _] => CursorStyle::ResizeUpDown,
                        [_, 0] => CursorStyle::ResizeLeftRight,
                        [-1, -1] | [1, 1] => CursorStyle::ResizeUpLeftDownRight,
                        _ => CursorStyle::ResizeUpRightDownLeft,
                    };
                    panel = panel.child(
                        div()
                            .id((SharedString::from(format!("resize-{pane}")), index))
                            .debug_selector(move || format!("resize-{pane}-{index}"))
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .w(px(w))
                            .h(px(h))
                            .cursor(cursor)
                            .when(index == 7, |handle| {
                                handle.child(
                                    div()
                                        .absolute()
                                        .right(px(5.))
                                        .bottom(px(5.))
                                        .child(Icon::new(IconName::Minus).with_size(px(12.))
                                            .text_color(ink.opacity(0.8))
                                            .data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M2 10 10 2M6 10 10 6"/></svg>"#)),
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                                    this.drag_start.set(event.position);
                                    this.layout.raise(pane);
                                }),
                            )
                            .on_drag(resize, |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.new(|_| DragGhost)
                            }),
                    );
                }
            }
            stage = stage.child(panel);
        }
        #[cfg(windows)]
        if let Some(browser) = &browser {
            let browser = browser.clone();
            let covers = self
                .layout
                .order
                .iter()
                .skip_while(|i| **i != 1)
                .skip(1)
                .filter(|i| self.layout.visible(**i, width))
                .map(|i| {
                    let [x, y, w, h] = self.layout.bounds(*i, width, height);
                    ([origin_x + x, origin_y + y, w, h], 18. * scale)
                })
                .collect::<Vec<_>>();
            let [x, y, w, h] = self.layout.bounds(1, width, height);
            let inset = if width >= 800. && self.layout.maximized.is_none() {
                6.
            } else {
                1.
            };
            let frame = (
                [
                    origin_x + x + inset,
                    origin_y + y + inset,
                    w - 2. * inset,
                    h - 2. * inset,
                ],
                18. * scale,
            );
            result.update(cx, |view, _| {
                view.preview.frame = frame;
                view.preview.covers.clone_from(&covers);
            });
            stage = stage.child(
                gpui_kit::canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        preview::clip_browser(
                            browser.read(cx),
                            frame,
                            &covers,
                            window.scale_factor(),
                        );
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        let needs_attention = !self.permission.is_empty()
            || !self.question.is_empty()
            || self.login.is_some()
            || self.error.is_some();
        let mut rail = div()
            .id("panel-rail")
            .absolute()
            .left(px(frame_x + 18. * scale))
            .top(px(origin_y))
            .h(px(height))
            .w(px(58. * scale))
            .rounded(px(16.))
            .border_1()
            .border_color(edge.opacity(0.30))
            .bg(glass)
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .py_3()
            .occlude();
        for pane in [2, 0, 1, 3] {
            let label = if pane == 0 && needs_attention {
                tr!(
                    "Conversation — needs your attention",
                    "Conversa — precisa da sua atenção"
                )
            } else {
                pane_name(pane)
            };
            let button = icon(("reopen", pane), ICONS[pane].clone(), label)
                .with_size(px(42. * scale))
                .text_color(edge)
                .selected(self.layout.visible(pane, width))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.layout.toggle(pane, width);
                    this.save_layout();
                    cx.notify();
                }));
            let mut wrapper = div()
                .debug_selector(move || format!("rail-{pane}"))
                .relative()
                .child(button);
            if pane == 0 && needs_attention {
                wrapper = wrapper.child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .size(px(6.))
                        .rounded_full()
                        .bg(cx.theme().primary),
                );
            }
            rail = rail.child(wrapper);
            if pane == 2 {
                rail = rail.child(
                    icon(
                        "new-from-rail",
                        IconName::Plus,
                        tr!("New conversation", "Nova conversa"),
                    )
                    .with_size(px(42. * scale))
                    .text_color(edge)
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.create(None, window, cx))),
                );
            }
        }
        let project = self.work.as_ref().map(|w| w.root.clone());
        rail = rail
            .child(
                icon(
                    "files-from-rail",
                    IconName::Folder,
                    tr!("Project files", "Arquivos do projeto"),
                )
                .with_size(px(42. * scale))
                .text_color(edge)
                .disabled(project.is_none())
                .on_click(move |_, _, _| {
                    if let Some(path) = &project {
                        let _ = open::that_detached(dunce::simplified(Path::new(path)));
                    }
                }),
            )
            .child(div().flex_1());
        let owner = cx.entity().downgrade();
        let preferences = self.appearance.clone();
        let menu_state =
            window.use_keyed_state("appearance-menu", cx, |_, _| None::<Entity<PopupMenu>>);
        let reset_menu = menu_state.clone();
        rail = rail.child(
            Popover::new("appearance-popover")
                .appearance(false)
                .anchor(Anchor::BottomLeft)
                .on_open_change(move |open, _, cx| {
                    if !open {
                        reset_menu.update(cx, |menu, _| *menu = None);
                    }
                })
                .trigger(
                    icon(
                        "visual-style",
                        IconName::Settings,
                        tf!("Appearance — {}", "Aparência — {}", style.name()),
                    )
                    .with_size(px(42. * scale))
                    .text_color(edge),
                )
                .content(move |_, window, cx| {
                    let menu = menu_state.read(cx).clone().unwrap_or_else(|| {
                        let owner = owner.clone();
                        let preferences = preferences.clone();
                        let menu = PopupMenu::build(window, cx, move |mut menu, _, _| {
                            menu = menu.label(tr!("Theme", "Tema"));
                            for choice in appearance::Style::ALL {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(choice.name())
                                        .checked(choice == style)
                                        .on_click(move |_, _, cx| {
                                            let _ = owner.update(cx, |this, cx| {
                                                this.choose_style(choice, cx)
                                            });
                                        }),
                                );
                            }
                            menu = menu.separator().label(tr!("Brightness", "Luminosidade"));
                            for (id, label) in [
                                ("light", tr!("Light", "Claro")),
                                ("dark", tr!("Dark", "Escuro")),
                                ("system", tr!("System", "Sistema")),
                            ] {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(label)
                                        .checked(
                                            preferences["theme"].as_str().unwrap_or("system") == id,
                                        )
                                        .on_click(move |_, _, cx| {
                                            let _ = owner.update(cx, |this, cx| {
                                                this.appearance["theme"] = serde_json::json!(id);
                                                appearance::apply(&this.appearance, cx);
                                                this.save_appearance();
                                                cx.notify();
                                            });
                                        }),
                                );
                            }
                            menu = menu.separator();
                            for (id, label) in [
                                ("solid", tr!("Solid surfaces", "Superfícies opacas")),
                                ("contrast", tr!("High contrast", "Alto contraste")),
                            ] {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(label)
                                        .checked(preferences[id] == true)
                                        .on_click(move |_, _, cx| {
                                            let _ = owner.update(cx, |this, cx| {
                                                this.appearance[id] =
                                                    serde_json::json!(this.appearance[id] != true);
                                                appearance::apply(&this.appearance, cx);
                                                this.save_appearance();
                                                cx.notify();
                                            });
                                        }),
                                );
                            }
                            menu = menu
                                .separator()
                                .label(forge_desktop::tr!("Language", "Idioma"));
                            let current = forge_desktop::i18n::lang();
                            for choice in forge_desktop::i18n::Lang::ALL {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(choice.name())
                                        .checked(choice == current)
                                        .on_click(move |_, _, cx| {
                                            let _ = owner.update(cx, |this, cx| {
                                                this.choose_language(choice, cx)
                                            });
                                        }),
                                );
                            }
                            let owner = owner.clone();
                            menu.separator().item(
                                PopupMenuItem::new(tr!("Reset layout", "Restaurar layout"))
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |this, cx| {
                                            this.reset_layout(cx);
                                        });
                                    }),
                            )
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
                        .child(menu)
                        .child(browser_overlay(owner.clone()))
                }),
        );
        stage.child(rail).into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn saved_geometry_is_clamped_to_smaller_screen_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        let mut layout = Layout::default();
        layout.panes[1] = Pane {
            rect: [0.9, 0.9, 0.8, 0.8],
            hidden: false,
        };
        layout.raise(1);
        std::fs::write(&path, serde_json::to_vec(&layout).unwrap()).unwrap();
        let loaded = Layout::load(&path);
        assert!(!loaded.panes[1].hidden);
        assert_eq!(loaded.order.last(), Some(&1));
        let [x, y, w, h] = loaded.bounds(1, 900., 500.);
        assert!(x + w <= 900. && y + h <= 500.);
        assert_eq!(loaded.bounds(1, 400., 400.), [0., 0., 400., 400.]);
    }
}
