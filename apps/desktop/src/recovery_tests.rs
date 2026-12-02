//! Native controller/input -> production adapter -> real stdio child -> durable files.
//! The child is a controlled server, not a model or a simulated UI event stream.
use super::*;
use anyhow::{anyhow, ensure};
use core::prelude::v1::test;
use serde_json::{Value, json};

const REQUEST: &str = "Continue the work without deleting what already exists.";

struct KeepAlive;
impl Render for KeepAlive {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

async fn until(
    cx: &mut AsyncApp,
    label: &str,
    mut f: impl FnMut(&mut AsyncApp) -> Result<bool>,
) -> Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(12);
    loop {
        if f(cx)? {
            return Ok(());
        }
        ensure!(std::time::Instant::now() < deadline, "Timed out: {label}");
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
}

fn peer(root: &Path) -> Result<Value> {
    // The child rewrites this tiny observer file; a read can overlap its write.
    for _ in 0..20 {
        if let Ok(bytes) = std::fs::read(root.join(".recovery-peer.json"))
            && let Ok(value) = serde_json::from_slice(&bytes)
        {
            return Ok(value);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Err(anyhow!("Cannot read the recovery peer's counters"))
}

#[test]
#[cfg(windows)]
#[ignore = "Native recovery E2E through a disposable stdio host subprocess; no model usage"]
fn connection_loss_and_interrupted_send_do_not_replay() -> Result<()> {
    let executable = PathBuf::from(
        std::env::var_os("FORGE_RECOVERY_HOST").ok_or_else(|| anyhow!("Run -Area Recovery"))?,
    );
    ensure!(
        executable.is_absolute() && executable.is_file(),
        "Missing controlled host executable"
    );
    configure_native_renderer();
    let directory = tempfile::tempdir()?;
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let outcome = Arc::new(std::sync::Mutex::new(Err(anyhow!(
        "Recovery test did not finish"
    ))));
    let observed = outcome.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let keep_alive = cx.open_window(WindowOptions {show:false,focus:false,..Default::default()},|_,cx|cx.new(|_|KeepAlive)).unwrap();
        cx.spawn(async move |cx| {
            let check: Result<()> = async {
                for scenario in ["lost_reply", "before_accept", "mid_stream", "network_failure", "interrupt_before_start", "interrupt_unacked", "interrupt_active", "rejected", "history_drop", "cancel_connect"] {
                    eprintln!("recovery: {scenario}");
                    let data = directory.path().join(scenario);
                    let project = data.join("project");
                    std::fs::create_dir_all(&project)?;
                    std::fs::write(project.join("keep.txt"), b"Existing user work")?;
                    let image = project.join("reference.png");
                    image::RgbImage::from_pixel(2, 2, image::Rgb([20, 60, 230])).save(&image)?;
                    std::fs::write(project.join(".recovery-peer.json"), serde_json::to_vec(&json!({
                        "scenario":scenario,"attempts":0,"accepted":0,"interrupts":0,"requests":[],
                        "turns":[{"id":"old-turn","status":"completed","items":[{"type":"userMessage","id":"old-user","content":[{"type":"text","text":REQUEST}]}]}]
                    }))?)?;
                    let store = Arc::new(Store::open(&data.join("state.db"))?);
                    let created = store.create(&project, "Preserve existing work")?;
                    store.tool(&created.id,&json!({"operation":"deliver","revision":0,"objective":"Preserve existing work","done_when":["Existing file retained"],"delivery":{"summary":"Previous completed work","artifacts":["keep.txt"]}}))?;
                    let work = store.read(&created.id)?;
                    std::fs::write(data.join("preferences.json"), serde_json::to_vec(&json!({"host_executable":executable,"style":"obsidiana"}))?)?;
                    store.update_session(&work.id, |s| { s.draft = REQUEST.into(); s.attachments = vec![image.to_string_lossy().into_owned()]; s.thread = Some("recovery-thread".into()); Ok(()) })?;
                    let (handle, view) = cx.update(|cx| gpui_kit::open_window(WindowOptions { show:false, focus:false, ..Default::default() }, cx, |window,cx| cx.new(|cx| Forge::new(data.clone(),store.clone(),runtime.clone(),window,cx))))?;
                    handle.update(cx,|_,window,cx| {crate::ui_tests::resize_without_activating(window, cx, size(px(1600.), px(1000.)));window.bounds_changed(cx);})?;
                    let case: Result<()> = async {
                        if scenario != "cancel_connect" {
                            until(cx, "host ready", |cx| view.read_with(cx, |app,_| { if let Some(e)=&app.error {return Err(anyhow!(e.clone()));} Ok(app.ready) })).await?;
                        }
                        handle.update(cx, |_,window,cx| {
                            view.update(cx, |app,cx| app.input.focus_handle(cx).focus(window,cx));
                            window.draw(cx).clear(cx);
                            for _ in 0..2 {
                                window.dispatch_event(PlatformInput::KeyDown(KeyDownEvent {keystroke:Keystroke::parse("enter").unwrap(),is_held:false,prefer_character_input:false}),cx);
                                window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent {keystroke:Keystroke::parse("enter").unwrap()}),cx);
                            }
                        })?;
                        if scenario == "cancel_connect" {
                            until(cx,"initialization blocked", |_| Ok(peer(&project)?["requests"].as_array().unwrap().iter().any(|m|m=="initialize"))).await?;
                            let task = view.update(cx, |app,_| {let task=app.task.take();app.interrupt();task});
                            std::fs::write(project.join(".release-connect"), b"continue")?;
                            if let Some(task)=task {task.await?;}
                            ensure!(peer(&project)?["attempts"]==0, "Cancelled queued input reached the server");
                        } else if scenario == "interrupt_before_start" {
                            until(cx,"submission waiting without a turn id",|_|Ok(peer(&project)?["attempts"]==1)).await?;
                            view.update(cx,|app,_|app.interrupt());
                            until(cx,"unconfirmed submission disconnected",|cx|Ok(view.read_with(cx,|app,_|!app.ready && !app.busy))).await?;
                            ensure!(store.session(&work.id)?.pending.is_some(),"Unconfirmed interruption silently discarded the send marker");
                        } else if scenario.starts_with("interrupt") {
                            until(cx,"accepted partial response", |cx| Ok(view.read_with(cx,|app,_|app.messages.iter().any(|m|m.text=="Partial work preserved")))).await?;
                            handle.update(cx,|_,window,cx|view.update(cx,|app,cx|app.send(window,cx)))?;
                            ensure!(view.read_with(cx,|app,_|app.error.is_none()),"Repeated Enter during a pending send showed false recovery guidance");
                            view.update(cx,|app,_|app.interrupt());
                            until(cx,"interrupt reaches server before send acknowledgement", |_| Ok(peer(&project)?["interrupts"]==1)).await?;
                            until(cx,"interrupted turn stops", |cx| Ok(view.read_with(cx,|app,_|!app.busy))).await?;
                        } else {
                            until(cx,"visible connection/send failure", |cx| Ok(view.read_with(cx,|app,_|!app.busy && app.error.is_some()))).await?;
                            if matches!(scenario,"lost_reply"|"before_accept"|"history_drop") {
                                ensure!(store.session(&work.id)?.pending.is_some(), "Unknown send was silently cleared before history reconciliation");
                                ensure!(store.session(&work.id)?.draft==REQUEST && store.session(&work.id)?.attachments.len()==1, "Unknown send lost its draft/image");
                                // Another Enter while disconnected must not replay the uncertain request.
                                handle.update(cx,|_,window,cx| view.update(cx,|app,cx|app.send(window,cx)))?;
                            }
                        }
                        let task=view.update(cx,|app,_| {let task=app.task.take();app.disconnect();task});
                        if let Some(task)=task {task.await?;}
                        if scenario=="history_drop" {
                            view.update(cx,super::Forge::connect);
                            until(cx,"failed history read",|cx|Ok(view.read_with(cx,|app,_|app.error.is_some()))).await?;
                            ensure!(store.session(&work.id)?.pending.is_some(),"Failed history read discarded uncertain send");
                            let task=view.update(cx,|app,_|{let task=app.task.take();app.disconnect();task});
                            if let Some(task)=task {task.await?;}
                        }
                        view.update(cx,super::Forge::connect);
                        until(cx,"reconnected",|cx|view.read_with(cx,|app,_|{if let Some(e)=&app.error{return Err(anyhow!(e.clone()));}Ok(app.ready)})).await?;
                        let accepted = !matches!(scenario,"before_accept"|"interrupt_before_start"|"rejected"|"cancel_connect");
                        until(cx,"reconciled send marker",|_|Ok(store.session(&work.id)?.pending.is_none())).await?;
                        let session = store.session(&work.id)?;
                        ensure!(session.thread.as_deref()==Some("recovery-thread"),"Changed conversation during recovery");
                        ensure!(session.draft==if accepted {""} else {REQUEST},"Wrong recovered draft for {scenario}: {:?}",session.draft);
                        ensure!(session.attachments.len()==usize::from(!accepted),"Wrong recovered attachments");
                        handle.update(cx,|_,window,cx|window.draw(cx).clear(cx))?;
                        ensure!(view.read_with(cx,|app,cx|app.input.read(cx).value().to_string())==session.draft,"Composer did not reflect reconciled draft");
                        let counts=peer(&project)?;
                        ensure!(counts["attempts"]==usize::from(scenario!="cancel_connect"),"Automatic replay after reconnect: {counts}");
                        ensure!(counts["accepted"]==usize::from(accepted),"Duplicate acceptance/effect");
                        ensure!(std::fs::read(project.join("keep.txt"))?==b"Existing user work", "Existing artifact changed");
                        ensure!(store.read(&work.id)?==work,"Recovery modified the work record");
                        if accepted {
                            ensure!(std::fs::read_to_string(project.join("partial.txt"))?=="effects=1","Partial artifact lost or effect repeated");
                            ensure!(view.read_with(cx,|app,_|app.messages.iter().filter(|m|m.role==Role::User).count())==2,"Accepted input missing or duplicated in history");
                            ensure!(view.read_with(cx,|app,_|app.messages.iter().any(|m|m.role==Role::User && !m.images.is_empty()) && app.messages.iter().any(|m|m.role==Role::Agent && m.text=="Partial work preserved")),"Reconnect lost the image or partial answer");
                        } else if scenario!="cancel_connect" {
                            handle.update(cx,|_,window,cx|view.update(cx,|app,cx|app.send(window,cx)))?;
                            until(cx,"explicit retry completes",|cx|Ok(peer(&project)?["accepted"]==1 && store.session(&work.id)?.pending.is_none() && view.read_with(cx,|app,_|!app.busy))).await?;
                            ensure!(peer(&project)?["attempts"]==2,"Expected one explicit retry only");
                        }
                        let reopened=Store::open(&data.join("state.db"))?;
                        ensure!(reopened.read(&work.id)?==work && reopened.session(&work.id)?==store.session(&work.id)?,"Disk recovery differs from live state");
                        eprintln!("recovery: {scenario} PASS; peer counters={},{}; files/draft/image/history preserved",counts["attempts"],counts["accepted"]);
                        Ok(())
                    }.await;
                    let task=view.update(cx,|app,cx|{let task=app.task.take();app.disconnect();app.result().update(cx,|result,_|result.preview=preview::Preview::default());task});
                    if let Some(task)=task {let _=task.await;}
                    handle.update(cx,|_,window,_|window.remove_window())?;
                    case?;
                }
                Ok(())
            }.await;
            *outcome.lock().unwrap()=check;
            let _ = keep_alive.update(cx,|_,window,_|window.remove_window());
            drop(directory);
            cx.update(|cx|cx.quit());
        }).detach();
    });
    std::mem::replace(&mut *observed.lock().unwrap(), Ok(()))
}
