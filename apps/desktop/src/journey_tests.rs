//! The same native journey with controlled host events or the real signed-in host.
use super::*;
use anyhow::{anyhow, ensure};
use core::prelude::v1::test;
use serde_json::{Value, json};

const CREATE: &str = "In this folder, create index.html, a fictional neighborhood meeting page. Use an h1 saying Neighborhood meeting and the time 6:30 PM. Relative CSS in style.css; h1 color rgb(34, 68, 102). A Confirm attendance button must write Attendance confirmed into an element with id status, using local JavaScript. Create note.txt containing Fictional example. Describe in one sentence in the chat the shape and colors of the attached image. Record the delivery in Forge with index.html and note.txt. Do not publish, do not open apps, do not use the network, and do not change files outside this folder.";
const REVISE: &str = "Revise the same files: change the h1 to Readers' meeting, the time to 8:00 PM and the h1 color to rgb(88, 44, 120). Keep the button working and keep note.txt byte for byte. Remove the previous title and time. Update the agreement and record the delivery in Forge with the same paths. Do not publish or open apps.";

#[test]
#[cfg(windows)]
#[ignore = "Native GPUI/WebView2 journey with controlled host events; no model usage"]
fn creation_revision_image_and_preview() -> Result<()> {
    run(false)
}

#[test]
#[cfg(windows)]
#[ignore = "Explicit LiveJourney opt-in: two real model turns, native UI and WebView2"]
fn creation_revision_image_and_preview_live() -> Result<()> {
    run(true)
}

async fn wait_until(
    cx: &mut AsyncApp,
    label: &str,
    seconds: u64,
    mut check: impl FnMut(&mut AsyncApp) -> Result<bool>,
) -> Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(seconds);
    loop {
        if check(cx)? {
            return Ok(());
        }
        ensure!(std::time::Instant::now() < deadline, "Timed out: {label}");
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
    }
}

fn healthy(app: &Forge) -> Result<()> {
    if let Some(error) = &app.error {
        return Err(anyhow!(error.clone()));
    }
    ensure!(
        app.permission.is_empty(),
        "Host requested permission; automation did not grant it"
    );
    ensure!(
        app.question.is_empty() && !app.reply_requested,
        "Host requested a decision; journey cannot proceed unattended"
    );
    ensure!(
        app.login.is_none(),
        "Host requires sign-in; no model journey was verified"
    );
    Ok(())
}

struct Fixture {
    commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    events: mpsc::Sender<Event>,
    items: Vec<Value>,
}

impl Fixture {
    fn submit(&mut self, store: &Store, work: &Work, step: usize, prompt: &str) -> Result<()> {
        let Command::Send { text, .. } = self.commands.try_recv()? else {
            return Err(anyhow!("Expected Send"));
        };
        ensure!(
            text == prompt && self.commands.try_recv().is_err(),
            "Wrong or duplicate submission"
        );
        let session = store.session(&work.id)?;
        let input = forge_desktop::attachments::input(&text, &session.attachments)?;
        ensure!(
            input.iter().filter(|p| p["type"] == "localImage").count() == usize::from(step == 0),
            "Wrong image input count"
        );
        let item = json!({"id":format!("user-{step}"),"type":"userMessage","content":input});
        self.items.push(item.clone());
        store.update_session(&work.id, |s| {
            s.draft.clear();
            s.attachments.clear();
            s.pending = None;
            Ok(())
        })?;
        self.events.send(Event::Sent)?;
        self.events.send(Event::Protocol(
            json!({"method":"turn/started","params":{"turn":{"id":format!("turn-{step}")}}}),
        ))?;
        self.events.send(Event::Protocol(
            json!({"method":"item/completed","params":{"item":item}}),
        ))?;
        self.events.send(Event::Protocol(json!({"method":"item/agentMessage/delta","params":{"itemId":format!("agent-{step}"),"delta":"Preparing the page."}})))?;
        let root = Path::new(&work.root);
        let (title, time, color) = if step == 0 {
            ("Neighborhood meeting", "6:30 PM", "34, 68, 102")
        } else {
            ("Readers' meeting", "8:00 PM", "88, 44, 120")
        };
        std::fs::write(
            root.join("style.css"),
            format!("h1 {{ color: rgb({color}); }}"),
        )?;
        std::fs::write(
            root.join("index.html"),
            format!(
                "<!doctype html><html lang='en'><meta charset='utf-8'><link rel='stylesheet' href='style.css'><h1>{title}</h1><p>{time}</p><button onclick=\"document.getElementById('status').textContent='Attendance confirmed'\">Confirm attendance</button><p id='status'></p></html>"
            ),
        )?;
        if step == 0 {
            std::fs::write(root.join("note.txt"), "Fictional example")?;
        }
        Ok(())
    }

    fn complete(&mut self, store: &Store, work: &Work, step: usize) -> Result<()> {
        let current = store.read(&work.id)?;
        store.tool(&work.id, &json!({"operation":"deliver","revision":current.revision,
            "objective":if step == 0 {"Neighborhood meeting at 6:30 PM"} else {"Readers' meeting at 8:00 PM"},
            "done_when":["Working page and confirmation"],
            "delivery":{"summary":"Page ready", "observations":["Controlled test fixture"], "artifacts":["index.html","note.txt"]}}))?;
        let item = json!({"type":"agentMessage","id":format!("agent-{step}"),"text":"Blue circle on a red background. Page ready."});
        self.items.push(item.clone());
        self.events.send(Event::Protocol(
            json!({"method":"item/completed","params":{"item":item}}),
        ))?;
        self.events.send(Event::Protocol(
            json!({"method":"turn/completed","params":{"turn":{"status":"completed"}}}),
        ))?;
        Ok(())
    }
}

fn run(live: bool) -> Result<()> {
    if live {
        ensure!(
            std::env::var("FORGE_LIVE_JOURNEY").as_deref() == Ok("1"),
            "Use the runner's explicit LiveJourney area"
        );
    }
    configure_native_renderer();
    let directory = tempfile::tempdir()?;
    let data = directory.path().to_owned();
    let reference = data.join("reference.png");
    let mut pixels = image::RgbImage::from_pixel(128, 128, image::Rgb([210, 25, 25]));
    for (x, y, pixel) in pixels.enumerate_pixels_mut() {
        if (x as i32 - 64).pow(2) + (y as i32 - 64).pow(2) < 38_i32.pow(2) {
            *pixel = image::Rgb([20, 60, 230]);
        }
    }
    pixels.save(&reference)?;
    let store = Arc::new(Store::open(&data.join("state.db"))?);
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let observed = Arc::new(std::sync::Mutex::new(Err(anyhow!(
        "Journey did not finish"
    ))));
    let result = observed.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let (handle, view) = gpui_kit::open_window(WindowOptions {
            show: false, focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(1600.), px(1000.))))),
            ..Default::default()
        }, cx, |window, cx| cx.new(|cx| Forge::new(data.clone(), store.clone(), runtime, window, cx))).unwrap();
        let mut fixture = None;
        let work = handle.update(cx, |_, window, cx| view.update(cx, |app, cx| {
            crate::ui_tests::resize_without_activating(window, cx, size(px(1600.), px(1000.))); window.bounds_changed(cx);
            app.create(None, window, cx);
            let work = app.work.clone().unwrap();
            app.attach_paths(&work.id, std::slice::from_ref(&reference), window, cx);
            if live { app.connect(cx); } else {
                let (tx, commands) = tokio::sync::mpsc::unbounded_channel();
                let (events, rx) = mpsc::channel();
                app.commands = Some(tx); app.rx = Some(rx);
                store.update_session(&work.id, |s| { s.thread = Some("controlled-journey".into()); Ok(()) }).unwrap();
                events.send(Event::Ready { thread: "controlled-journey".into(), messages: vec![] }).unwrap();
                fixture = Some(Fixture { commands, events, items: vec![] });
            }
            work
        })).unwrap();
        cx.spawn(async move |cx| {
            let check: Result<()> = async {
                wait_until(cx, "connect and import image", 100, |cx| view.read_with(cx, |app, _| {
                    healthy(app)?; Ok(app.ready && !app.attachments_loading())
                })).await?;
                let initial_thread = store.session(&work.id)?.thread;
                ensure!(initial_thread.is_some(), "No durable conversation identity");
                let mut previous_revision = 0;
                let mut note = Vec::new();
                let mut image_checked = false;
                for (step, prompt) in [CREATE, REVISE].into_iter().enumerate() {
                    handle.update(cx, |_, window, cx| {
                        window.draw(cx).clear(cx);
                        view.update(cx, |app, cx| {
                            app.input.update(cx, |input, cx| { input.set_value(prompt, window, cx); cx.emit(InputEvent::Change); });
                            app.input.focus_handle(cx).focus(window, cx);
                        });
                        window.draw(cx).clear(cx);
                        window.dispatch_event(PlatformInput::KeyDown(KeyDownEvent { keystroke: Keystroke::parse("enter").unwrap(), is_held: false, prefer_character_input: false }), cx);
                        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: Keystroke::parse("enter").unwrap() }), cx);
                    })?;
                    if let Some(fixture) = &mut fixture { fixture.submit(&store, &work, step, prompt)?; }
                    eprintln!("journey: submitted {} via Enter", if step == 0 { "creation" } else { "revision" });
                    let deadline = std::time::Instant::now() + Duration::from_secs(if live { 300 } else { 40 });
                    let mut fixture_completed = false;
                    let mut last_dom = Value::Null;
                    let mut saw_preview_while_busy = false;
                    loop {
                        view.read_with(cx, |app, _| healthy(app))?;
                        if step == 0 && !image_checked {
                            let has_image = view.read_with(cx, |app, _| app.messages.iter().any(|m| m.role == Role::User && !m.images.is_empty()));
                            if has_image && store.session(&work.id)?.attachments.is_empty() && Path::new(&work.root).join("index.html").is_file() {
                                view.update(cx, |app, cx| { app.scroll.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) }); app.panes.as_ref().unwrap().conversation.update(cx, |_, cx| cx.notify()); });
                                let point = handle.update(cx, |_, window, cx| -> Result<_> {
                                    window.draw(cx).clear(cx);
                                    let capture = window.render_to_image()?;
                                    let (mut red, mut blue, mut xsum, mut ysum) = (0u64, 0u64, 0u64, 0u64);
                                    for (x, y, p) in capture.enumerate_pixels() {
                                        if x >= capture.width() / 2 || y < 100 || y >= capture.height() - 200 { continue; }
                                        if p[0].abs_diff(210) < 8 && p[1].abs_diff(25) < 8 && p[2].abs_diff(25) < 8 { red += 1; }
                                        if p[0].abs_diff(20) < 8 && p[1].abs_diff(60) < 8 && p[2].abs_diff(230) < 8 { blue += 1; xsum += x as u64; ysum += y as u64; }
                                    }
                                    Ok(if red > 300 && blue > 300 { Some(point(px(xsum as f32 / blue as f32 / window.scale_factor()), px(ysum as f32 / blue as f32 / window.scale_factor()))) } else { None })
                                })??;
                                if let Some(position) = point {
                                    handle.update(cx, |_, window, cx| {
                                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }), cx);
                                        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() }), cx);
                                        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position, click_count: 1, ..Default::default() }), cx);
                                    })?;
                                    wait_until(cx, "chat image opens in Result", 15, |cx| view.read_with(cx, |app, cx| Ok(matches!(app.preview(cx).content, preview::Content::Image(_))))).await?;
                                    image_checked = true;
                                    eprintln!("journey: image pixels rendered in chat; native click opened Result");
                                    view.update(cx, |app, cx| app.open_reference("index.html", cx));
                                }
                            }
                        }
                        let (tx, rx) = mpsc::channel();
                        handle.update(cx, |_, window, cx| {
                            window.draw(cx).clear(cx);
                            if let Some(browser) = &view.read(cx).preview(cx).browser {
                                browser.read(cx).evaluate_script_with_callback("({title:document.querySelector('h1')?.textContent,text:document.body?.innerText,color:document.querySelector('h1')&&getComputedStyle(document.querySelector('h1')).color,url:location.href})", move |value| { let _ = tx.send(value); }).unwrap();
                            }
                        })?;
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                        if let Ok(value) = rx.try_recv() { last_dom = serde_json::from_str(&value)?; }
                        let (title, time, color) = if step == 0 { ("Neighborhood meeting", "6:30 PM", "rgb(34, 68, 102)") } else { ("Readers' meeting", "8:00 PM", "rgb(88, 44, 120)") };
                        let body = last_dom["text"].as_str().unwrap_or("");
                        let matches = last_dom["title"] == title && body.contains(time) && last_dom["color"] == color && (step == 0 || (!body.contains("6:30 PM") && !body.contains("Neighborhood meeting")));
                        if matches {
                            saw_preview_while_busy |= view.read_with(cx, |app, _| app.busy);
                            if let Some(fixture) = &mut fixture && !fixture_completed && (step != 0 || image_checked) {
                                fixture.complete(&store, &work, step)?; fixture_completed = true;
                            }
                            if !view.read_with(cx, |app, _| app.busy) && (step != 0 || image_checked) { break; }
                        }
                        ensure!(std::time::Instant::now() < deadline, "Stage {step} timed out; image rendered={image_checked}; last DOM={last_dom}");
                    }
                    let current = store.read(&work.id)?;
                    ensure!(current.revision > previous_revision && current.delivery.is_some(), "No new durable delivery");
                    ensure!(current.delivery.as_ref().unwrap().artifacts.iter().any(|p| local_artifact_path(Path::new(&work.root), p) == Path::new(&work.root).join("index.html")), "Delivery lost the HTML artifact");
                    ensure!(store.session(&work.id)?.thread == initial_thread, "Revision changed the conversation");
                    let session = store.session(&work.id)?;
                    ensure!(session.pending.is_none() && session.attachments.is_empty() && session.draft.is_empty(), "Acknowledged send left pending draft or image");
                    let bytes = std::fs::read(Path::new(&work.root).join("note.txt"))?;
                    if step == 0 { note = bytes; } else { ensure!(note == bytes, "Revision changed the preserved file"); }
                    if step == 1 {
                        let agreement = format!("{} {}", current.objective, current.done_when.join(" "));
                        ensure!(agreement.contains("8:00 PM") && !agreement.contains("6:30 PM"), "Saved agreement still has the old time");
                    }
                    let (tx, rx) = mpsc::channel();
                    view.read_with(cx, |app, cx| app.preview(cx).browser.as_ref().unwrap().read(cx).evaluate_script_with_callback("(()=>{[...document.querySelectorAll('button')].find(b=>b.textContent.includes('Confirm attendance'))?.click();return document.getElementById('status')?.textContent})()", move |v| { let _ = tx.send(v); }))?;
                    let mut confirmed = false;
                    wait_until(cx, "HTML interaction", 10, |_| { if let Ok(v) = rx.try_recv() { confirmed = serde_json::from_str::<Value>(&v)? == "Attendance confirmed"; } Ok(confirmed) }).await?;
                    if !live { ensure!(saw_preview_while_busy, "Preview did not refresh during the active turn"); }
                    eprintln!("journey: stage={step}; DOM/CSS/JS passed; live refresh while busy={saw_preview_while_busy}; work revision={}", current.revision);
                    previous_revision = current.revision;
                }
                if live {
                    let text = view.read_with(cx, |app, _| app.messages.iter().filter(|m| m.role == Role::Agent).map(|m| m.text.to_lowercase()).collect::<Vec<_>>().join(" "));
                    ensure!(text.contains("blue") && text.contains("red") && text.contains("circle"), "Real model did not describe the image fixture");
                }
                ensure!(image_checked, "Image was never visibly rendered and opened");
                let persisted = Store::open(&data.join("state.db"))?;
                ensure!(persisted.read(&work.id)? == store.read(&work.id)?, "Saved work differs on a second database connection");
                let closing = handle.update(cx, |_, window, cx| view.update(cx, |app, cx| {
                    app.input.update(cx, |input, cx| input.set_value("Idea for the next revision", window, cx));
                    ensure!(app.save_draft(cx), "Could not persist draft before reconnect");
                    let task = app.task.take(); app.disconnect(); app.messages.clear(); app.scroll.reset(0);
                    Ok::<_, anyhow::Error>(task)
                }))??;
                if let Some(task) = closing { task.await?; }
                if let Some(fixture) = &mut fixture {
                    let messages = forge_desktop::history::messages_from_turns(&[json!({"status":"completed","items":fixture.items})]).map_err(|e| anyhow!(e))?;
                    let (tx, commands) = tokio::sync::mpsc::unbounded_channel();
                    let (events, rx) = mpsc::channel();
                    view.update(cx, |app, _| { app.commands = Some(tx); app.rx = Some(rx); });
                    events.send(Event::Ready { thread: initial_thread.clone().unwrap(), messages })?;
                    fixture.commands = commands; fixture.events = events;
                } else { view.update(cx, super::Forge::connect); }
                wait_until(cx, "reconnect with history and image", 100, |cx| view.read_with(cx, |app, _| {
                    healthy(app)?;
                    Ok(app.ready && app.messages.iter().filter(|m| m.role == Role::User).count() == 2 && app.messages.iter().any(|m| m.role == Role::User && !m.images.is_empty()))
                })).await?;
                ensure!(store.session(&work.id)?.thread == initial_thread && store.session(&work.id)?.draft == "Idea for the next revision", "Reconnect changed the thread or draft");
                ensure!(store.read(&work.id)?.revision == previous_revision, "Reconnect changed delivery or resubmitted work");
                eprintln!("journey: reconnect preserved two user messages, image history, draft and delivery without a new turn");
                eprintln!("journey: creation + revision passed; same work/thread/path, preserved file, image chat and Result, automatic revised preview; host={}", if live { "real" } else { "controlled events" });
                Ok(())
            }.await;
            *result.lock().unwrap() = check;
            let task = view.update(cx, |app, cx| { let task = app.task.take(); app.disconnect(); app.result().update(cx, |result, _| result.preview = preview::Preview::default()); task });
            if let Some(task) = task { let _ = task.await; }
            let _ = handle.update(cx, |_, window, _| window.remove_window());
            drop(directory);
            cx.update(|cx| cx.quit());
        }).detach();
    });
    std::mem::replace(&mut *observed.lock().unwrap(), Ok(()))
}
