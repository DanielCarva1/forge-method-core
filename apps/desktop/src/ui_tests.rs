#![allow(clippy::cast_possible_truncation)] // Test-only pixel probes.
use super::*;
use core::prelude::v1::test;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[gpui_kit::test]
fn activity_updates_preserve_preview_draft_and_handle_interruption(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    store.create(dir.path(), "Visible work").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    let (tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
    visual.simulate_resize(size(px(1600.), px(1000.)));
    visual.update(|window,cx| view.update(cx,|this,cx| {
        this.ready = true;
        this.commands = Some(tx);
        this.input.update(cx,|s,cx|s.set_value("My draft",window,cx));
        this.result().update(cx,|result,cx| {
            result.preview = preview::Preview::text("Existing result".into(),"Keep visible".into());
            cx.notify();
        });
        this.protocol_event(&json!({"method":"turn/started","params":{"turn":{"id":"turn"}}}));
        this.protocol_event(&json!({"method":"item/started","params":{"item":{"id":"edit","type":"fileChange","changes":[{"path":"index.html"}]}}}));
        this.publish(cx);
    }));
    let settle = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual.run_until_parked();
    };
    settle(visual);
    assert!(visual.debug_bounds("result-activity").is_some());
    let toggle = visual.debug_bounds("activity-toggle").unwrap().center();
    visual.simulate_click(toggle, Modifiers::default());
    settle(visual);
    assert!(visual.debug_bounds("activity-details").is_some());
    visual.update(|_,cx| view.update(cx,|this,cx| {
        this.protocol_event(&json!({"method":"forge/toolActivity","params":{"toolCallId":"test","kind":"execute","status":"in_progress"}}));
        this.protocol_event(&json!({"method":"forge/permission","params":{"id":"p","request":{"reason":"Needs approval"}}}));
        this.publish(cx);
        assert!(this.result().read(cx).activity_waiting);
        assert_eq!(this.result().read(cx).activity.headline(),"Running a command");
        this.protocol_event(&json!({"method":"item/completed","params":{"item":{"id":"edit","type":"fileChange","status":"completed"}}}));
        this.protocol_event(&json!({"method":"turn/completed","params":{"turn":{"status":"interrupted"}}}));
        this.publish(cx);
        let result = this.result();
        let result = result.read(cx);
        assert!(matches!(&result.preview.content,preview::Content::Text(s) if s=="Keep visible"));
        assert!(result.activity.phase==activity::Phase::Interrupted);
        assert!(result.activity.entries[0].status==activity::Status::Completed);
        assert!(result.activity.entries[1].status==activity::Status::Unconfirmed);
        assert!(!result.activity_waiting);
        assert_eq!(this.input.read(cx).value().as_ref(),"My draft");
    }));
    for dimensions in [(1600., 1000.), (800., 600.)] {
        visual.simulate_resize(size(px(dimensions.0), px(dimensions.1)));
        visual.update(|_, cx| {
            view.update(cx, |this, cx| {
                this.layout.panes[1].rect = [0.2, 0., 0.01, 0.01];
                this.layout.raise(1);
                cx.notify();
            })
        });
        settle(visual);
        let pane = visual.debug_bounds("pane-1").unwrap();
        let details = visual.debug_bounds("activity-details").unwrap();
        let preview = visual.debug_bounds("preview-content").unwrap();
        assert!(details.size.height <= px(120.));
        assert!(
            preview.size.height > px(40.) && preview.bottom() <= pane.bottom(),
            "Activity must leave the existing preview visible"
        );
    }
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            let work = store.create(dir.path(), "Another work").unwrap();
            this.select(work, window, cx);
            this.publish(cx);
            assert!(this.result().read(cx).activity.entries.is_empty());
            assert!(this.result().read(cx).activity.phase == activity::Phase::Idle);
        })
    });
    assert!(
        commands.try_recv().is_err(),
        "Watching activity must not issue agent commands"
    );
}

#[gpui_kit::test]
fn model_dropdown_selects_directly_without_sending_or_losing_drafts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    store.create(dir.path(), "Model selection").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    let (tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
    visual.simulate_resize(size(px(1600.), px(1000.)));
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.ready = true;
            this.models = vec!["provider/first".into(), "provider/second".into()];
            this.model = Some("provider/second".into());
            this.commands = Some(tx);
            this.input
                .update(cx, |input, cx| input.set_value("My draft", window, cx));
            cx.notify();
        })
    });
    let settle = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual.run_until_parked();
    };
    let press = |visual: &mut VisualTestContext, keys: &'static str| {
        for key in keys.split_whitespace() {
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let keystroke = Keystroke::parse(key).unwrap();
            visual.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            visual.simulate_event(KeyUpEvent { keystroke });
        }
    };
    let open = |visual: &mut VisualTestContext| {
        settle(visual);
        let trigger = visual.debug_bounds("model-picker").unwrap().center();
        visual.simulate_click(trigger, Modifiers::default());
        settle(visual);
        assert!(
            visual.debug_bounds("model-menu").is_some(),
            "Click must open a model list"
        );
    };
    open(visual);
    visual.update(|_, cx| assert_eq!(view.read(cx).model.as_deref(), Some("provider/second")));
    press(visual, "escape");
    settle(visual);
    assert!(visual.debug_bounds("model-menu").is_none());
    visual.update(|_, cx| assert_eq!(view.read(cx).model.as_deref(), Some("provider/second")));
    open(visual);
    press(visual, "down down enter");
    settle(visual);
    visual.update(|_, cx| assert_eq!(view.read(cx).model.as_deref(), Some("provider/first")));
    assert!(visual.debug_bounds("model-menu").is_none());
    open(visual);
    press(visual, "down enter");
    settle(visual);
    visual.update(|_, cx| assert!(view.read(cx).model.is_none(), "Default must be selectable"));
    open(visual);
    let outside = visual.debug_bounds("composer").unwrap().origin + point(px(4.), px(4.));
    visual.simulate_click(outside, Modifiers::default());
    settle(visual);
    assert!(
        visual.debug_bounds("model-menu").is_none(),
        "Outside click dismisses the list"
    );
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.busy = true;
            cx.notify();
        })
    });
    settle(visual);
    let trigger = visual.debug_bounds("model-picker").unwrap().center();
    visual.simulate_click(trigger, Modifiers::default());
    settle(visual);
    assert!(
        visual.debug_bounds("model-menu").is_none(),
        "Busy selector stays disabled"
    );
    visual.update(|_, cx| {
        assert!(view.read(cx).model.is_none());
        assert_eq!(view.read(cx).input.read(cx).value().as_ref(), "My draft");
    });
    assert!(
        commands.try_recv().is_err(),
        "Choosing a model must not send a message"
    );
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.busy = false;
            this.models = (0..40)
                .map(|i| format!("provider/a-very-long-model-name-for-small-panels-{i:02}"))
                .collect();
            this.model = this.models.last().cloned();
            this.layout.panes[0].rect = [0., 0., 0.01, 0.9];
            this.layout.raise(0);
            cx.notify();
        })
    });
    settle(visual);
    let pane = visual.debug_bounds("pane-0").unwrap();
    let trigger = visual.debug_bounds("model-picker").unwrap();
    let send = visual.debug_bounds("composer-send").unwrap();
    assert!(
        trigger.right() <= send.left(),
        "Long model names must leave room for Send"
    );
    assert!(
        send.right() < pane.right(),
        "Send must stay inside the minimum-width pane: pane={pane:?}, trigger={trigger:?}, send={send:?}"
    );
    open(visual);
    let menu = visual.debug_bounds("model-menu").unwrap();
    assert!(
        menu.size.height <= px(340.),
        "Long model lists must scroll within a bounded menu"
    );
    for _ in 0..41 {
        press(visual, "down");
    }
    press(visual, "enter");
    settle(visual);
    visual.update(|_, cx| assert_eq!(view.read(cx).model, view.read(cx).models.last().cloned()));
    open(visual);
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.busy = true;
            this.publish(cx);
        })
    });
    press(visual, "down enter");
    settle(visual);
    visual.update(|_, cx| {
        assert_eq!(
            view.read(cx).model,
            view.read(cx).models.last().cloned(),
            "An already open menu cannot change the model during a turn"
        )
    });
}

#[gpui_kit::test]
fn independent_panes_update_together_without_invalidating_siblings(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    let work = store.create(dir.path(), "Independent views").unwrap();
    store
        .update_session(&work.id, |session| {
            session.draft = "Preserved draft".into();
            Ok(())
        })
        .unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    visual.simulate_resize(size(px(1920.), px(1080.)));
    visual.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.ready = true;
            app.busy = true;
            for (i, rect) in [
                [0., 0., 0.48, 0.48],
                [0.51, 0., 0.48, 0.48],
                [0., 0.51, 0.48, 0.48],
                [0.51, 0.51, 0.48, 0.48],
            ]
            .into_iter()
            .enumerate()
            {
                app.layout.panes[i].hidden = false;
                app.layout.panes[i].rect = rect;
            }
            app.input.update(cx, |input, cx| {
                input.set_value("Preserved draft", window, cx)
            });
            app.result().update(cx, |result, cx| {
                result.preview = preview::Preview::text("Live text".into(), "Initial".into());
                cx.notify();
            });
            // A new selectable message redraws the window once (gpui-base restores
            // selection paint order); isolation applies to streaming into it.
            app.protocol_event(&json!({"method":"item/agentMessage/delta","params":{"itemId":"stream","delta":"Start "}}));
            app.publish(cx);
            cx.notify();
        })
    });
    let settle = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|window, cx| window.draw(cx).clear(cx));
        visual.run_until_parked();
    };
    let counts = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let panes = view.read(cx).panes.as_ref().unwrap();
            [
                panes.conversation.read(cx).renders,
                panes.result.read(cx).renders,
                panes.creations.read(cx).renders,
                panes.agreement.read(cx).renders,
            ]
        })
    };
    settle(visual);
    let initial = counts(visual);
    assert!(
        initial.iter().all(|n| *n > 0),
        "All four views must actually render"
    );
    // Each update is routed through its production owner. Observe actual Render calls.
    for pane in 0..4 {
        let before = counts(visual);
        visual.update(|_, cx| view.update(cx, |app, cx| {
            match pane {
                0 => app.protocol_event(&json!({"method":"item/agentMessage/delta","params":{"itemId":"stream","delta":"More text "}})),
                1 => app.result().update(cx, |result, cx| { result.preview.content = preview::Content::Text("Changed preview".into()); cx.notify(); }),
                2 => { store.create(dir.path(), "Another creation").unwrap(); app.refresh(); },
                3 => { app.work.as_mut().unwrap().done_when.push("Visible criterion".into()); },
                _ => unreachable!(),
            }
            app.publish(cx);
        }));
        settle(visual);
        let after = counts(visual);
        for sibling in 0..4 {
            if sibling == pane {
                assert!(
                    after[sibling] > before[sibling],
                    "Pane {pane} did not render"
                );
            } else {
                assert_eq!(
                    after[sibling], before[sibling],
                    "Updating {pane} rebuilt unrelated pane {sibling}"
                );
            }
        }
    }
    // Interleave a stream, a preview, a changing agreement and a growing creation list.
    for tick in 0..12 {
        visual.update(|_, cx| view.update(cx, |app, cx| {
            app.protocol_event(&json!({"method":"item/agentMessage/delta","params":{"itemId":"stream","delta":format!("{tick} ")}}));
            app.result().update(cx, |result, cx| { result.preview.content = preview::Content::Text(format!("Preview {tick}").into()); cx.notify(); });
            store.create(dir.path(), &format!("Creation {tick}")).unwrap();
            app.refresh();
            app.work.as_mut().unwrap().done_when = vec![format!("Criterion {tick}")];
            app.publish(cx);
        }));
        settle(visual);
    }
    visual.update(|_, cx| {
        let app = view.read(cx);
        let panes = app.panes.as_ref().unwrap();
        assert!(panes.conversation.read(cx).messages.last().unwrap().text.ends_with("11 "));
        assert!(matches!(&panes.result.read(cx).preview.content, preview::Content::Text(t) if t == "Preview 11"));
        assert_eq!(panes.creations.read(cx).works.len(), 14);
        assert_eq!(panes.agreement.read(cx).work.as_ref().unwrap().done_when, ["Criterion 11"]);
        assert_eq!(panes.conversation.read(cx).input.read(cx).value().as_str(), "Preserved draft");
        assert_eq!(store.session(&work.id).unwrap().draft, "Preserved draft");
        assert!(app.busy);
    });
    visual.update(|_, cx| {
        view.update(cx, |app, cx| {
            app.layout.panes[0].rect[2] -= 0.05;
            app.layout.raise(0);
            cx.notify();
        })
    });
    settle(visual);
    let label = visual.debug_bounds("open-folder-label").unwrap();
    let creation_pane = visual.debug_bounds("pane-2").unwrap();
    assert!(label.size.width > px(60.) && label.left() > creation_pane.left());
    assert!(
        (label.center().x - creation_pane.center().x).abs() < px(3.),
        "Static control label lost its centered layout: {label:?}"
    );
    visual.update(|window, _| window.remove_window());
}

#[gpui_kit::test]
fn composer_keyboard_sends_once_and_respects_pending_interactions(cx: &mut TestAppContext) {
    // Windows emits control keys without text; simulated IME would also insert \n/\t.
    let press = |visual: &mut VisualTestContext, keys: &'static str| {
        for key in keys.split_whitespace() {
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let keystroke = Keystroke::parse(key).unwrap();
            visual.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            visual.simulate_event(KeyUpEvent { keystroke });
        }
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    let work = store.create(dir.path(), "Keyboard journey").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    let (tx, mut incoming) = tokio::sync::mpsc::unbounded_channel();
    visual.simulate_resize(size(px(1600.), px(1000.)));
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.ready = true;
            this.commands = Some(tx);
            this.input
                .update(cx, |input, cx| input.set_value("First line", window, cx));
            this.input.focus_handle(cx).focus(window, cx);
            cx.notify();
        })
    });
    visual.run_until_parked();
    press(visual, "end shift-enter");
    visual.update(|_, cx| {
        assert_eq!(
            view.read(cx).input.read(cx).value().as_ref(),
            "First line\n"
        )
    });
    visual.simulate_input("Second line");
    visual.run_until_parked();
    assert!(
        incoming.try_recv().is_err(),
        "A newline must not submit the message"
    );
    assert_eq!(
        store.session(&work.id).unwrap().draft,
        "First line\nSecond line"
    );
    press(visual, "enter enter");
    visual.run_until_parked();
    let Command::Send { text, .. } = incoming.try_recv().expect("Enter sends the message") else {
        panic!("Unexpected command");
    };
    assert_eq!(text, "First line\nSecond line");
    assert!(
        incoming.try_recv().is_err(),
        "Repeated Enter cannot send while busy"
    );
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.protocol_event(&json!({"method":"item/completed","params":{"item":{
                "type":"agentMessage","id":"async-choice","delivery":"async",
                "text":"Which tone? Warm or Festive?",
                "questions":[{"title":"Which tone?","options":["Warm","Festive"]}]
            }}}));
            assert!(this.busy && this.reply_requested);
            this.input
                .update(cx, |input, cx| input.set_value("Warm", window, cx));
            this.input.focus_handle(cx).focus(window, cx);
            cx.notify();
        })
    });
    visual.run_until_parked();
    press(visual, "enter enter");
    visual.run_until_parked();
    let Command::Send { text, .. } = incoming
        .try_recv()
        .expect("Async question accepts a reply during the turn")
    else {
        panic!("Unexpected command")
    };
    assert_eq!(text, "Warm");
    assert!(
        incoming.try_recv().is_err(),
        "Async reply must not duplicate on repeated Enter"
    );
    visual.update(|_, cx| assert!(!view.read(cx).reply_requested));
    visual.update(|window, cx| view.update(cx, |this, cx| {
        this.busy = false;
        this.question.push_back(("q".into(), questions::parse(&json!({"threadId":"t","turnId":"u","questions":[{"id":"style","header":"Style","question":"Which style?","options":null}]})).unwrap()));
        this.input.update(cx, |input, cx| input.set_value("I still have a pending answer", window, cx));
        this.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }));
    visual.run_until_parked();
    press(visual, "enter");
    visual.run_until_parked();
    assert!(
        incoming.try_recv().is_err(),
        "Keyboard must respect the pending question, like the button"
    );
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.question.clear();
            this.importing = Some(work.id.clone());
            cx.notify();
        })
    });
    press(visual, "enter");
    visual.run_until_parked();
    assert!(
        incoming.try_recv().is_err(),
        "Keyboard cannot overtake a reference import"
    );
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.importing = None;
            this.input
                .update(cx, |input, cx| input.set_value("By button", window, cx));
            this.input.focus_handle(cx).focus(window, cx);
            cx.notify();
        })
    });
    visual.run_until_parked();
    press(visual, "tab tab enter");
    visual.run_until_parked();
    let Command::Send { text, .. } = incoming.try_recv().expect("Tab reaches the send button")
    else {
        panic!("Unexpected command");
    };
    assert_eq!(text, "By button");
    assert!(incoming.try_recv().is_err());
}

#[gpui_kit::test]
fn embedded_history_image_renders_and_opens_without_http(cx: &mut TestAppContext) {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        2,
        3,
        image::Rgba([230, 30, 10, 255]),
    ))
    .write_to(&mut bytes, image::ImageFormat::Png)
    .unwrap();
    let reference = format!(
        "data:image/png,{}",
        percent_encoding::percent_encode(bytes.get_ref(), percent_encoding::NON_ALPHANUMERIC)
    );
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    store.create(dir.path(), "Inline image").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store, runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    visual.simulate_resize(size(px(1600.), px(1000.)));
    visual.update(|_, cx| view.update(cx, |this, cx| {
        this.messages = forge_desktop::history::messages_from_turns(&[json!({
            "status":"completed", "items":[{"type":"userMessage", "id":"inline-reference", "content":[{"type":"image","url":reference}]}]
        })]).unwrap().into_iter().map(Arc::new).collect();
        this.open_reference(&reference, cx);
    }));
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    let thumbnails = visual.update(|_, cx| {
        view.read(cx)
            .panes
            .as_ref()
            .unwrap()
            .conversation
            .read(cx)
            .thumbnails
            .clone()
    });
    let shown = size(px(280.), px(190.));
    assert!(
        matches!(
            media::chat_image(&reference, &thumbnails, shown),
            ImageSource::Custom(_)
        ),
        "Embedded image was routed to HTTP"
    );
    let thumbnail = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            thumbnails.update(cx, |t, cx| t.get(&reference, shown, window, cx))
        })
    };
    let _ = thumbnail(visual);
    visual.run_until_parked();
    let image = thumbnail(visual).expect("Image decode completed").unwrap();
    assert_eq!(image.size(0), size(DevicePixels(2), DevicePixels(3)));
    assert_eq!(&image.as_bytes(0).unwrap()[..4], &[10, 30, 230, 255]);
    assert_eq!(
        image.id,
        thumbnail(visual).unwrap().unwrap().id,
        "Repaint reuses the decoded thumbnail"
    );
    visual.update(|_, cx| {
        let preview = view.read(cx);
        assert_eq!(preview.preview(cx).title, "Image from the conversation");
        assert!(matches!(
            preview.preview(cx).content,
            preview::Content::Image(_)
        ));
        assert!(preview.preview(cx).browser.is_none());
    });
    assert!(media::embedded_image("data:text/html,<script>bad</script>").is_err());
    assert!(media::embedded_image("data:image/png;base64,invalid%%").is_err());
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.open_reference("data:image/png;base64,invalid%%", cx)
        })
    });
    visual.run_until_parked();
    visual.update(|_, cx| {
        assert!(matches!(
            view.read(cx).preview(cx).content,
            preview::Content::Error(_)
        ))
    });
}

#[gpui_kit::test]
fn long_conversation_keeps_tail_and_can_scroll_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    store.create(dir.path(), "Long conversation").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store, runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    visual.simulate_resize(size(px(1600.), px(1000.)));
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.ready = true;
            this.messages = (0..2000)
                .map(|i| Message {
                    id: format!("m{i}"),
                    role: Role::Agent,
                    text: format!("Message **{i}**: a creation being revised."),
                    incomplete: false,
                    images: vec![],
                })
                .map(Arc::new)
                .collect();
            cx.notify();
        })
    });
    visual.run_until_parked();
    let start = std::time::Instant::now();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    eprintln!("2,000-message headless layout: {:?}", start.elapsed());
    assert!(
        visual.debug_bounds("message-1999").is_some(),
        "Newest message is readable"
    );
    assert!(
        visual.debug_bounds("message-0").is_none(),
        "Old history is outside the rendered viewport"
    );
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.scroll.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
            // The conversation is a cached pane: only its own notify redraws the list.
            this.panes
                .as_ref()
                .unwrap()
                .conversation
                .update(cx, |_, cx| cx.notify());
        })
    });
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        visual.debug_bounds("message-0").is_some(),
        "Old history can still be read"
    );
    visual.update(|_,cx| view.update(cx, |this,cx| {
        this.protocol_event(&json!({"method":"item/agentMessage/delta","params":{"itemId":"m1999","delta":"More text streamed at the end."}}));
        this.publish(cx);
    }));
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        visual.debug_bounds("message-0").is_some(),
        "Streaming must not pull the reader away from old history"
    );
    visual.update(|window, _| window.remove_window());
}

#[gpui_kit::test]
fn long_reply_rows_select_across_their_boundary(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    store.create(dir.path(), "Long reply").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store, runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    visual.simulate_resize(size(px(1600.), px(1000.)));
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.ready = true;
            // Short lines: the rows split at the blank line, not inside a long line.
            let text = format!("{}\nOmega end.", "word\n".repeat(900));
            this.messages = vec![Arc::new(Message {
                id: "reply".into(),
                role: Role::Agent,
                text,
                incomplete: false,
                images: vec![],
            })];
            this.publish(cx);
        })
    });
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    let (first, second) = (
        visual.debug_bounds("message-0").expect("first row"),
        visual.debug_bounds("message-1").expect("second row"),
    );
    let start = point(first.left() + px(40.), first.bottom() - px(20.));
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        second.center(),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    visual.simulate_mouse_up(second.center(), MouseButton::Left, Modifiers::default());
    let selected = visual.update(gpui_kit::base::TextSelection::selected_text);
    assert!(selected.contains("word\n\nOmega"), "{selected:?}");
}

#[test]
#[cfg(windows)]
#[ignore = "Focused native history/import timing; requires a fresh FORGE_PERF_DIR and no host"]
fn native_history_and_import_keep_input_responsive() -> Result<()> {
    use std::{io::Write, time::Instant};
    let output = PathBuf::from(
        std::env::var_os("FORGE_PERF_DIR")
            .ok_or_else(|| anyhow::anyhow!("FORGE_PERF_DIR is required"))?,
    );
    anyhow::ensure!(
        output.is_absolute() && !output.exists(),
        "Use a fresh absolute fixture directory"
    );
    let data = output.join("profile");
    let project = output.join("project");
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&project)?;
    let source = project.join("large-reference.bin");
    let chunk: Vec<u8> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
    let mut file = std::fs::File::create(&source)?;
    for _ in 0..64 {
        file.write_all(&chunk)?;
    }
    file.sync_all()?;
    drop(file);
    let reference = project.join("reference.png");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("design/materials/mare-glass.png"),
        &reference,
    )?;
    let start = Instant::now();
    let store = Arc::new(Store::open(&data.join("state.db"))?);
    let work = store.create(&project, "Native responsiveness")?;
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let outcome = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Native check did not finish".into(),
    )));
    let observed = outcome.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let (handle, view) = gpui_kit::open_window(WindowOptions {
            show: false, focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(1600.), px(1000.))))),
            ..Default::default()
        }, cx, |window, cx| cx.new(|cx| Forge::new(data, store.clone(), runtime, window, cx))).unwrap();
        handle.update(cx, |_, window, cx| {
            resize_without_activating(window, cx, size(px(1600.), px(1000.)));
            window.bounds_changed(cx);
            window.draw(cx).clear(cx);
        }).unwrap();
        let first_draw_ms = start.elapsed().as_secs_f64() * 1000.;
        view.update(cx, |this, cx| {
            this.ready = true;
            this.messages = (0..2000).map(|i| Message {
                id: format!("m{i}"), role: Role::Agent,
                text: format!("Message **{i}**: a creation being revised."), incomplete: false,
                images: if i % 50 == 0 { vec![reference.to_string_lossy().into_owned()] } else { vec![] },
            }).map(Arc::new).collect();
            this.scroll.reset(2000);
            cx.notify();
        });
        cx.spawn(async move |cx| {
            let check = async {
                let mut history_draw_ms = Vec::new();
                for (index, name) in [(0, "top"), (1000, "middle"), (1999, "tail")] {
                    let frame = Instant::now();
                    let drawn = handle.update(cx, |_, window, cx| {
                        let conversation = view.read(cx).panes.as_ref().expect("built in new").conversation.clone();
                        let before = conversation.read(cx).renders;
                        view.update(cx, |this, _| this.scroll.scroll_to(ListOffset { item_ix: index, offset_in_item: px(0.) }));
                        // The list lives in the cached conversation view: notifying only the
                        // root reuses its last frame on gpui-pre, which then draws no scroll.
                        conversation.update(cx, |_, cx| cx.notify());
                        window.draw(cx).clear(cx);
                        conversation.read(cx).renders > before
                    }).map_err(|e| e.to_string())?;
                    history_draw_ms.push(frame.elapsed().as_secs_f64() * 1000.);
                    if !drawn { return Err(format!("The {name} jump did not draw the conversation")); }
                    cx.background_executor().timer(Duration::from_millis(250)).await;
                    handle.update(cx, |_, window, cx| -> Result<()> {
                        window.draw(cx).clear(cx);
                        let pixels = window.render_to_image()?;
                        anyhow::ensure!(pixels.width() >= 1600 && pixels.height() >= 1000, "Native viewport is too small for a representative measurement");
                        pixels.save(output.join(format!("history-{name}.png")))?;
                        Ok(())
                    }).map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
                }
                handle.update(cx, |_, window, cx| {
                    view.update(cx, |this, cx| {
                        this.input.update(cx, |input, cx| input.set_value("Draft ", window, cx));
                        this.input.focus_handle(cx).focus(window, cx);
                    });
                    window.draw(cx).clear(cx);
                    window.dispatch_keystroke(Keystroke::parse("end").unwrap(), cx);
                }).map_err(|e| e.to_string())?;
                let importing = Instant::now();
                handle.update(cx, |_, window, cx| view.update(cx, |this, cx| this.attach_paths(&work.id, std::slice::from_ref(&source), window, cx))).map_err(|e| e.to_string())?;
                let attach_dispatch_ms = importing.elapsed().as_secs_f64() * 1000.;
                let mut input_draw_ms = Vec::new();
                let mut typed_during_import = false;
                loop {
                    let pending = view.read_with(cx, |this, _| this.importing.is_some());
                    if !pending { break; }
                    if importing.elapsed() > Duration::from_secs(30) { return Err("Reference import did not finish within 30 seconds".into()); }
                    let frame = Instant::now();
                    let typed = handle.update(cx, |_, window, cx| {
                        let pending = view.read(cx).importing.is_some();
                        let handled = window.dispatch_keystroke(Keystroke::parse("x").unwrap(), cx);
                        window.draw(cx).clear(cx);
                        pending && handled
                    }).map_err(|e| e.to_string())?;
                    typed_during_import |= typed;
                    input_draw_ms.push(frame.elapsed().as_secs_f64() * 1000.);
                    cx.background_executor().timer(Duration::from_millis(20)).await;
                }
                let import_ms = importing.elapsed().as_secs_f64() * 1000.;
                if let Some(error) = view.read_with(cx, |this, _| this.error.clone()) { return Err(error); }
                let expected = format!("Draft {}", "x".repeat(input_draw_ms.len()));
                // Keystroke drafts are written in the background; the last one must still land.
                let mut session = store.session(&work.id).map_err(|e| e.to_string())?;
                for _ in 0..50 {
                    if session.draft == expected { break; }
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                    session = store.session(&work.id).map_err(|e| e.to_string())?;
                }
                if !typed_during_import || input_draw_ms.is_empty() || session.draft != expected {
                    return Err(format!("Typing during import was not preserved: {:?}", session.draft));
                }
                if session.attachments.len() != 1 || std::fs::metadata(&session.attachments[0]).map_err(|e| e.to_string())?.len() != 64 * 1024 * 1024 {
                    return Err("Large reference was not fully imported".into());
                }
                let input_max_ms = input_draw_ms.iter().copied().fold(0., f64::max);
                let metrics = json!({
                    "scope":"One unoptimized test-binary native Windows run on an SSD fixture; draw timings are UI dispatch/CPU draw, not GPU presentation. First draw excludes executable loading and model startup. File is a generated warm 64 MiB reference; a keystroke every 20 ms.",
                    "messages":2000, "images":40, "first_draw_ms":first_draw_ms,
                    "history_draw_ms":history_draw_ms, "attach_dispatch_ms":attach_dispatch_ms,
                    "input_draw_ms":input_draw_ms, "input_draw_ms_max":input_max_ms, "import_ms":import_ms,
                    "typed_during_import":typed_during_import, "draft_preserved":true, "reference_bytes":64 * 1024 * 1024,
                });
                std::fs::write(output.join("metrics.json"), serde_json::to_vec_pretty(&metrics).unwrap()).map_err(|e| e.to_string())?;
                eprintln!("{metrics}");
                if input_max_ms > 50. {
                    return Err(format!("A keystroke during import took {input_max_ms:.1} ms; the budget is 50 ms"));
                }
                Ok(())
            }.await;
            *outcome.lock().unwrap() = check;
            cx.update(|cx| cx.quit());
        }).detach();
    });
    observed
        .lock()
        .unwrap()
        .clone()
        .map_err(|e| anyhow::anyhow!(e))
}

/// Counts heap allocations so streaming measurements can report allocation pressure,
/// and live heap bytes so the long-session check can see retained Rust memory.
struct CountingAlloc;
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE_BYTES: AtomicU64 = AtomicU64::new(0);
// SAFETY: every call forwards unchanged to the system allocator.
unsafe impl std::alloc::GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        ALLOCATED_BYTES.fetch_add(layout.size() as u64, Relaxed);
        LIVE_BYTES.fetch_add(layout.size() as u64, Relaxed);
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract.
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        LIVE_BYTES.fetch_sub(layout.size() as u64, Relaxed);
        // SAFETY: `ptr` came from `System` with this layout.
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        ALLOCATED_BYTES.fetch_add(size as u64, Relaxed);
        LIVE_BYTES.fetch_add(size as u64, Relaxed);
        LIVE_BYTES.fetch_sub(layout.size() as u64, Relaxed);
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract.
        unsafe { std::alloc::System.realloc(ptr, layout, size) }
    }
}
#[global_allocator]
static COUNTING_ALLOC: CountingAlloc = CountingAlloc;

#[test]
#[cfg(windows)]
#[ignore = "Focused native streaming timing; requires a fresh FORGE_PERF_DIR and no host"]
fn native_streaming_reply_keeps_input_responsive() -> Result<()> {
    use std::time::Instant;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessTimes(
            process: isize,
            created: *mut u64,
            exited: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
    }
    let cpu_ms = || {
        let (mut created, mut exited, mut kernel, mut user) = (0, 0, 0, 0);
        // SAFETY: -1 is the current-process pseudo-handle; the outputs are live locals.
        unsafe {
            GetProcessTimes(
                -1,
                &raw mut created,
                &raw mut exited,
                &raw mut kernel,
                &raw mut user,
            )
        };
        (kernel + user) as f64 / 10_000.
    };
    let output = PathBuf::from(
        std::env::var_os("FORGE_PERF_DIR")
            .ok_or_else(|| anyhow::anyhow!("FORGE_PERF_DIR is required"))?,
    );
    anyhow::ensure!(
        output.is_absolute() && !output.exists(),
        "Use a fresh absolute fixture directory"
    );
    let data = output.join("profile");
    let project = output.join("project");
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&project)?;
    let reference = project.join("reference.png");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("design/materials/mare-glass.png"),
        &reference,
    )?;
    let store = Arc::new(Store::open(&data.join("state.db"))?);
    let work = store.create(&project, "Native streaming")?;
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    // A ~100 KB markdown reply streamed as 3,000 deltas of 23–43 characters.
    let sizes: Vec<usize> = (0..3000).map(|i| 23 + i * 13 % 21).collect();
    let total: usize = sizes.iter().sum();
    let section = |n| {
        format!(
            "## Section {n}\n\nThis paragraph explains **step {n}** with `code` and a [link](https://example.com/{n}).\n\n- first point for {n}\n- second point\n\n```rust\nlet value = {n};\n```\n\n"
        )
    };
    // FORGE_STREAM_SHAPE picks a reply with no blank line to split at.
    let shape = std::env::var("FORGE_STREAM_SHAPE").unwrap_or_else(|_| "markdown".into());
    let body: String = match shape.as_str() {
        "markdown" => (0..1000).map(section).collect(),
        "paragraph" => (0..2000)
            .map(|n| format!("Sentence {n} of one long paragraph with **bold** and `code`. "))
            .collect(),
        "code" => format!(
            "```json\n{}",
            (0..4000)
                .map(|n| format!("  {{\"id\": {n}, \"name\": \"item {n}\"}},\n"))
                .collect::<String>()
        ),
        "json" => format!(
            "```json\n{{\"items\":[{}]}}",
            (0..5000)
                .map(|n| format!("{{\"id\":{n},\"name\":\"item {n}\"}},"))
                .collect::<String>()
        ),
        other => anyhow::bail!("Unknown FORGE_STREAM_SHAPE {other}"),
    };
    anyhow::ensure!(
        body.len() >= total,
        "Stream shape is shorter than the stream"
    );
    let reply = body[..total].to_owned();
    let stream = |id: &str| -> Vec<Vec<Value>> {
        let mut at = 0;
        let deltas: Vec<Value> = sizes.iter().map(|size| {
            at += size;
            json!({"method":"item/agentMessage/delta","params":{"itemId":id,"delta":&reply[at - size..at]}})
        }).collect();
        deltas.chunks(15).map(<[Value]>::to_vec).collect()
    };
    let history: Vec<Value> = (0..2000).map(|i| json!({"method":"item/completed","params":{"item":{
        "type":"agentMessage", "id":format!("m{i}"), "text":format!("Message **{i}**: a creation being revised."),
        "content": if i % 50 == 0 { json!([{"type":"image","url":reference}]) } else { json!([]) }}}})).collect();
    let passes = [
        ("tail", stream("stream-tail"), None),
        ("history", stream("stream-history"), Some(1000)),
    ];
    let outcome = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Streaming check did not finish".into(),
    )));
    let observed = outcome.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let (handle, view) = gpui_kit::open_window(WindowOptions {
            show: false, focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(1600.), px(1000.))))),
            ..Default::default()
        }, cx, |window, cx| cx.new(|cx| Forge::new(data, store.clone(), runtime, window, cx))).unwrap();
        handle.update(cx, |_, window, cx| {
            resize_without_activating(window, cx, size(px(1600.), px(1000.)));
            window.bounds_changed(cx);
            view.update(cx, |this, cx| {
                this.ready = true;
                for event in history { this.protocol_event(&event); }
                this.publish(cx);
                this.input.focus_handle(cx).focus(window, cx);
            });
            window.draw(cx).clear(cx);
        }).unwrap();
        cx.spawn(async move |cx| {
            let check = async {
                let mut results = serde_json::Map::new();
                let mut keystrokes = 0;
                for (name, batches, anchor) in passes {
                    handle.update(cx, |_, window, cx| {
                        if let Some(item_ix) = anchor {
                            view.update(cx, |this, _| this.scroll.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) }));
                        }
                        window.draw(cx).clear(cx);
                    }).map_err(|e| e.to_string())?;
                    let renders = |cx: &mut AsyncApp| view.read_with(cx, |this, cx| this.panes.as_ref().map_or(0, |p| p.conversation.read(cx).renders));
                    let rendered = renders(cx);
                    let (mut batch_ms, mut allocations, mut bytes, mut handled) = (vec![], vec![], vec![], 0);
                    let cpu = cpu_ms();
                    for batch in batches {
                        let (count, size) = (ALLOCATIONS.load(Relaxed), ALLOCATED_BYTES.load(Relaxed));
                        let frame = Instant::now();
                        // The production poll loop: apply the pending events, publish, then draw.
                        handled += usize::from(handle.update(cx, |_, window, cx| {
                            view.update(cx, |this, cx| {
                                for event in batch { this.protocol_event(&event); }
                                this.publish(cx);
                            });
                            let typed = window.dispatch_keystroke(Keystroke::parse("x").unwrap(), cx);
                            window.draw(cx).clear(cx);
                            typed
                        }).map_err(|e| e.to_string())?);
                        batch_ms.push(frame.elapsed().as_secs_f64() * 1000.);
                        allocations.push((ALLOCATIONS.load(Relaxed) - count) as f64);
                        bytes.push((ALLOCATED_BYTES.load(Relaxed) - size) as f64);
                        keystrokes += 1;
                        cx.background_executor().timer(Duration::from_millis(60)).await;
                        // An active hidden window can take the user's keyboard and type into the draft.
                        if own_window_is_active() { return Err(format!("{name}: the hidden window became active")); }
                    }
                    let cpu = cpu_ms() - cpu;
                    let (text, top) = view.read_with(cx, |this, _| (this.messages.last().map(|m| m.text.clone()), this.scroll.logical_scroll_top().item_ix));
                    if text.as_deref() != Some(reply.as_str()) { return Err(format!("{name}: streamed reply was not assembled intact")); }
                    if anchor.is_some_and(|ix| top.abs_diff(ix) > 50) { return Err(format!("{name}: streaming moved the reader to item {top}")); }
                    let median = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); v[v.len() / 2] };
                    let tenth = batch_ms.len() / 10;
                    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
                    let (first, last) = (mean(&batch_ms[..tenth]), mean(&batch_ms[batch_ms.len() - tenth..]));
                    let raw = batch_ms.clone();
                    median(&mut batch_ms);
                    results.insert(name.into(), json!({
                        "batches": raw.len(), "keystrokes_handled": handled, "cpu_ms": cpu, "conversation_renders": renders(cx) - rendered,
                        "batch_ms_median": batch_ms[batch_ms.len() / 2], "batch_ms_p95": batch_ms[batch_ms.len() * 95 / 100],
                        "batch_ms_max": batch_ms[batch_ms.len() - 1], "first_10pct_ms": first, "last_10pct_ms": last,
                        "allocations_per_batch_median": median(&mut allocations), "bytes_per_batch_median": median(&mut bytes),
                        "batch_ms": raw,
                    }));
                }
                // Keystroke drafts are written in the background; the last one must still land.
                let mut draft = String::new();
                for _ in 0..50 {
                    draft = store.session(&work.id).map_err(|e| e.to_string())?.draft;
                    if draft == "x".repeat(keystrokes) { break; }
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                }
                if draft != "x".repeat(keystrokes) { return Err(format!("Typing during streaming was not preserved: {} of {keystrokes}", draft.len())); }
                let metrics = json!({
                    "scope":"One native Windows run with a hidden 1600x1000 window; 2,000-message history, then a ~100 KB markdown reply as 3,000 deltas in batches of 15 (production poll: protocol_event, publish, one keystroke, draw), 60 ms apart. Times are CPU dispatch/draw, not GPU presentation; CPU and allocations are process-wide.",
                    "shape": shape, "reply_bytes": reply.len(), "passes": results,
                });
                std::fs::write(output.join("metrics.json"), serde_json::to_vec_pretty(&metrics).unwrap()).map_err(|e| e.to_string())?;
                eprintln!("{metrics}");
                Ok(())
            }.await;
            *outcome.lock().unwrap() = check;
            cx.update(|cx| cx.quit());
        }).detach();
    });
    observed
        .lock()
        .unwrap()
        .clone()
        .map_err(|e| anyhow::anyhow!(e))
}

#[test]
#[cfg(windows)]
#[ignore = "Compressed long-session memory and timing; requires a fresh FORGE_PERF_DIR and no host"]
fn native_long_session_keeps_memory_and_input_flat() -> Result<()> {
    use std::time::Instant;
    #[repr(C)]
    struct Counters {
        cb: u32,
        faults: u32,
        sizes: [usize; 9],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, cb: u32) -> i32;
    }
    const MIB: f64 = 1_048_576.;
    // (private bytes, working set) in MiB, from PROCESS_MEMORY_COUNTERS_EX.
    let memory = || {
        let mut c = Counters {
            cb: size_of::<Counters>() as u32,
            faults: 0,
            sizes: [0; 9],
        };
        // SAFETY: -1 is the current-process pseudo-handle; `c` is a live local of `cb` bytes.
        unsafe { K32GetProcessMemoryInfo(-1, &raw mut c, c.cb) };
        (c.sizes[8] as f64 / MIB, c.sizes[1] as f64 / MIB)
    };
    let output = PathBuf::from(
        std::env::var_os("FORGE_PERF_DIR")
            .ok_or_else(|| anyhow::anyhow!("FORGE_PERF_DIR is required"))?,
    );
    anyhow::ensure!(
        output.is_absolute() && !output.exists(),
        "Use a fresh absolute fixture directory"
    );
    let data = output.join("profile");
    std::fs::create_dir_all(&data)?;
    let store = Arc::new(Store::open(&data.join("state.db"))?);
    let (mut works, mut images) = (vec![], vec![]);
    for c in 0..3 {
        let project = output.join(format!("project-{c}"));
        std::fs::create_dir_all(&project)?;
        for i in 0..4 {
            let image = project.join(format!("image-{i}.png"));
            std::fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("design/materials/mare-glass.png"),
                &image,
            )?;
            images.push(image.to_string_lossy().into_owned());
        }
        works.push(store.create(&project, &format!("Conversation {c}"))?);
    }
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    // 300 turns over three conversations, switching every 15 turns; replies 0.3–12 KB.
    const TURNS: usize = 300;
    const SWITCH: usize = 15;
    const CHECKPOINT: usize = 25;
    // Every distinct image has been shown, decoded and uploaded by then.
    const WARM_UP: usize = 150;
    const SIZES: [usize; 6] = [300, 900, 1800, 3500, 6000, 12000];
    let conversation = |t: usize| (t / SWITCH) % 3;
    let reply = |t: usize| {
        let mut text = String::new();
        for n in 0.. {
            if text.len() >= SIZES[t % 6] {
                break;
            }
            text += &format!(
                "## Step {t}.{n}\n\nTurn **{t}** revises `item {n}` and links [the result](https://example.com/{t}/{n}).\n\n- checked {n}\n- next\n\n```rust\nlet turn = {t};\n```\n\n"
            );
        }
        text.truncate(SIZES[t % 6]);
        text
    };
    let prompt = |t: usize| format!("Please revise part {t} and keep the earlier choices.");
    let images: &'static [String] = images.leak();
    let image = move |t: usize| {
        t.is_multiple_of(5)
            .then(|| images[conversation(t) * 4 + t / 5 % 4].clone())
    };
    // What the host returns on reconnect: this conversation's earlier turns.
    let replay = move |c: usize, until: usize| -> Vec<Message> {
        (0..until)
            .filter(|&u| conversation(u) == c)
            .flat_map(|u| {
                [
                    Message {
                        id: format!("u{u}"),
                        role: Role::User,
                        text: prompt(u),
                        incomplete: false,
                        images: vec![],
                    },
                    Message {
                        id: format!("a{u}"),
                        role: Role::Agent,
                        text: reply(u),
                        incomplete: false,
                        images: image(u).into_iter().collect(),
                    },
                ]
            })
            .collect()
    };
    let outcome = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Long-session check did not finish".into(),
    )));
    let observed = outcome.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let (handle, view) = gpui_kit::open_window(WindowOptions {
            show: false, focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(1600.), px(1000.))))),
            ..Default::default()
        }, cx, |window, cx| cx.new(|cx| Forge::new(data, store.clone(), runtime, window, cx))).unwrap();
        handle.update(cx, |_, window, cx| {
            resize_without_activating(window, cx, size(px(1600.), px(1000.)));
            window.bounds_changed(cx);
            view.update(cx, |this, cx| this.input.focus_handle(cx).focus(window, cx));
            window.draw(cx).clear(cx);
        }).unwrap();
        cx.spawn(async move |cx| {
            let check = async {
                // The production poll: apply events, publish, optionally one keystroke, draw.
                let frame = |cx: &mut AsyncApp, events: &[Value], key: bool| {
                    let start = Instant::now();
                    handle.update(cx, |_, window, cx| {
                        view.update(cx, |this, cx| {
                            for event in events { this.protocol_event(event); }
                            this.publish(cx);
                        });
                        if key { window.dispatch_keystroke(Keystroke::parse("x").unwrap(), cx); }
                        window.draw(cx).clear(cx);
                    }).map_err(|e| e.to_string())?;
                    Ok::<f64, String>(start.elapsed().as_secs_f64() * 1000.)
                };
                let median = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); v.get(v.len() / 2).copied().unwrap_or(0.) };
                let (mut checkpoints, mut batch_ms, mut key_ms, mut switch_ms) = (vec![], vec![], vec![], vec![]);
                let (mut active, mut keystrokes, mut slow) = (usize::MAX, vec![], vec![]);
                for t in 0..=TURNS {
                    if t.is_multiple_of(CHECKPOINT) {
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                        let (private, working) = memory();
                        let (messages, text) = view.read_with(cx, |this, _| (this.messages.len(), this.messages.iter().map(|m| m.text.len()).sum::<usize>()));
                        let transcript: usize = (0..t).map(|u| prompt(u).len() + reply(u).len()).sum();
                        checkpoints.push(json!({
                            "turn": t, "private_mib": private, "working_set_mib": working,
                            "live_heap_mib": LIVE_BYTES.load(Relaxed) as f64 / MIB,
                            "open_messages": messages, "open_text_kib": text as f64 / 1024., "session_text_kib": transcript as f64 / 1024.,
                            "batch_ms_median": median(&mut batch_ms), "batch_ms_max": batch_ms.last().copied().unwrap_or(0.),
                            "keystroke_ms_median": median(&mut key_ms), "keystroke_ms_max": key_ms.last().copied().unwrap_or(0.),
                            "switch_ms_max": switch_ms.iter().copied().fold(0., f64::max),
                        }));
                        batch_ms.clear(); key_ms.clear(); switch_ms.clear();
                    }
                    if t == TURNS { break; }
                    let c = conversation(t);
                    if c != active {
                        active = c;
                        let (work, messages) = (works[c].clone(), replay(c, t));
                        let start = Instant::now();
                        handle.update(cx, |_, window, cx| {
                            view.update(cx, |this, cx| {
                                this.select(work, window, cx);
                                let (tx, rx) = mpsc::channel();
                                let _ = tx.send(Event::Ready { thread: format!("thread-{c}"), messages });
                                this.rx = Some(rx);
                                this.poll();
                                this.publish(cx);
                            });
                            window.draw(cx).clear(cx);
                        }).map_err(|e| e.to_string())?;
                        switch_ms.push(start.elapsed().as_secs_f64() * 1000.);
                    }
                    handle.update(cx, |_, window, cx| view.update(cx, |this, cx| this.input.update(cx, |s, cx| s.set_value("", window, cx)))).map_err(|e| e.to_string())?;
                    frame(cx, &[
                        json!({"method":"item/completed","params":{"item":{"type":"userMessage","id":format!("u{t}"),"content":[{"type":"text","text":prompt(t)}]}}}),
                        json!({"method":"turn/started","params":{"turn":{"id":format!("turn-{t}")}}}),
                    ], false)?;
                    let root = &works[c].root;
                    let tools = |method: &str| [
                        json!({"method":method,"params":{"item":{"type":"commandExecution","id":format!("cmd-{t}"),"status":"completed","exitCode":0}}}),
                        json!({"method":method,"params":{"item":{"type":"fileChange","id":format!("edit-{t}"),"changes":[{"path":format!("{root}/index.html")}]}}}),
                    ];
                    let text = reply(t);
                    let mut events: Vec<Vec<Value>> = vec![];
                    let mut at = 0;
                    for (i, chunk) in text.as_bytes().chunks(33).enumerate() {
                        if i.is_multiple_of(15) { events.push(vec![]); }
                        events.last_mut().unwrap().push(json!({"method":"item/agentMessage/delta","params":{"itemId":format!("a{t}"),"delta":&text[at..at + chunk.len()]}}));
                        at += chunk.len();
                    }
                    events[0].splice(0..0, tools("item/started"));
                    let middle = events.len() / 2;
                    events[middle].extend(tools("item/completed"));
                    for batch in events {
                        batch_ms.push(frame(cx, &batch, true)?);
                        if *batch_ms.last().unwrap() > 16. { slow.push((t, *batch_ms.last().unwrap())); }
                    }
                    let streamed = view.read_with(cx, |this, _| this.messages.last().is_some_and(|m| m.text == text));
                    if !streamed { return Err(format!("Turn {t}: streamed reply was not assembled intact")); }
                    let content = image(t).map_or_else(|| json!([]), |url| json!([{"type":"image","url":url}]));
                    frame(cx, &[
                        json!({"method":"item/completed","params":{"item":{"type":"agentMessage","id":format!("a{t}"),"text":text,"content":content}}}),
                        json!({"method":"turn/completed","params":{"turn":{"id":format!("turn-{t}"),"status":"completed"}}}),
                    ], false)?;
                    key_ms.push(frame(cx, &[], true)?);
                    keystrokes.push(*key_ms.last().unwrap());
                    cx.background_executor().timer(Duration::from_millis(2)).await;
                }
                // Least-squares slope after warm-up, in MiB per 100 turns.
                let slope = |field: &str| {
                    let points: Vec<(f64, f64)> = checkpoints.iter().filter(|p| p["turn"].as_u64().unwrap() as usize >= WARM_UP)
                        .map(|p| (p["turn"].as_f64().unwrap(), p[field].as_f64().unwrap())).collect();
                    let n = points.len() as f64;
                    let (mx, my) = (points.iter().map(|p| p.0).sum::<f64>() / n, points.iter().map(|p| p.1).sum::<f64>() / n);
                    let var = points.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
                    100. * points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / var
                };
                let metrics = json!({
                    "scope": "One native Windows run, hidden 1600x1000 window, no host. 300 agent turns across three conversations (switch every 15 turns, history replayed as on reconnect): user message, turn start, two tool items, a 0.3-12 KB markdown reply streamed as 33-byte deltas in batches of 15 (protocol_event, publish, one keystroke, draw), completion, one isolated keystroke. Memory is process-wide (private bytes, working set) and live Rust heap; times are CPU dispatch/draw.",
                    "slope_mib_per_100_turns_after_warm_up": {
                        "private": slope("private_mib"), "working_set": slope("working_set_mib"),
                        "live_heap": slope("live_heap_mib"), "session_text": slope("session_text_kib") / 1024., "open_text": slope("open_text_kib") / 1024.,
                    },
                    "checkpoints": checkpoints, "keystroke_ms": keystrokes, "batches_over_16ms": slow,
                });
                std::fs::write(output.join("metrics.json"), serde_json::to_vec_pretty(&metrics).unwrap()).map_err(|e| e.to_string())?;
                eprintln!("{metrics}");
                let worst = checkpoints.iter().map(|p| p["keystroke_ms_max"].as_f64().unwrap()).fold(0., f64::max);
                if worst > 50. { return Err(format!("A keystroke took {worst:.1} ms; the budget is 50 ms")); }
                Ok(())
            }.await;
            *outcome.lock().unwrap() = check;
            cx.update(|cx| cx.quit());
        }).detach();
    });
    observed
        .lock()
        .unwrap()
        .clone()
        .map_err(|e| anyhow::anyhow!(e))
}

#[test]
#[cfg(windows)]
#[ignore = "Focused native WebView2 integration in an unfocused hidden window"]
fn native_preview_renders_assets_refreshes_and_hides() {
    configure_native_renderer();
    let result = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Test did not finish".into(),
    )));
    let observed = result.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let html = project.join("index.html");
        let css = project.join("style.css");
        std::fs::write(&css, "h1 { color: rgb(12, 34, 56); }").unwrap();
        let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
        store.create(&project, "Preview integration").unwrap();
        let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
        let (handle, view) = gpui_kit::open_window(WindowOptions {
            show: false, focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.),px(0.)),size(px(1600.),px(1000.))))),
            ..Default::default()
        }, cx, |window,cx| cx.new(|cx| Forge::new(dir.path().into(),store,runtime,window,cx))).unwrap();
        handle.update(cx, |_, window, cx| {
            resize_without_activating(window, cx, size(px(1600.), px(1000.)));
            window.bounds_changed(cx);
        }).unwrap();
        view.update(cx, |this,cx| { this.busy = true; this.follow_preview(cx); });
        std::fs::write(&html, "<!doctype html><link rel='stylesheet' href='style.css'><h1>First</h1><script>document.title='Running'</script>").unwrap();
        cx.spawn(async move |cx| {
            let check = async {
                for expected in ["First", "Revised"] {
                    if expected == "Revised" {
                        std::fs::write(&html, "<!doctype html><link rel='stylesheet' href='style.css'><h1>Revised</h1><script>document.title='Running'</script>").map_err(|e| e.to_string())?;
                    }
                    let deadline = std::time::Instant::now() + Duration::from_secs(25);
                    let mut verified = false;
                    let mut last = String::new();
                    while std::time::Instant::now() < deadline {
                        let (tx, rx) = mpsc::channel();
                        handle.update(cx, |_,window,cx| {
                            window.draw(cx).clear(cx);
                            view.update(cx, |this,cx| {
                                this.protocol_event(&json!({"method":"item/agentMessage/delta","params":{"itemId":"preview-stream","delta":"Working "}}));
                                this.work.as_mut().unwrap().done_when = vec![format!("Preview shows {expected}")];
                                this.follow_preview(cx);
                                if let preview::Content::Error(message) = &this.preview(cx).content { panic!("{message}"); }
                                if let Some(browser) = &this.preview(cx).browser {
                                    browser.read(cx).evaluate_script_with_callback(
                                        "({url:location.href,body:document.body?.innerText,text:document.querySelector('h1')?.textContent,color:document.querySelector('h1') && getComputedStyle(document.querySelector('h1')).color,title:document.title,width:innerWidth,height:innerHeight})",
                                        move |value| { let _ = tx.send(value); }
                                    ).unwrap();
                                }
                            });
                        }).map_err(|e| e.to_string())?;
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                        if let Ok(value) = rx.try_recv() {
                            last = value.clone();
                            let parsed: serde_json::Value = serde_json::from_str(&value).map_err(|e|e.to_string())?;
                            if parsed["text"] == expected && parsed["color"] == "rgb(12, 34, 56)" && parsed["title"] == "Running" && parsed["width"].as_u64().unwrap_or_default() > 100 && parsed["height"].as_u64().unwrap_or_default() > 100 {
                                verified = true; break;
                            }
                        }
                    }
                    if !verified { return Err(format!("Browser failed to render {expected} with relative CSS and JavaScript: {last}")); }
                    eprintln!("Native preview {expected}: {last}");
                    handle.update(cx, |_, window, cx| -> Result<(), String> {
                        let forge = view.read(cx);
                        assert!(forge.busy, "Preview must update before turn completion");
                        assert!(forge.preview(cx).last_change.is_some(), "Existing watchers must expose actual file changes while updating the preview");
                        assert!(forge.work.as_ref().unwrap().delivery.is_none(), "No delivery required for live preview");
                        let panes = forge.panes.as_ref().unwrap();
                        assert!(!panes.conversation.read(cx).messages.is_empty(), "Conversation stream stalled during HTML refresh");
                        assert_eq!(panes.agreement.read(cx).work.as_ref().unwrap().done_when, [format!("Preview shows {expected}")]);
                        let browser = forge.preview(cx).browser.as_ref().unwrap().read(cx);
                        let bounds = browser.bounds();
                        let viewport = window.viewport_size();
                        if bounds.left() < px(0.) || bounds.top() < px(0.)
                            || bounds.right() > viewport.width || bounds.bottom() > viewport.height
                            || bounds.size.width < px(400.) || bounds.size.height < px(400.) {
                            return Err(format!("Preview outside its visible workspace: {bounds:?}, viewport={viewport:?}"));
                        }
                        {
                            use windows::Win32::{Foundation::HWND,Graphics::Gdi::*};
                            use wry::WebViewExtWindows;
                            // SAFETY: test-only GDI probe of the live preview child window.
                            unsafe {
                                let mut child = HWND::default();
                                browser.controller().ParentWindow(&raw mut child).map_err(|e|e.to_string())?;
                                let region = CreateRectRgn(0,0,0,0);
                                GetWindowRgn(child,region);
                                let scale = window.scale_factor();
                                let covered = PtInRegion(region, ((f32::from(bounds.size.width)-10.)*scale) as i32,
                                    ((f32::from(bounds.size.height)-10.)*scale) as i32).as_bool();
                                let _ = DeleteObject(region.into());
                                if covered { return Err("Native browser covers the resize handle".into()); }
                            }
                        }
                        eprintln!("Preview bounds: {bounds:?}; native: {:?}", wry::WebView::bounds(browser));
                        Ok(())
                    }).map_err(|e| e.to_string())??;
                }
                let original = view.read_with(cx, |this,_| this.layout.panes[0]);
                handle.update(cx, |_,_,cx| {
                    view.update(cx, |this,cx| {
                        this.layout.panes[0].rect = this.layout.panes[1].rect;
                        this.layout.raise(0);
                        cx.notify();
                    });
                }).map_err(|e|e.to_string())?;
                cx.background_executor().timer(Duration::from_millis(100)).await;
                handle.update(cx, |_,window,cx| -> Result<(),String> {
                    window.draw(cx).clear(cx);
                    {
                        use windows::Win32::{Foundation::{HWND,RECT}, Graphics::Gdi::*};
                        use wry::WebViewExtWindows;
                        let browser = view.read(cx).preview(cx).browser.as_ref().unwrap().read(cx);
                        // SAFETY: test-only GDI probe of the live preview child window.
                        unsafe {
                            let mut child = HWND::default();
                            browser.controller().ParentWindow(&raw mut child).map_err(|e|e.to_string())?;
                            let region = CreateRectRgn(0,0,0,0);
                            let kind = GetWindowRgn(child,region);
                            let mut rect = RECT::default();
                            GetRgnBox(region,&raw mut rect);
                            let _ = DeleteObject(region.into());
                            if kind != NULLREGION { return Err(format!("Floating conversation did not cover native browser: {rect:?}")); }
                        }
                    }
                    view.update(cx, |this,cx| { this.layout.panes[0] = original; cx.notify(); });
                    Ok(())
                }).map_err(|e|e.to_string())??;
                for hidden in [true, false] {
                    view.update(cx, |this,cx| {
                        if hidden { this.layout.panes[1].hidden = true; cx.notify(); }
                        else { this.show_pane(1, cx); }
                    });
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                    let visible = handle.update(cx, |_,window,cx| {
                        window.draw(cx).clear(cx);
                        view.read(cx).preview(cx).browser.as_ref().unwrap().read(cx).visible()
                    }).map_err(|e|e.to_string())?;
                    if visible == hidden { return Err(format!("Browser visibility did not follow pane: hidden={hidden}")); }
                }
                handle.update(cx, |_, window, cx| {
                    resize_without_activating(window, cx, size(px(1600.), px(1000.)));
                    view.update(cx, |this,cx| { this.layout.maximized = Some(1); cx.notify(); });
                }).map_err(|e|e.to_string())?;
                cx.background_executor().timer(Duration::from_millis(150)).await;
                handle.update(cx, |_, window, cx| {
                    window.bounds_changed(cx);
                    window.draw(cx).clear(cx);
                    let screen = window.viewport_size();
                    let scale = (f32::from(screen.width) / 1700.).clamp(1.,1.35);
                    let frame_w = (f32::from(screen.width)-40.*scale).max(320.).min(1720.*scale);
                    let frame_h = (f32::from(screen.height)-40.*scale).max(360.).min(1000.*scale);
                    let position = point(px((f32::from(screen.width)-frame_w)/2.+47.*scale), px((f32::from(screen.height)+frame_h)/2.-43.*scale-f32::from(window.rem_size())*0.75));
                    window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }),cx);
                    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() }),cx);
                    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() }),cx);
                }).map_err(|e|e.to_string())?;
                cx.background_executor().timer(Duration::from_millis(200)).await;
                for open in [true,false] {
                    if !open {
                        handle.update(cx, |_,window,cx| { window.dispatch_keystroke(Keystroke::parse("escape").unwrap(),cx); }).map_err(|e|e.to_string())?;
                        cx.background_executor().timer(Duration::from_millis(100)).await;
                    }
                    handle.update(cx, |_,window,cx| -> Result<(),String> {
                        window.draw(cx).clear(cx);
                        use windows::Win32::{Foundation::HWND,Graphics::Gdi::*};
                        use wry::WebViewExtWindows;
                        let browser = view.read(cx).preview(cx).browser.as_ref().unwrap().read(cx);
                        // SAFETY: test-only GDI probe of the live preview child window.
                        unsafe {
                            let mut child = HWND::default();
                            browser.controller().ParentWindow(&raw mut child).map_err(|e|e.to_string())?;
                            let region = CreateRectRgn(0,0,0,0);
                            let kind = GetWindowRgn(child,region);
                            let bounds = browser.bounds();
                            let scale = window.scale_factor();
                            let under_menu = PtInRegion(region, ((160.-f32::from(bounds.origin.x))*scale) as i32, ((650.-f32::from(bounds.origin.y))*scale) as i32).as_bool();
                            let _ = DeleteObject(region.into());
                            if kind != COMPLEXREGION { return Err(format!("Browser region did not follow appearance menu: open={open}, region={kind:?}")); }
                            if under_menu == open { return Err(format!("Browser still covers the menu's visible position: open={open}")); }
                        }
                        Ok(())
                    }).map_err(|e|e.to_string())??;
                }
                Ok(())
            }.await;
            *result.lock().unwrap() = check;
            let _ = handle.update(cx, |_,window,cx| {
                view.update(cx, |this,cx| this.result().update(cx, |result, _| result.preview = preview::Preview::default()));
                window.remove_window();
            });
            drop(dir);
            cx.update(|cx| cx.quit());
        }).detach();
    });
    observed.lock().unwrap().as_ref().unwrap();
}

#[test]
#[cfg(windows)]
fn markdown_windows_drive_links_open_the_same_file_as_delivery_paths() {
    let root = Path::new("D:/project");
    assert_eq!(
        local_artifact_path(root, "/C:/files/invite.txt"),
        PathBuf::from("C:/files/invite.txt")
    );
    assert_eq!(
        local_artifact_path(root, "invite.txt"),
        root.join("invite.txt")
    );
}

fn with_forge(
    cx: &mut TestAppContext,
    check: impl FnOnce(&mut Forge, &mut Window, &mut Context<Forge>),
) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    store.create(dir.path(), "Test work").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let (window, view) = cx
        .update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| Forge::new(dir.path().into(), store, runtime, window, cx))
            })
        })
        .unwrap();
    cx.update_window(window, |_, window, cx| {
        view.update(cx, |this, cx| check(this, window, cx))
    })
    .unwrap();
    cx.update_window(window, |_, window, _cx| window.remove_window())
        .unwrap();
}

#[gpui_kit::test]
fn long_permission_keeps_decisions_and_composer_visible(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    store.create(dir.path(), "Permission layout").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store, runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    let (tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
    visual.update(|_, cx| {
        view.update(cx, |this, _| {
            this.ready = true;
            this.busy = true;
            this.commands = Some(tx);
        })
    });
    for dimensions in [(1600., 1000.), (1280., 850.)] {
        visual.simulate_resize(size(px(dimensions.0), px(dimensions.1)));
        for (selector, allow) in [("permission-allow", true), ("permission-deny", false)] {
            visual.update(|_, cx| {
                view.update(cx, |this, cx| {
                    this.permission.push_back((
                        selector.into(),
                        format!(
                            "Create the invitation in this folder.\n\n```powershell\n{}\n```",
                            "Write-Output 'A long command with file contents and validation'\n"
                                .repeat(200)
                        ),
                    ));
                    cx.notify();
                })
            });
            visual.run_until_parked();
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let pane = visual.debug_bounds("pane-0").unwrap();
            let detail = visual.debug_bounds("permission-detail-scroll").unwrap();
            let composer = visual.debug_bounds("composer").unwrap();
            assert!(detail.size.height <= px(160.));
            for name in ["permission-allow", "permission-deny"] {
                let button = visual.debug_bounds(name).unwrap();
                assert!(button.top() >= detail.bottom());
                assert!(button.bottom() <= composer.top());
                assert!(button.left() >= pane.left() && button.right() <= pane.right());
            }
            assert!(composer.bottom() < pane.bottom());
            let decision_button = visual.debug_bounds(selector).unwrap().center();
            visual.simulate_click(decision_button, Modifiers::default());
            let Command::Permission { id, allow: actual } = commands
                .try_recv()
                .expect("Visible decision button sends a command")
            else {
                panic!("Unexpected command")
            };
            assert_eq!(id, selector);
            assert_eq!(actual, allow);
            assert!(commands.try_recv().is_err());
            visual.update(|_, cx| {
                view.update(cx, |this, cx| {
                    assert_eq!(
                        this.permission.len(),
                        1,
                        "Only host acknowledgment removes the request"
                    );
                    this.protocol_event(
                        &json!({"method":"forge/permissionResolved","params":{"id":id}}),
                    );
                    cx.notify();
                })
            });
        }
    }
    visual.update(|window, _| window.remove_window());
}

#[gpui_kit::test]
fn connection_notices_preserve_composer_and_distinguish_existing_sessions(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    let work = store.create(dir.path(), "Connection layout").unwrap();
    let reference = dir.path().join("reference.txt");
    std::fs::write(&reference, "Preserved reference").unwrap();
    store
        .update_session(&work.id, |s| {
            s.pending = Some("A very long uncertain request. ".repeat(500));
            s.draft = "Long draft\n".repeat(50);
            s.attachments = vec![reference.to_string_lossy().into_owned()];
            Ok(())
        })
        .unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    let (tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.commands = Some(tx);
            this.error = Some("A detailed connection failure. ".repeat(300));
            cx.notify();
        })
    });
    for established in [false, true] {
        store
            .update_session(&work.id, |s| {
                s.thread = established.then(|| "existing-thread".into());
                Ok(())
            })
            .unwrap();
        for (width, height, compact) in [
            (1600., 1000., false),
            (1280., 850., false),
            (900., 700., true),
        ] {
            visual.simulate_resize(size(px(width), px(height)));
            visual.update(|_, cx| {
                view.update(cx, |this, cx| {
                    if compact {
                        this.layout.panes[0].rect = [0., 0., 0.85, 0.4];
                    }
                    this.publish(cx);
                    cx.notify();
                })
            });
            visual.run_until_parked();
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let pane = visual.debug_bounds("pane-0").unwrap();
            let composer = visual.debug_bounds("composer").unwrap();
            let notices = visual.debug_bounds("conversation-notices").unwrap();
            assert_eq!(
                visual.debug_bounds("connection-setup").is_some(),
                !established
            );
            assert!(composer.top() > pane.top() + px(52.));
            assert!(
                composer.bottom() < pane.bottom(),
                "{width}x{height}, established={established}: composer={composer:?}, pane={pane:?}, notices={notices:?}"
            );
            assert!(composer.left() >= pane.left() && composer.right() <= pane.right());
            assert!(
                notices.size.height > px(0.) && notices.bottom() <= composer.top() + px(1.),
                "{width}x{height}, established={established}: notices={notices:?}, composer={composer:?}"
            );
            visual.simulate_click(
                point(composer.left() + px(24.), composer.top() + px(20.)),
                Modifiers::default(),
            );
            let before = store.session(&work.id).unwrap().draft.len();
            visual.simulate_input("draft");
            visual.run_until_parked();
            assert_eq!(store.session(&work.id).unwrap().draft.len(), before + 5);
            assert!(
                commands.try_recv().is_err(),
                "Layout and editing cannot replay an uncertain send"
            );
            assert!(store.session(&work.id).unwrap().pending.is_some());
        }
    }
    visual.update(|_, cx| {
        view.update(cx, |this, cx| {
            this.error = None;
            this.login = Some((
                "https://auth.openai.com/codex/device".into(),
                "example".into(),
            ));
            cx.notify();
        })
    });
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    let cancel = visual.debug_bounds("login-cancel").unwrap().center();
    visual.simulate_click(cancel, Modifiers::default());
    visual.run_until_parked();
    assert!(matches!(commands.try_recv().unwrap(), Command::CancelLogin));
    visual.update(|_, cx| assert!(view.read(cx).login.is_none()));
    assert!(store.session(&work.id).unwrap().draft.contains("draft"));
    assert!(store.session(&work.id).unwrap().pending.is_some());
    visual.simulate_resize(size(px(1600.), px(1000.)));
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.layout.maximized = Some(0);
            this.open_connection(window, cx);
            let editor = this.connection_editor.as_ref().unwrap();
            editor
                .executable
                .update(cx, |s, cx| s.set_value("previous-agent.exe", window, cx));
            editor
                .key
                .update(cx, |s, cx| s.set_value("test-not-a-real-key", window, cx));
            cx.notify();
        })
    });
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    assert!(visual.debug_bounds("connection-editor").is_some());
    let api_choice = visual.debug_bounds("connection-api").unwrap().center();
    visual.simulate_click(api_choice, Modifiers::default());
    visual.run_until_parked();
    visual.update(|_, cx| {
        let editor = view.read(cx).connection_editor.as_ref().unwrap();
        assert!(editor.selected.agent == forge_desktop::connection::Agent::Api);
        assert!(editor.executable.read(cx).value().is_empty());
        assert!(editor.key.read(cx).value().is_empty());
    });
    assert!(
        visual.debug_bounds("composer").unwrap().bottom()
            < visual.debug_bounds("pane-0").unwrap().bottom()
    );
    visual
        .update(|window, cx| view.update(cx, |this, cx| this.apply_connection(false, window, cx)));
    visual.update(|_, cx| {
        assert!(
            view.read(cx).connection_editor.is_some(),
            "Invalid API configuration must remain editable"
        );
        assert!(
            view.read(cx).appearance["connection"].is_null(),
            "An incomplete API setup cannot replace the previous connection"
        );
    });
    assert!(commands.try_recv().is_err());
    assert!(store.session(&work.id).unwrap().pending.is_some());
    let unavailable = dir.path().join("not-an-agent.exe");
    std::fs::write(&unavailable, b"Not an executable").unwrap();
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            let editor = this.connection_editor.as_mut().unwrap();
            editor.selected.agent = forge_desktop::connection::Agent::Codex;
            editor.executable.update(cx, |s, cx| {
                s.set_value(unavailable.to_string_lossy().to_string(), window, cx)
            });
            this.apply_connection(true, window, cx);
            let new = this.work.as_ref().unwrap();
            assert_ne!(new.id, work.id);
            assert_eq!(
                new.root, work.root,
                "A new agent conversation keeps the project files in place"
            );
            this.disconnect();
        })
    });
    assert!(
        store.session(&work.id).unwrap().pending.is_some(),
        "Changing connections cannot resolve an older uncertain send"
    );
    assert_eq!(
        std::fs::read_to_string(&reference).unwrap(),
        "Preserved reference"
    );
    visual.update(|window, _| window.remove_window());
}

#[gpui_kit::test]
fn concurrent_interactions_remain_available_until_their_own_resolution(cx: &mut TestAppContext) {
    with_forge(cx, |this, _, _| {
        for id in ["1", "2"] {
            this.protocol_event(&json!({"method":"forge/permission","params":{"id":id,"request":{"command":"example"}}}));
            this.protocol_event(&json!({"method":"forge/questions","params":{"id":id,"questions":{"threadId":"t","turnId":"r","questions":[{"id":"q","header":"Choice","question":"Which?","options":null}]}}}));
        }
        assert_eq!(this.permission.len(), 2);
        assert_eq!(this.question.len(), 2);
        this.protocol_event(&json!({"method":"forge/permissionResolved","params":{"id":"1"}}));
        this.protocol_event(&json!({"method":"forge/questionsResolved","params":{"id":"1"}}));
        assert_eq!(this.permission.front().unwrap().0, "2");
        assert_eq!(this.question.front().unwrap().0, "2");
        this.protocol_event(&json!({"method":"forge/questionsResolved","params":{"id":"1"}}));
        assert_eq!(this.question.len(), 1);
    });
}

#[gpui_kit::test]
fn host_failure_guidance_preserves_uncertain_send_and_never_resubmits(cx: &mut TestAppContext) {
    with_forge(cx, |this, _, _| {
        let id = this.work.as_ref().unwrap().id.clone();
        this.store
            .update_session(&id, |s| {
                s.pending = Some("Original request".into());
                Ok(())
            })
            .unwrap();
        let (sender, mut incoming) = tokio::sync::mpsc::unbounded_channel();
        this.commands = Some(sender);
        this.ready = true;
        this.busy = true;
        this.protocol_event(&json!({"method":"error","params":{"willRetry":true,"error":{"message":"retrying","codexErrorInfo":{"responseStreamDisconnected":{"httpStatusCode":503}}}}}));
        assert!(this.busy);
        assert!(this.error.is_none());
        assert!(this.status.contains("no need to resend"));
        this.protocol_event(&json!({"method":"turn/completed","params":{"turn":{"status":"failed","error":{"message":"limit","codexErrorInfo":"usageLimitExceeded"}}}}));
        assert!(!this.busy);
        assert!(this.error.as_ref().unwrap().contains("usage limit"));
        let reason = this.error.clone();
        this.protocol_event(&json!({"method":"forge/disconnected"}));
        assert_eq!(
            this.error, reason,
            "Disconnect must not hide the actionable cause"
        );
        assert_eq!(
            this.store.session(&id).unwrap().pending.as_deref(),
            Some("Original request")
        );
        assert!(
            incoming.try_recv().is_err(),
            "Guidance is not an automatic resend"
        );
    });
}

#[gpui_kit::test]
fn cancel_before_connection_does_not_send_later_or_discard_draft(cx: &mut TestAppContext) {
    with_forge(cx, |this, window, cx| {
        this.input.update(cx, |input, cx| {
            input.set_value("Keep this idea", window, cx)
        });
        this.queued = Some("Keep this idea".into());
        this.busy = true;
        this.interrupt();
        assert!(this.queued.is_none());
        assert!(!this.busy);
        assert_eq!(this.input.read(cx).value().as_str(), "Keep this idea");
    });
}

#[gpui_kit::test]
fn floating_windows_move_resize_reset_and_preserve_drafts(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    // As in production, the project lives below the data folder, so saving
    // preferences/layout is not reported as a project change.
    let project = dir.path().join("Projects").join("theme-test");
    std::fs::create_dir_all(&project).unwrap();
    let work = store.create(&project, "Theme test").unwrap();
    store
        .update_session(&work.id, |s| {
            s.draft = "Keep my idea".into();
            Ok(())
        })
        .unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    visual.simulate_resize(size(px(1280.), px(850.)));
    let mut palettes = Vec::new();
    for style in appearance::Style::ALL {
        visual.update(|window, cx| {
            view.update(cx, |this, cx| {
                let before = serde_json::to_value(&this.layout).unwrap();
                this.choose_style(style, cx);
                assert_eq!(serde_json::to_value(&this.layout).unwrap(), before);
                assert_eq!(this.input.read(cx).value().as_str(), "Keep my idea");
                palettes.push(cx.theme().background);
                let saved: serde_json::Value = serde_json::from_slice(
                    &std::fs::read(dir.path().join("preferences.json")).unwrap(),
                )
                .unwrap();
                assert_eq!(appearance::Style::read(&saved), style);
            });
            window.draw(cx).clear(cx);
        });
        let conversation = visual.debug_bounds("pane-0").unwrap();
        let result = visual.debug_bounds("pane-1").unwrap();
        assert!(conversation.right() < result.left());
        let composer = visual.debug_bounds("composer").unwrap();
        assert!(
            composer.bottom() < conversation.bottom(),
            "composer={composer:?}; conversation={conversation:?}"
        );
        let maximize = visual.debug_bounds("maximize-1").unwrap().center();
        visual.simulate_click(maximize, Modifiers::default());
        visual.update(|window, cx| window.draw(cx).clear(cx));
        assert!(visual.debug_bounds("pane-0").is_none());
        let expanded = visual.debug_bounds("pane-1").unwrap();
        assert!(expanded.size.width > result.size.width);
        visual.update(|_, cx| {
            view.update(cx, |this, cx| {
                this.choose_style(style, cx);
                assert_eq!(this.layout.maximized, Some(1));
            })
        });
        let maximize = visual.debug_bounds("maximize-1").unwrap().center();
        visual.simulate_click(maximize, Modifiers::default());
        visual.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(visual.debug_bounds("pane-0").unwrap(), conversation);
    }
    assert!(palettes[0] != palettes[1] && palettes[1] != palettes[2] && palettes[0] != palettes[2]);
    let chats = visual.debug_bounds("rail-2").unwrap().center();
    visual.simulate_click(chats, Modifiers::default());
    visual.update(|window, cx| window.draw(cx).clear(cx));
    let sidebar = visual.debug_bounds("pane-2").unwrap();
    assert!(sidebar.size.width > px(250.));
    assert!(visual.debug_bounds("resize-2-7").is_some());
    let chats = visual.debug_bounds("rail-2").unwrap().center();
    visual.simulate_click(chats, Modifiers::default());
    visual.update(|window, cx| window.draw(cx).clear(cx));
    assert!(visual.debug_bounds("pane-2").is_none());
    assert_eq!(store.session(&work.id).unwrap().draft, "Keep my idea");
    assert!(store.session(&work.id).unwrap().pending.is_none());
    assert_eq!(store.list().unwrap().len(), 1);
    for (width, height) in [(1920., 1080.), (3440., 1394.)] {
        visual.simulate_resize(size(px(width), px(height)));
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let chat = visual.debug_bounds("pane-0").unwrap();
        let result = visual.debug_bounds("pane-1").unwrap();
        let header = visual.debug_bounds("pane-header-1").unwrap();
        let content = visual.debug_bounds("preview-content").unwrap();
        assert!(
            chat.left() < px(170.),
            "Workspace must not be centered in a capped frame"
        );
        assert!(
            result.right() > px(width - 70.),
            "Result must use ultrawide width"
        );
        assert!(
            result.bottom() > px(height - 70.),
            "Result must use available height"
        );
        assert!(
            content.top() - header.bottom() < px(2.),
            "No redundant result toolbar"
        );
        assert!(content.bottom() <= result.bottom());
    }
    visual.simulate_resize(size(px(1600.), px(1000.)));
    for pane in 0..4 {
        visual.update(|_, cx| {
            view.update(cx, |this, cx| {
                this.layout.panes[pane].rect = [0.1, 0.1, 0.5, 0.6];
                this.layout.raise(pane);
                cx.notify();
            })
        });
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let before = visual
            .debug_bounds(["pane-0", "pane-1", "pane-2", "pane-3"][pane])
            .unwrap();
        let grip = visual
            .debug_bounds(["resize-0-7", "resize-1-7", "resize-2-7", "resize-3-7"][pane])
            .unwrap()
            .center();
        let end = grip - point(px(90.), px(70.));
        visual.simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_move(
            grip - point(px(12.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        visual.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let resized = visual
            .debug_bounds(["pane-0", "pane-1", "pane-2", "pane-3"][pane])
            .unwrap();
        assert!(
            resized.size.width < before.size.width - px(50.),
            "Pane {pane} must resize"
        );
        assert!(resized.size.height < before.size.height - px(40.));
        let title = visual
            .debug_bounds(
                [
                    "pane-header-0",
                    "pane-header-1",
                    "pane-header-2",
                    "pane-header-3",
                ][pane],
            )
            .unwrap()
            .origin
            + point(px(90.), px(26.));
        let end = title + point(px(120.), px(80.));
        visual.simulate_mouse_down(title, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_move(
            title + point(px(12.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        visual.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
        visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        visual.update(|window, cx| window.draw(cx).clear(cx));
        let moved = visual
            .debug_bounds(["pane-0", "pane-1", "pane-2", "pane-3"][pane])
            .unwrap();
        assert!(
            moved.left() > resized.left() + px(90.),
            "Pane {pane} must move"
        );
        assert!(moved.top() > resized.top() + px(50.));
        let persisted = workspace::Layout::load(&dir.path().join("layout.json"));
        visual.update(|_, cx| assert_eq!(persisted, view.read(cx).layout));
    }
    let handles = [
        "resize-0-0",
        "resize-0-1",
        "resize-0-2",
        "resize-0-3",
        "resize-0-4",
        "resize-0-5",
        "resize-0-6",
        "resize-0-7",
    ];
    for (index, direction) in [
        [-1., 0.],
        [1., 0.],
        [0., -1.],
        [0., 1.],
        [-1., -1.],
        [1., -1.],
        [-1., 1.],
        [1., 1.],
    ]
    .into_iter()
    .enumerate()
    {
        visual.update(|_, cx| {
            view.update(cx, |this, cx| {
                this.layout.panes[0].rect = [0.2, 0.2, 0.5, 0.5];
                this.layout.raise(0);
                cx.notify();
            })
        });
        for sign in [1., -1.] {
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let before = visual.debug_bounds("pane-0").unwrap();
            let grip = visual.debug_bounds(handles[index]).unwrap().center();
            let delta = point(px(direction[0] * 30. * sign), px(direction[1] * 30. * sign));
            visual.simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
            visual.simulate_mouse_move(grip + delta * 0.4, MouseButton::Left, Modifiers::default());
            visual.simulate_mouse_move(grip + delta, MouseButton::Left, Modifiers::default());
            visual.simulate_mouse_up(grip + delta, MouseButton::Left, Modifiers::default());
            visual.update(|window, cx| window.draw(cx).clear(cx));
            let after = visual.debug_bounds("pane-0").unwrap();
            if direction[0] != 0. {
                assert!(
                    f32::from(after.size.width - before.size.width) * sign > 20.,
                    "Horizontal resize handle {index}"
                );
            }
            if direction[1] != 0. {
                assert!(
                    f32::from(after.size.height - before.size.height) * sign > 20.,
                    "Vertical resize handle {index}"
                );
            }
        }
    }
    let reset = visual.debug_bounds("reset-layout").unwrap().center();
    visual.simulate_click(reset, Modifiers::default());
    visual.update(|_, cx| assert_eq!(view.read(cx).layout, workspace::Layout::default()));
    assert_eq!(
        workspace::Layout::load(&dir.path().join("layout.json")),
        workspace::Layout::default()
    );
    assert_eq!(store.session(&work.id).unwrap().draft, "Keep my idea");
    visual.update(|window, _| window.remove_window());
}

#[gpui_kit::test]
fn clipboard_and_file_drop_attach_images_without_losing_text_or_draft(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let image_path = dir.path().join("reference.png");
    image::RgbImage::from_pixel(16, 16, image::Rgb([200, 70, 20]))
        .save(&image_path)
        .unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    let work = store.create(dir.path(), "Image test").unwrap();
    store
        .update_session(&work.id, |s| {
            s.draft = "A caption".into();
            Ok(())
        })
        .unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    visual.simulate_resize(size(px(1280.), px(850.)));
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.appearance = json!({"theme":"dark","style":"obsidiana"});
            appearance::apply(&this.appearance, cx);
            assert_eq!(cx.theme().radius, px(6.));
            assert_eq!(cx.theme().primary, cx.theme().button_primary);
            this.input
                .update(cx, |s, cx| s.set_value("A caption", window, cx));
            this.input.focus_handle(cx).focus(window, cx);
        });
        window.draw(cx).clear(cx);
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
            ImageFormat::Png,
            std::fs::read(&image_path).unwrap(),
        )));
        window.dispatch_action(Box::new(gpui_kit::component::input::Paste), cx);
    });
    visual.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear(cx));
    let session = store.session(&work.id).unwrap();
    assert_eq!(session.draft, "A caption");
    assert_eq!(session.attachments.len(), 1);
    assert!(Path::new(&session.attachments[0]).is_file());
    let composer = visual.debug_bounds("composer").unwrap();
    visual.simulate_event(FileDropEvent::Entered {
        position: composer.center(),
        paths: ExternalPaths(vec![image_path.clone()].into()),
    });
    visual.simulate_event(FileDropEvent::Submit {
        position: composer.center(),
    });
    visual.simulate_event(FileDropEvent::Ended);
    visual.run_until_parked();
    assert_eq!(store.session(&work.id).unwrap().attachments.len(), 2);
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        cx.write_to_clipboard(ClipboardItem::new_string(" plain text".into()));
        window.dispatch_action(Box::new(gpui_kit::component::input::Paste), cx);
    });
    visual.run_until_parked();
    assert!(
        store
            .session(&work.id)
            .unwrap()
            .draft
            .contains("plain text")
    );
    visual.update(|window, _| window.remove_window());
    let reopened = Store::open(&dir.path().join("state.db")).unwrap();
    assert_eq!(reopened.session(&work.id).unwrap().attachments.len(), 2);
    assert!(image_path.is_file());
}

#[gpui_kit::test]
fn attachment_import_keeps_origin_draft_and_rejects_partial_batches(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    let first = store.create(dir.path(), "First").unwrap();
    let second = store.create(dir.path(), "Second").unwrap();
    let reference = dir.path().join("reference.txt");
    std::fs::write(&reference, "Original reference").unwrap();
    let invalid = dir.path().join("invalid.png");
    std::fs::write(&invalid, "Not an image").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    let (sender, mut incoming) = tokio::sync::mpsc::unbounded_channel();
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.select(first.clone(), window, cx);
            this.ready = true;
            this.commands = Some(sender);
            this.attach_paths(&first.id, std::slice::from_ref(&reference), window, cx);
            assert!(
                this.attachments_loading(),
                "Import must return control before file processing"
            );
            this.input.update(cx, |s, cx| {
                s.set_value("Edited while preparing", window, cx)
            });
            this.send(window, cx);
            assert!(!this.busy);
            assert!(this.queued.is_none());
            assert!(
                incoming.try_recv().is_err(),
                "Send cannot overtake a pending attachment"
            );
        })
    });
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.select(second.clone(), window, cx);
            assert!(
                !this.attachments_loading(),
                "Another conversation is independent"
            );
        })
    });
    visual.run_until_parked();
    let saved = store.session(&first.id).unwrap();
    assert_eq!(saved.draft, "Edited while preparing");
    assert_eq!(saved.attachments.len(), 1);
    assert!(store.session(&second.id).unwrap().attachments.is_empty());
    assert_eq!(
        std::fs::read_to_string(&saved.attachments[0]).unwrap(),
        "Original reference"
    );
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            assert!(this.importing.is_none());
            this.attach_paths(&first.id, &[reference.clone(), invalid], window, cx);
            assert!(
                !this.request_close(cx),
                "Closing waits for the pending reference"
            );
        })
    });
    visual.run_until_parked();
    visual.update(|_, cx| {
        view.update(cx, |this, _| {
            assert!(this.importing.is_none());
            assert!(
                !this.close_after_import,
                "An import failure keeps the window open for recovery"
            );
            assert!(this.error.as_ref().unwrap().contains("None of the files"));
        })
    });
    assert_eq!(
        store.session(&first.id).unwrap().attachments,
        saved.attachments
    );
    assert_eq!(
        std::fs::read_dir(dir.path().join("Attachments").join(&first.id))
            .unwrap()
            .count(),
        1,
        "Failed batch must remove its private copies without changing existing attachments"
    );
    assert_eq!(
        std::fs::read_to_string(&reference).unwrap(),
        "Original reference"
    );
    visual.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.attach_paths(&second.id, std::slice::from_ref(&reference), window, cx);
            assert!(!this.request_close(cx));
        })
    });
    visual.run_until_parked();
    assert!(
        cx.update(|cx| cx.windows().is_empty()),
        "Close completes after the reference is durable"
    );
    let reopened = Store::open(&dir.path().join("state.db")).unwrap();
    assert_eq!(reopened.session(&second.id).unwrap().attachments.len(), 1);
    assert_eq!(
        reopened.session(&first.id).unwrap().attachments,
        saved.attachments
    );
}

/// Real DirectX pixels from a hidden, unfocused window. No host connection or user data.
#[test]
#[cfg(windows)]
#[ignore = "Explicit visual review only; writes native renders without showing a window"]
fn theme_visual_capture() {
    capture_themes(false);
}

#[test]
#[cfg(windows)]
#[ignore = "Focused native loading/error captures; no foreground window or host connection"]
fn theme_transient_visual_capture() {
    capture_themes(true);
}

#[cfg(windows)]
fn capture_themes(transient: bool) {
    let output = PathBuf::from(std::env::var_os("FORGE_VISUAL_DIR").expect("FORGE_VISUAL_DIR"));
    std::fs::create_dir_all(&output).unwrap();
    let failures = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let observed = failures.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
            store.create(dir.path(), "").unwrap();
            let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
            let (handle, view) = gpui_kit::open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(1600.), px(1000.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Forge::new(dir.path().into(), store, runtime, window, cx)),
            )
            .unwrap();
            cx.spawn(async move |cx| {
                for (style, wide) in appearance::Style::ALL
                    .into_iter()
                    .map(|s| (s, false))
                    .chain([(appearance::Style::Tide, true)])
                    .filter(|(_, wide)| !transient || !wide)
                {
                    let setup = handle.update(cx, |_, window, cx| {
                        let wanted = if wide {
                            size(px(3438.), px(1385.))
                        } else {
                            size(px(1600.), px(1000.))
                        };
                        resize_without_activating(window, cx, wanted);
                        window.bounds_changed(cx);
                        view.update(cx, |this, cx| {
                            this.messages.clear();
                            this.result().update(cx, |result, _| result.preview = preview::Preview::default());
                            this.appearance["theme"] = json!("dark");
                            this.choose_style(style, cx);
                        });
                    });
                    if let Err(e) = setup {
                        failures.lock().unwrap().push(e.to_string());
                        break;
                    }
                    if transient {
                        for (state, loading) in [("loading", true), ("error", false)] {
                            let _ = handle.update(cx, |_, window, cx| view.update(cx, |this, cx| {
                                this.ready = loading;
                                this.busy = loading;
                                this.status = if loading { "Working…" } else { "Connection lost" }.into();
                                this.error = (!loading).then(|| "The connection to the service failed. Check your connection and reconnect to check the history before sending again; some of the work may already have been done.".into());
                                this.result().update(cx, |result, _| result.preview = preview::Preview::default());
                                this.result().update(cx, |result, cx| {
                                result.preview.title = "invite.html".into();
                                result.preview.reference = Some(dir.path().join("invite.html").to_string_lossy().into_owned());
                                result.preview.content = if loading { preview::Content::Loading } else { preview::Content::Error("Couldn't open invite.html. Check that the file still exists and use Refresh to try again.".into()) };
                                    cx.notify();
                                });
                                this.input.update(cx, |input, cx| input.set_value("I want to pick up where we left off.", window, cx));
                                cx.notify();
                            }));
                            for _ in 0..10 {
                                let _ = handle.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                                cx.background_executor().timer(Duration::from_millis(100)).await;
                            }
                            let path = output.join(format!("{}-{state}.png", style.id()));
                            let captured = handle.update(cx, |_, window, _| -> Result<()> {
                                window.render_to_image()?.save(path)?;
                                Ok(())
                            });
                            if let Err(error) = captured.and_then(|r| r) {
                                failures.lock().unwrap().push(error.to_string());
                            }
                        }
                        continue;
                    }
                    // Let asynchronous image decoding and the native atlas settle offscreen.
                    for _ in 0..10 {
                        let _ = handle.update(cx, |_, window, cx| window.draw(cx).clear(cx));
                        cx.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                    }
                    let path = output.join(format!(
                        "{}{}.png",
                        style.id(),
                        if wide { "-wide" } else { "" }
                    ));
                    let rendered = handle.update(cx, |_, window, _| -> Result<()> {
                        let pixels = window.render_to_image()?;
                        anyhow::ensure!(
                            pixels.width() >= 1000 && pixels.height() >= 700,
                            "Capture is unexpectedly small"
                        );
                        pixels.save(&path)?;
                        Ok(())
                    });
                    if let Err(e) = rendered.and_then(|r| r) {
                        failures.lock().unwrap().push(e.to_string());
                    }
                    if !wide {
                        let reference = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("design/materials/mare-glass.png");
                        let _ = handle.update(cx, |_, _, cx| view.update(cx, |this,cx| {
                            this.messages = [
                                Message { id: "visual-user".into(), role: Role::User, text: "Let's use this light as a reference for the creation.".into(), incomplete: false, images: vec![reference.to_string_lossy().into_owned()] },
                                Message { id: "visual-agent".into(), role: Role::Agent, text: "The light passes through the glass and gives the space depth. We can keep that atmosphere and let the content breathe.".into(), incomplete: false, images: vec![] },
                            ].map(Arc::new).into();
                            this.open_reference(&reference.to_string_lossy(),cx);
                        }));
                        for _ in 0..10 {
                            let _ = handle.update(cx, |_,window,cx|window.draw(cx).clear(cx));
                            cx.background_executor().timer(Duration::from_millis(100)).await;
                        }
                        let path = output.join(format!("{}-reference.png",style.id()));
                        let captured = handle.update(cx, |_,window,_| -> Result<()> { window.render_to_image()?.save(path)?; Ok(()) });
                        if let Err(e) = captured.and_then(|r|r) { failures.lock().unwrap().push(e.to_string()); }
                    }
                }
                drop(dir);
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    let failures = observed.lock().unwrap();
    assert!(failures.is_empty(), "{failures:?}");
}

/// Return to app: a reply streams through the production poll while the window is behind
/// other windows or minimized, then the window comes back. The window is shown off-screen
/// as a tool window without a taskbar button, never activated, with DWM transitions off;
/// activation is the platform's `WM_ACTIVATE` posted to this window only.
#[test]
#[cfg(windows)]
#[ignore = "Return-to-app timing; off-screen, never-activated window; requires a fresh FORGE_PERF_DIR and no host"]
fn native_return_to_app_shows_current_reply() -> Result<()> {
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::time::Instant;
    use windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetProcessTimes(
            process: isize,
            created: *mut u64,
            exited: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
    }
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: HWND,
            attribute: u32,
            value: *const core::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    let cpu_ms = || {
        let (mut created, mut exited, mut kernel, mut user) = (0, 0, 0, 0);
        // SAFETY: -1 is the current-process pseudo-handle; the outputs are live locals.
        unsafe {
            GetProcessTimes(
                -1,
                &raw mut created,
                &raw mut exited,
                &raw mut kernel,
                &raw mut user,
            )
        };
        (kernel + user) as f64 / 10_000.
    };
    let env = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let (runs, hidden_secs) = (
        env("FORGE_RETURN_RUNS", 6) as usize,
        env("FORGE_RETURN_SECONDS", 12),
    );
    let output = PathBuf::from(
        std::env::var_os("FORGE_PERF_DIR")
            .ok_or_else(|| anyhow::anyhow!("FORGE_PERF_DIR is required"))?,
    );
    anyhow::ensure!(
        output.is_absolute() && !output.exists(),
        "Use a fresh absolute fixture directory"
    );
    let (data, project) = (output.join("profile"), output.join("project"));
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(&project)?;
    let store = Arc::new(Store::open(&data.join("state.db"))?);
    store.create(&project, "Return to app")?;
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let history: Vec<Value> = (0..300).map(|i| json!({"method":"item/completed","params":{"item":{
        "type":"agentMessage", "id":format!("m{i}"), "text":format!("Message **{i}**: a creation being revised.\n\n- point\n- another")}}})).collect();
    let outcome = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Return-to-app check did not finish".into(),
    )));
    let observed = outcome.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let (handle, view) = gpui_kit::open_window(WindowOptions {
            show: false, focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(850.))))),
            ..Default::default()
        }, cx, |window, cx| cx.new(|cx| Forge::new(data, store, runtime, window, cx))).unwrap();
        let (tx, rx) = mpsc::channel::<Event>();
        let hwnd = handle.update(cx, |_, window, cx| {
            view.update(cx, |this, cx| {
                this.ready = true;
                for event in history { this.protocol_event(&event); }
                this.rx = Some(rx);
                this.publish(cx);
            });
            match raw_window_handle::HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
                Ok(raw_window_handle::RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as _),
                _ => panic!("No Win32 window handle"),
            }
        }).unwrap();
        // SAFETY: plain Win32 calls on this test's own live window handle.
        unsafe {
            let disabled: i32 = 1;
            // DWMWA_TRANSITIONS_FORCEDISABLED: no minimize/restore animation.
            DwmSetWindowAttribute(hwnd, 3, (&raw const disabled).cast(), 4);
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_TOOLWINDOW.0 as isize);
            let right = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), right + 400, 0, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW);
        }
        let activate = move |active: bool| {
            // SAFETY: posts the platform's activation message to this test's own window.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_ACTIVATE, WPARAM(usize::from(active)), LPARAM(0)) };
        };
        cx.spawn(async move |cx| {
            let check = async {
                let conversation = view.read_with(cx, |this, _| this.panes.as_ref().map(|p| p.conversation.clone())).ok_or("No conversation pane")?;
                let rendered = |cx: &mut AsyncApp| conversation.read_with(cx, |c, _| (c.renders, c.rendered, c.drawn));
                let shown = |cx: &mut AsyncApp| view.read_with(cx, |this, _| this.messages.last().map_or(0, |m| m.text.len()));
                cx.background_executor().timer(Duration::from_millis(1000)).await;
                if rendered(cx).0 == 0 { return Err("The shown window never rendered".to_string()); }
                // A person has used the window before switching away: pay first activation once.
                for active in [true, false] {
                    activate(active);
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                }
                let mut results: std::collections::BTreeMap<&str, Vec<Value>> = Default::default();
                for run in 0..runs * 2 {
                    let state = if run % 2 == 0 { "behind" } else { "minimized" };
                    if state == "minimized" {
                        // SAFETY: minimizes this test's own window without activating anything.
                        let _ = unsafe { ShowWindow(hwnd, SW_SHOWMINNOACTIVE) };
                    }
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    // SAFETY: reads this test's own window state.
                    if (state == "minimized") != unsafe { IsIconic(hwnd) }.as_bool() { return Err(format!("{state}: window state not reached")); }
                    // The agent feed: ~33-byte deltas every 10 ms through the production channel and 60 ms poll.
                    let (sent, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
                    let feed = std::thread::spawn({
                        let (tx, sent, stop, id) = (tx.clone(), sent.clone(), stop.clone(), format!("reply-{run}"));
                        move || {
                            let mut n = 0;
                            while !stop.load(Relaxed) {
                                // Paragraphs of ~10 deltas, so a long reply splits into rows as real markdown does.
                                let delta = format!("Token {n:05} of a long **reply**.{}", if n % 10 == 9 { "\n\n" } else { " " });
                                let len = delta.len();
                                if tx.send(Event::Protocol(json!({"method":"item/agentMessage/delta","params":{"itemId":id,"delta":delta}}))).is_err() { break; }
                                sent.fetch_add(len, Relaxed);
                                n += 1;
                                std::thread::sleep(Duration::from_millis(10));
                            }
                        }
                    });
                    let (cpu, wall, renders) = (cpu_ms(), Instant::now(), rendered(cx).0);
                    cx.background_executor().timer(Duration::from_secs(hidden_secs)).await;
                    let hidden_cpu_pct = (cpu_ms() - cpu) / wall.elapsed().as_secs_f64() / 10.;
                    let hidden_renders = rendered(cx).0 - renders;
                    // SAFETY: reads this test's own window state.
                    let iconic = unsafe { IsIconic(hwnd) }.as_bool();
                    // The moment of return: what the model holds and what the last frame showed.
                    let (model, before) = (shown(cx), rendered(cx).1);
                    let backlog = sent.load(Relaxed).saturating_sub(model);
                    let t0 = Instant::now();
                    if state == "minimized" {
                        // SAFETY: restores this test's own window without activating it.
                        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
                    }
                    activate(true);
                    let mut first = None;
                    while t0.elapsed() < Duration::from_secs(2) {
                        if let (_, Some((at, len)), Some(drawn)) = rendered(cx) && at > t0 && drawn > at {
                            first = Some(((at - t0).as_secs_f64() * 1000., (drawn - t0).as_secs_f64() * 1000., len));
                            break;
                        }
                        cx.background_executor().timer(Duration::from_millis(1)).await;
                    }
                    stop.store(true, Relaxed);
                    feed.join().map_err(|_| "Feed thread panicked")?;
                    let (render_ms, frame_done_ms, first_len) = first.ok_or(format!("{state}: no frame within 2 s of return"))?;
                    let (before_at, before_len) = before.ok_or("No frame before return")?;
                    // The first frame drawn after return holds everything applied before it. Behind other
                    // windows the compositor meanwhile shows the last frame drawn while hidden (lag reported).
                    let current = first_len >= model;
                    results.entry(state).or_default().push(json!({
                        "first_frame_render_ms": render_ms, "first_frame_presented_ms": frame_done_ms,
                        "first_frame_len": first_len, "model_len_at_return": model, "last_frame_lag_bytes_at_return": (hidden_renders > 0).then(|| model.saturating_sub(before_len)),
                        "last_frame_age_ms_at_return": (t0 - before_at).as_secs_f64() * 1000., "unpolled_bytes_at_return": backlog,
                        "content_current": current, "iconic_at_return": iconic, "hidden_cpu_pct_of_core": hidden_cpu_pct, "hidden_renders": hidden_renders,
                    }));
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                    if shown(cx) != sent.load(Relaxed) { return Err(format!("{state}: reply not applied intact")); }
                    activate(false);
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                }
                let summary: serde_json::Map<String, Value> = results.iter().map(|(state, runs)| {
                    let stat = |key: &str| { let mut v: Vec<f64> = runs.iter().map(|r| r[key].as_f64().unwrap_or(0.)).collect(); v.sort_by(f64::total_cmp); json!({"median": v[v.len() / 2], "max": v[v.len() - 1]}) };
                    ((*state).to_string(), json!({
                        "n": runs.len(), "content_current": runs.iter().filter(|r| r["content_current"] == true).count(),
                        "first_frame_render_ms": stat("first_frame_render_ms"), "first_frame_presented_ms": stat("first_frame_presented_ms"),
                        "hidden_cpu_pct_of_core": stat("hidden_cpu_pct_of_core"), "hidden_renders": stat("hidden_renders"),
                        "last_frame_age_ms_at_return": stat("last_frame_age_ms_at_return"), "runs": runs,
                    }))
                }).collect();
                let metrics = json!({
                    "scope": format!("Off-screen 1280x850 tool window, never activated, DWM transitions off; 300-message history; per run a markdown reply streams as ~33-byte deltas every 10 ms (a paragraph per 10) through the production channel and 60 ms poll for {hidden_secs} s behind or minimized, then SW_SHOWNOACTIVATE (minimized) and a posted WM_ACTIVATE. Render times are when the conversation pane rendered; 'done' is the first main-thread turn after that frame was drawn and presented (the compositor shows it at the next vsync). CPU is process-wide."),
                    "states": summary,
                });
                std::fs::write(output.join("metrics.json"), serde_json::to_vec_pretty(&metrics).unwrap()).map_err(|e| e.to_string())?;
                eprintln!("{metrics}");
                for (state, runs) in &results {
                    if runs.iter().any(|r| r["content_current"] != true) { return Err(format!("{state}: a stale frame was shown on return")); }
                }
                Ok(())
            }.await;
            *outcome.lock().unwrap() = check;
            cx.update(|cx| cx.quit());
        }).detach();
    });
    observed
        .lock()
        .unwrap()
        .clone()
        .map_err(|e| anyhow::anyhow!(e))
}

/// Median and max of a sample, as reported by the measured checks.
fn median_max(values: &[f64]) -> Value {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    json!({"median": v[v.len() / 2], "max": v[v.len() - 1], "n": v.len()})
}

/// The Win32 handle of a window, to prove a measured window never became visible.
#[cfg(windows)]
fn hwnd_of(window: &Window) -> windows::Win32::Foundation::HWND {
    match raw_window_handle::HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(raw_window_handle::RawWindowHandle::Win32(h)) => {
            windows::Win32::Foundation::HWND(h.hwnd.get() as _)
        }
        _ => panic!("No Win32 window handle"),
    }
}

/// Sizes a test window without activating it. `Window::resize` calls `SetWindowPos`
/// without `SWP_NOACTIVATE`, so a hidden test window became its thread's active window,
/// and the foreground window when the test was started from the foreground app: the
/// maintainer's typing then landed in its composer (401 of 400 in the streaming check).
pub(crate) fn resize_without_activating(window: &mut Window, cx: &App, size: Size<Pixels>) {
    #[cfg(windows)]
    {
        use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};
        let hwnd = hwnd_of(window);
        let scale = window.scale_factor();
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        // SAFETY: reads this test's own live window rectangles into locals.
        unsafe {
            GetWindowRect(hwnd, &raw mut outer).expect("window rectangle");
            GetClientRect(hwnd, &raw mut inner).expect("client rectangle");
        }
        let frame = |px: Pixels, outer: i32, inner: i32| {
            (f32::from(px) * scale).round() as i32 + outer - inner
        };
        let width = frame(size.width, outer.right - outer.left, inner.right);
        let height = frame(size.height, outer.bottom - outer.top, inner.bottom);
        // After the current update, as `Window::resize` does: the size message re-enters GPUI.
        cx.foreground_executor()
            .spawn(async move {
                let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
                // SAFETY: resizes this test's own window; the handle outlives the app run.
                let _ = unsafe { SetWindowPos(hwnd, None, 0, 0, width, height, flags) };
            })
            .detach();
    }
    #[cfg(not(windows))]
    {
        let _ = cx;
        window.resize(size);
    }
}

/// Whether this thread's active window or the system foreground window is one of ours.
#[cfg(windows)]
fn own_window_is_active() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetActiveWindow() -> isize;
    }
    // SAFETY: reads this thread's active window.
    (unsafe { GetActiveWindow() }) != 0 || own_window_is_foreground()
}

/// Whether a window of this test process is the foreground window (the user's own
/// window changes are not ours to judge).
#[cfg(windows)]
fn own_window_is_foreground() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut process = 0;
    // SAFETY: reads the foreground window's owning process id into a live local.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut process)) };
    process == std::process::id()
}

/// Startup path with a large profile against an empty one: Store open and list, the
/// window and `Forge::new`, the last conversation's history parsed and applied as the
/// host's `Ready` event does, and the first full draw of its tail. Hidden window, never
/// shown or focused. Process start to window and the agent connection are not included.
#[test]
#[cfg(windows)]
#[ignore = "Startup timing; hidden window; requires a fresh FORGE_PERF_DIR and no host"]
fn native_large_profile_startup_is_fast() -> Result<()> {
    use std::time::Instant;
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    let runs = std::env::var("FORGE_STARTUP_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(12usize);
    let output = PathBuf::from(
        std::env::var_os("FORGE_PERF_DIR")
            .ok_or_else(|| anyhow::anyhow!("FORGE_PERF_DIR is required"))?,
    );
    anyhow::ensure!(
        output.is_absolute() && !output.exists(),
        "Use a fresh absolute fixture directory"
    );
    let reference = output.join("reference.png");
    std::fs::create_dir_all(&output)?;
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("design/materials/mare-glass.png"),
        &reference,
    )?;
    let profile = |name: &str, conversations: usize| -> Result<PathBuf> {
        let data = output.join(name);
        let store = Store::open(&data.join("state.db"))?;
        for c in 0..conversations {
            let root = data.join(format!("project-{c}"));
            std::fs::create_dir_all(&root)?;
            store.create(&root, &format!("Creation {c}"))?;
        }
        Ok(data)
    };
    let (large, empty) = (profile("large", 200)?, profile("empty", 1)?);
    // The most recent conversation: 1,000 turns (2,000 messages), some replies ~14 KB of
    // markdown with a code block, one image on every 25th prompt.
    let long = |i: usize| {
        let mut text = format!("## Reply {i}\n\n");
        for p in 0..80 {
            text += &format!(
                "Paragraph {p} of reply {i}: a **creation** being revised, with `code` and a [link](https://example.com), long enough to wrap over several lines.\n\n"
            );
        }
        text + "```rust\nlet value = compute();\n```\n"
    };
    let image = reference.to_string_lossy().into_owned();
    let turns: Vec<Value> = (0..1000)
        .map(|t| {
            let mut prompt = vec![json!({"type":"text","text":format!("Please revise part {t}.")})];
            if t % 25 == 0 {
                prompt.push(json!({"type":"localImage","path":image}));
            }
            let reply = if t % 20 == 19 {
                long(t)
            } else {
                format!("Message **{t}**: a creation being revised.\n\n- point\n- another")
            };
            json!({"status":"completed","itemsView":"full","items":[
                {"type":"userMessage","id":format!("u{t}"),"content":prompt},
                {"type":"agentMessage","id":format!("a{t}"),"text":reply}]})
        })
        .collect();
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let outcome = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Startup check did not finish".into(),
    )));
    let observed = outcome.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        // The app quits when its last window closes; this hidden one keeps it alive between runs.
        let _anchor = gpui_kit::open_window(WindowOptions { show: false, focus: false, ..Default::default() }, cx, |_, cx| cx.new(|_| gpui::Empty)).unwrap();
        cx.spawn(async move |cx| {
            let check = async {
                let mut results: std::collections::BTreeMap<&str, Vec<Value>> = Default::default();
                // Run 0 pays the process's one-time renderer and font setup and is not reported.
                for run in 0..=runs {
                    let order = if run % 2 == 0 { ["large", "empty"] } else { ["empty", "large"] };
                    for kind in if run == 0 { ["empty", "empty"] } else { order } {
                        let data = if kind == "large" { large.clone() } else { empty.clone() };
                        let start = Instant::now();
                        let store = Arc::new(Store::open(&data.join("state.db")).map_err(|e| e.to_string())?);
                        let works = store.list().map_err(|e| e.to_string())?;
                        let store_ms = start.elapsed().as_secs_f64() * 1000.;
                        let step = Instant::now();
                        let (handle, view) = cx.update(|cx| gpui_kit::open_window(WindowOptions {
                            show: false, focus: false,
                            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(850.))))),
                            ..Default::default()
                        }, cx, |window, cx| cx.new(|cx| Forge::new(data, store, runtime.clone(), window, cx)))).map_err(|e| e.to_string())?;
                        let window_ms = step.elapsed().as_secs_f64() * 1000.;
                        let step = Instant::now();
                        let history = if kind == "large" && works.len() == 200 {
                            forge_desktop::history::messages_from_turns(&turns).map_err(|e| e.to_string())?
                        } else { vec![] };
                        let parse_ms = step.elapsed().as_secs_f64() * 1000.;
                        let tail = history.last().map_or(0, |m| m.text.len());
                        let step = Instant::now();
                        let (hwnd, apply_ms, draw_ms) = handle.update(cx, |_, window, cx| {
                            view.update(cx, |this, cx| {
                                let (tx, rx) = mpsc::channel();
                                let _ = tx.send(Event::Ready { thread: "startup".into(), messages: history });
                                this.rx = Some(rx);
                                this.poll();
                                this.publish(cx);
                            });
                            let apply_ms = step.elapsed().as_secs_f64() * 1000.;
                            let draw = Instant::now();
                            window.draw(cx).clear(cx);
                            (hwnd_of(window), apply_ms, draw.elapsed().as_secs_f64() * 1000.)
                        }).map_err(|e| e.to_string())?;
                        let draw_start = Instant::now() - Duration::from_secs_f64(draw_ms / 1000.);
                        let conversation = view.read_with(cx, |this, _| this.panes.as_ref().map(|p| p.conversation.clone())).ok_or("No conversation pane")?;
                        let mut presented = None;
                        while step.elapsed() < Duration::from_secs(5) {
                            if let Some(at) = conversation.read_with(cx, |c, _| c.drawn) && at > draw_start {
                                presented = Some(at);
                                break;
                            }
                            cx.background_executor().timer(Duration::from_millis(1)).await;
                        }
                        let presented_ms = presented.map_or(f64::NAN, |at| (at - start).as_secs_f64() * 1000.);
                        let shown = conversation.read_with(cx, |c, _| c.rendered.map_or(0, |r| r.1));
                        if shown != tail { return Err(format!("{kind}: first draw showed {shown} bytes of the tail, expected {tail}")); }
                        // SAFETY: reads this test's own window state.
                        if unsafe { IsWindowVisible(hwnd) }.as_bool() || own_window_is_foreground() {
                            return Err(format!("{kind}: the measured window became visible or took focus"));
                        }
                        let total_ms = start.elapsed().as_secs_f64() * 1000.;
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                        if run > 0 {
                            results.entry(kind).or_default().push(json!({
                                "store_open_and_list_ms": store_ms, "window_and_forge_new_ms": window_ms,
                                "history_parse_ms": parse_ms, "history_apply_ms": apply_ms,
                                "first_draw_ms": draw_ms, "presented_ms": presented_ms, "total_ms": total_ms,
                            }));
                        }
                    }
                }
                let summary: serde_json::Map<String, Value> = results.iter().map(|(kind, rows)| {
                    let stat = |key: &str| median_max(&rows.iter().map(|r| r[key].as_f64().unwrap_or(f64::NAN)).collect::<Vec<_>>());
                    ((*kind).to_string(), json!({
                        "n": rows.len(), "store_open_and_list_ms": stat("store_open_and_list_ms"),
                        "window_and_forge_new_ms": stat("window_and_forge_new_ms"), "history_parse_ms": stat("history_parse_ms"),
                        "history_apply_ms": stat("history_apply_ms"), "first_draw_ms": stat("first_draw_ms"),
                        "presented_ms": stat("presented_ms"), "total_ms": stat("total_ms"), "runs": rows,
                    }))
                }).collect();
                let metrics = json!({
                    "scope": "Hidden 1280x850 window, never shown or focused, optimized test binary. Per run: Store::open + list on a warm database, open_window + Forge::new, history parsed from 1,000 turns and applied as the host's Ready event, first full draw of the tail, presented. Excludes process start to window, the agent host and thread resume. 200 conversations, last one 2,000 messages with long replies and 40 images, against one empty conversation; interleaved, run 0 unreported.",
                    "profiles": summary,
                });
                std::fs::write(output.join("metrics.json"), serde_json::to_vec_pretty(&metrics).unwrap()).map_err(|e| e.to_string())?;
                eprintln!("{metrics}");
                Ok(())
            }.await;
            *outcome.lock().unwrap() = check;
            cx.update(|cx| cx.quit());
        }).detach();
    });
    observed
        .lock()
        .unwrap()
        .clone()
        .map_err(|e| anyhow::anyhow!(e))
}

/// Preview latency: an HTML deliverable opened to WebView2 content ready, and a file save
/// to the refreshed content, as the page itself reports it. Hidden window, never shown.
#[test]
#[cfg(windows)]
#[ignore = "Preview latency; hidden window; requires a fresh FORGE_PERF_DIR and no host"]
fn native_preview_latency_is_fast() -> Result<()> {
    use std::time::Instant;
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    configure_native_renderer();
    let runs = std::env::var("FORGE_PREVIEW_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8usize);
    // Time between the agent's first edit of the HTML file and the preview opening.
    let lead = Duration::from_millis(
        std::env::var("FORGE_PREVIEW_LEAD_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
    );
    let output = PathBuf::from(
        std::env::var_os("FORGE_PERF_DIR")
            .ok_or_else(|| anyhow::anyhow!("FORGE_PERF_DIR is required"))?,
    );
    anyhow::ensure!(
        output.is_absolute() && !output.exists(),
        "Use a fresh absolute fixture directory"
    );
    std::fs::create_dir_all(&output)?;
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    #[repr(C)]
    struct Counters {
        cb: u32,
        faults: u32,
        sizes: [usize; 9],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, cb: u32) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }
    // WebView2 processes descending from this test process: (count, private MiB, working set MiB).
    let browsers = || -> Result<(usize, f64, f64), String> {
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };
        let mut all = vec![];
        // SAFETY: test-only process listing into an owned, sized entry; the snapshot is closed below.
        unsafe {
            let snapshot =
                CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|e| e.to_string())?;
            let mut entry = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut next = Process32FirstW(snapshot, &raw mut entry);
            while next.is_ok() {
                let name = String::from_utf16_lossy(&entry.szExeFile);
                if name
                    .trim_end_matches('\0')
                    .eq_ignore_ascii_case("msedgewebview2.exe")
                {
                    all.push((entry.th32ProcessID, entry.th32ParentProcessID));
                }
                next = Process32NextW(snapshot, &raw mut entry);
            }
            let _ = windows::Win32::Foundation::CloseHandle(snapshot);
        }
        let mut tree = vec![std::process::id()];
        while let Some(&(pid, _)) = all
            .iter()
            .find(|(pid, parent)| tree.contains(parent) && !tree.contains(pid))
        {
            tree.push(pid);
        }
        let (mut private, mut working) = (0., 0.);
        for &pid in &tree[1..] {
            let mut c = Counters {
                cb: size_of::<Counters>() as u32,
                faults: 0,
                sizes: [0; 9],
            };
            // SAFETY: a query-only handle to a listed process, closed below; `c` is a live local of `cb` bytes.
            unsafe {
                let process = OpenProcess(0x1000 | 0x0010, 0, pid);
                if process != 0 {
                    K32GetProcessMemoryInfo(process, &raw mut c, c.cb);
                    CloseHandle(process);
                }
            }
            private += c.sizes[8] as f64 / 1_048_576.;
            working += c.sizes[1] as f64 / 1_048_576.;
        }
        Ok((tree.len() - 1, private, working))
    };
    // Time the agent's turn runs before it edits the page.
    let turn = Duration::from_millis(
        std::env::var("FORGE_PREVIEW_TURN_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(300),
    );
    let outcome = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Preview latency check did not finish".into(),
    )));
    let observed = outcome.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        // The app quits when its last window closes; this hidden one keeps it alive between runs.
        let _anchor = gpui_kit::open_window(WindowOptions { show: false, focus: false, ..Default::default() }, cx, |_, cx| cx.new(|_| gpui::Empty)).unwrap();
        cx.spawn(async move |cx| {
            let check = async {
                let (mut opened, mut refreshed, mut turn_browsers) = (vec![], vec![], vec![]);
                for run in 0..runs {
                    let data = output.join(format!("data-{run}"));
                    let project = output.join(format!("project-{run}"));
                    std::fs::create_dir_all(&project).map_err(|e| e.to_string())?;
                    let html = project.join("index.html");
                    let page = |text: &str| format!("<!doctype html><title>Ready</title><h1>{text}</h1><script>document.title='Running'</script>");
                    std::fs::write(&html, page("First")).map_err(|e| e.to_string())?;
                    let store = Arc::new(Store::open(&data.join("state.db")).map_err(|e| e.to_string())?);
                    store.create(&project, "Preview latency").map_err(|e| e.to_string())?;
                    let (handle, view) = cx.update(|cx| gpui_kit::open_window(WindowOptions {
                        show: false, focus: false,
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(1600.), px(1000.))))),
                        ..Default::default()
                    }, cx, |window, cx| cx.new(|cx| Forge::new(data, store, runtime.clone(), window, cx)))).map_err(|e| e.to_string())?;
                    handle.update(cx, |_, window, cx| {
                        resize_without_activating(window, cx, size(px(1600.), px(1000.)));
                        window.bounds_changed(cx);
                        window.draw(cx).clear(cx);
                    }).map_err(|e| e.to_string())?;
                    // The agent edits a file Forge previews without WebView2, then the HTML page.
                    let edit = async |cx: &mut AsyncApp, file: &str, wait: Duration| -> Result<(), String> {
                        let path = project.join(file).to_string_lossy().into_owned();
                        handle.update(cx, |_, _, cx| view.update(cx, |this, cx| {
                            this.protocol_event(&json!({"method":"turn/started","params":{"turn":{"id":"turn"}}}));
                            this.protocol_event(&json!({"method":"forge/toolActivity","params":{"toolCallId":file,"kind":"edit","locations":[{"path":path}],"status":"in_progress"}}));
                            this.follow_preview(cx);
                        })).map_err(|e| e.to_string())?;
                        let since = Instant::now();
                        while since.elapsed() < wait {
                            handle.update(cx, |_, window, cx| window.draw(cx).clear(cx)).map_err(|e| e.to_string())?;
                            cx.background_executor().timer(Duration::from_millis(16)).await;
                        }
                        Ok(())
                    };
                    for _ in 0..20 {
                        handle.update(cx, |_, window, cx| window.draw(cx).clear(cx)).map_err(|e| e.to_string())?;
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                    }
                    let idle = browsers()?.0;
                    if run == 0 && idle != 0 { return Err(format!("WebView2 started before any agent turn: {idle} processes")); }
                    edit(cx, "note.txt", turn).await?;
                    let (count, private, working) = browsers()?;
                    turn_browsers.push(json!({"processes": count, "private_mib": private, "working_set_mib": working}));
                    if std::env::var_os("FORGE_PREVIEW_TURN_END").is_some() {
                        // The turn ends without a preview; the page is edited in the next turn.
                        handle.update(cx, |_, _, cx| view.update(cx, |this, cx| {
                            this.protocol_event(&json!({"method":"turn/completed","params":{"turn":{"status":"completed"}}}));
                            this.follow_preview(cx);
                        })).map_err(|e| e.to_string())?;
                        // The slowest frame after the turn ends: releasing the warm browser must not land in one.
                        let (mut slowest, mut release) = (0f64, None);
                        for _ in 0..90 {
                            let frame = Instant::now();
                            let released = handle.update(cx, |_, window, cx| {
                                let warm = |cx: &App| matches!(view.read(cx).result().read(cx).warmup, preview::Warmup::Ready(_));
                                let before = warm(cx);
                                window.draw(cx).clear(cx);
                                before && !warm(cx)
                            }).map_err(|e| e.to_string())?;
                            let ms = frame.elapsed().as_secs_f64() * 1000.;
                            slowest = slowest.max(ms);
                            if released { release = Some(ms); }
                            cx.background_executor().timer(Duration::from_millis(16)).await;
                        }
                        let mut left = browsers()?;
                        let since = Instant::now();
                        while left.0 != 0 && since.elapsed() < Duration::from_secs(10) {
                            cx.background_executor().timer(Duration::from_millis(100)).await;
                            left = browsers()?;
                        }
                        let (count, private, working) = left;
                        if count != 0 { return Err(format!("{count} WebView2 processes left 10 s after the turn ended")); }
                        turn_browsers.push(json!({"after_turn": true, "processes": count, "private_mib": private, "working_set_mib": working, "slowest_frame_ms": slowest, "release_frame_ms": release}));
                    }
                    edit(cx, "index.html", lead).await?;
                    // Draws as the compositor would, asks the page what it shows, and returns when it is `expected`.
                    let until_shown = async |cx: &mut AsyncApp, expected: &str, since: Instant| -> Result<f64, String> {
                        while since.elapsed() < Duration::from_secs(10) {
                            let (tx, rx) = mpsc::channel();
                            handle.update(cx, |_, window, cx| {
                                window.draw(cx).clear(cx);
                                if let preview::Content::Error(message) = &view.read(cx).preview(cx).content { panic!("{message}"); }
                                if let Some(browser) = &view.read(cx).preview(cx).browser {
                                    let _ = browser.read(cx).evaluate_script_with_callback(
                                        "document.querySelector('h1')?.textContent + '|' + document.title",
                                        move |value| { let _ = tx.send((value, Instant::now())); },
                                    );
                                }
                            }).map_err(|e| e.to_string())?;
                            cx.background_executor().timer(Duration::from_millis(8)).await;
                            if let Ok((value, at)) = rx.try_recv() && value.trim_matches('"') == format!("{expected}|Running") {
                                return Ok((at - since).as_secs_f64() * 1000.);
                            }
                        }
                        Err(format!("The preview never showed {expected}"))
                    };
                    let t0 = Instant::now();
                    handle.update(cx, |_, _, cx| view.update(cx, |this, cx| this.open_reference(&html.to_string_lossy(), cx))).map_err(|e| e.to_string())?;
                    let open_ms = until_shown(cx, "First", t0).await?;
                    // A person saves later than the 600 ms refresh spacing.
                    cx.background_executor().timer(Duration::from_millis(800)).await;
                    let t1 = Instant::now();
                    std::fs::write(&html, page("Revised")).map_err(|e| e.to_string())?;
                    let refresh_ms = until_shown(cx, "Revised", t1).await?;
                    let probe = handle.update(cx, |_, window, cx| {
                        use wry::WebViewExtWindows;
                        let browser = view.read(cx).preview(cx).browser.as_ref().unwrap().read(cx);
                        let mut child = windows::Win32::Foundation::HWND::default();
                        // SAFETY: test-only probe of this window and its preview child.
                        unsafe {
                            browser.controller().ParentWindow(&raw mut child).ok();
                            (IsWindowVisible(hwnd_of(window)).as_bool(), IsWindowVisible(child).as_bool(), own_window_is_foreground())
                        }
                    }).map_err(|e| e.to_string())?;
                    if probe != (false, false, false) { return Err(format!("The preview window became visible or took focus (window, child, foreground changed): {probe:?}")); }
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                    opened.push(open_ms);
                    refreshed.push(refresh_ms);
                }
                let metrics = json!({
                    "scope": "Hidden 1600x1000 window, never shown or focused, optimized test binary, a new window and WebView2 per run in one process (run 0 also creates the WebView2 environment). Run 0 first checks that no WebView2 process runs before any agent turn. Then a turn starts and edits note.txt, turn_ms later the WebView2 processes are measured (browsers_before_page) and index.html is edited, lead_ms before the open. Open: open_reference of an existing HTML file to the page reporting its heading and script-set title. Refresh: file save (800 ms after open) to the page reporting the new heading, through the file watcher, the 600 ms refresh spacing and a reload. Sampled every ~8 ms.",
                    "turn_ms": turn.as_millis(), "browsers_before_page": turn_browsers, "lead_ms": lead.as_millis(), "open_ms": median_max(&opened), "refresh_ms": median_max(&refreshed),
                    "open_runs": opened, "refresh_runs": refreshed,
                });
                std::fs::write(output.join("metrics.json"), serde_json::to_vec_pretty(&metrics).unwrap()).map_err(|e| e.to_string())?;
                eprintln!("{metrics}");
                Ok(())
            }.await;
            *outcome.lock().unwrap() = check;
            cx.update(|cx| cx.quit());
        }).detach();
    });
    observed
        .lock()
        .unwrap()
        .clone()
        .map_err(|e| anyhow::anyhow!(e))
}

#[gpui_kit::test]
fn queued_drafts_are_flushed_before_switching_and_closing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&dir.path().join("state.db")).unwrap());
    let other = store.create(dir.path(), "Other").unwrap();
    let work = store.create(dir.path(), "Typed").unwrap();
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    cx.update(gpui_kit::init);
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let forge = cx.new(|cx| Forge::new(dir.path().into(), store.clone(), runtime, window, cx));
        view = Some(forge.clone());
        gpui_kit::base::Root::new(forge, window, cx)
    });
    let view = view.unwrap();
    let typed = |text: &'static str, visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.input.update(cx, |input, cx| {
                    input.set_value(text, window, cx);
                    cx.emit(InputEvent::Change);
                });
            })
        });
    };
    // The background writer never runs here: nothing parks until the checks.
    typed("Before switching", visual);
    assert_eq!(store.session(&work.id).unwrap().draft, "");
    visual.update(|window, cx| view.update(cx, |this, cx| this.select(other.clone(), window, cx)));
    assert_eq!(store.session(&work.id).unwrap().draft, "Before switching");
    typed("Before closing", visual);
    assert!(visual.update(|_, cx| view.update(cx, |this, cx| this.request_close(cx))));
    assert_eq!(store.session(&other.id).unwrap().draft, "Before closing");
    visual.run_until_parked();
    assert_eq!(store.session(&work.id).unwrap().draft, "Before switching");
    assert_eq!(store.session(&other.id).unwrap().draft, "Before closing");
    // Right after an acknowledged send the composer's old text stays out, but a
    // keystroke queued since is still written on close.
    visual.update(|_, cx| view.update(cx, |this, _| this.clear_draft = true));
    typed("Typed after sending", visual);
    assert!(visual.update(|_, cx| view.update(cx, |this, cx| this.request_close(cx))));
    assert_eq!(
        store.session(&other.id).unwrap().draft,
        "Typed after sending"
    );
    // Quitting the app writes what is still queued.
    visual.update(|_, cx| view.update(cx, |this, _| this.clear_draft = false));
    typed("Typed before quitting", visual);
    cx.quit();
    assert_eq!(
        store.session(&other.id).unwrap().draft,
        "Typed before quitting"
    );
}
