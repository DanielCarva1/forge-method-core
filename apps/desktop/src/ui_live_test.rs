//! Explicit opt-in integration with a real signed-in host; no foreground window.
use super::*;
use core::prelude::v1::test;
use serde_json::json;

#[test]
#[cfg(windows)]
#[ignore = "Real device-login start/cancel in a fresh isolated profile; hidden native window, no model turn"]
fn native_login_start_and_cancel() -> Result<()> {
    let data = PathBuf::from(
        std::env::var_os("FORGE_LOGIN_TEST_DIR")
            .ok_or_else(|| anyhow::anyhow!("FORGE_LOGIN_TEST_DIR required"))?,
    );
    let profile = PathBuf::from(
        std::env::var_os("CODEX_HOME")
            .ok_or_else(|| anyhow::anyhow!("Isolated CODEX_HOME required"))?,
    );
    anyhow::ensure!(
        data.is_absolute() && profile == data.join("host"),
        "Use the fixture's isolated host profile"
    );
    anyhow::ensure!(!data.exists(), "Use a fresh disposable fixture");
    std::fs::create_dir_all(&profile)?;
    let store = Arc::new(Store::open(&data.join("state.db"))?);
    let project = data.join("project");
    std::fs::create_dir(&project)?;
    let work = store.create(&project, "")?;
    let runtime = Arc::new(tokio::runtime::Runtime::new()?);
    let result = Arc::new(std::sync::Mutex::new(Err::<(), String>(
        "Login check did not finish".into(),
    )));
    let observed = result.clone();
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        let (handle, view) = gpui_kit::open_window(WindowOptions {
            show:false, focus:false,
            window_bounds:Some(WindowBounds::Windowed(Bounds::new(point(px(0.),px(0.)),size(px(1600.),px(1000.))))),
            ..Default::default()
        },cx,|window,cx|cx.new(|cx|Forge::new(data.clone(),store.clone(),runtime,window,cx))).unwrap();
        handle.update(cx,|_,window,cx| { window.resize(size(px(1600.),px(1000.)));window.bounds_changed(cx); }).unwrap();
        cx.spawn(async move |cx| {
            let check=async {
                for stage in ["connect", "cancel"] {
                    let deadline=std::time::Instant::now()+Duration::from_secs(120);
                    loop {
                        let ready=view.read_with(cx,|this,_| stage=="connect" || this.login.is_some());
                        if ready {break;}
                        if std::time::Instant::now()>deadline {
                            return Err(view.read_with(cx,|this,_|format!("Device login did not appear: {:?}",this.error)));
                        }
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                    }
                    // The operator reads the actual native capture before supplying a click point.
                    for _ in 0..5 {
                        handle.update(cx,|_,window,cx| window.draw(cx).clear(cx)).map_err(|e|e.to_string())?;
                        cx.background_executor().timer(Duration::from_millis(100)).await;
                    }
                    handle.update(cx,|_,window,_| -> Result<(),String> {
                        window.render_to_image().map_err(|e|e.to_string())?.save(data.join(format!("{stage}.png"))).map_err(|e|e.to_string())
                    }).map_err(|e|e.to_string())??;
                    if stage=="cancel" {
                        let login=view.read_with(cx,|this,_|this.login.clone()).ok_or("Login disappeared")?;
                        if login.0!="https://auth.openai.com/codex/device" || login.1.trim().is_empty() {return Err("Invalid device-login destination or code".into());}
                    }
                    std::fs::write(data.join("stage.txt"),stage).map_err(|e|e.to_string())?;
                    eprintln!("Native login {stage}: inspect {} and supply {stage}-click.json with [x,y]",data.join(format!("{stage}.png")).display());
                    let click=data.join(format!("{stage}-click.json"));
                    let deadline=std::time::Instant::now()+Duration::from_secs(180);
                    while !click.exists() {
                        if std::time::Instant::now()>deadline {return Err("No inspected native click supplied".into());}
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                    }
                    let position:[f32;2]=serde_json::from_slice(&std::fs::read(click).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                    handle.update(cx,|_,window,cx| {
                        let position=point(px(position[0]),px(position[1]));
                        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent {position,..Default::default()}),cx);
                        window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent {button:MouseButton::Left,position,click_count:1,..Default::default()}),cx);
                        window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent {button:MouseButton::Left,position,click_count:1,..Default::default()}),cx);
                    }).map_err(|e|e.to_string())?;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let state=view.read_with(cx,|this,_|(this.login.is_none(),!this.ready,!this.busy,this.error.clone()));
                if !state.0 || !state.1 || !state.2 {return Err(format!("Cancel did not restore disconnected state: {state:?}"));}
                if store.session(&work.id).map_err(|e|e.to_string())?.thread.is_some() {return Err("Unexpected authenticated conversation".into());}
                std::fs::write(data.join("login.json"),serde_json::to_vec_pretty(&json!({"officialDeviceLoginShown":true,"connectAndCancelNativeClicks":true,"cancelled":true,"modelTurns":0,"authenticated":false,"scope":"Fresh disposable profile; actual official device-code start/cancel and native UI, not successful browser authentication or novice acceptance"})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                Ok(())
            }.await;
            *result.lock().unwrap()=check;
            let closing=view.update(cx,|this,_|{let task=this.task.take();this.disconnect();task});
            if let Some(task)=closing {let _=task.await;}
            cx.update(|cx|cx.quit());
        }).detach();
    });
    observed
        .lock()
        .unwrap()
        .as_ref()
        .map_err(|e| anyhow::anyhow!(e.clone()))?;
    Ok(())
}
