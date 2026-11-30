//! Explicit opt-in: uses the signed-in host and creates only a disposable project.
use anyhow::{Result, anyhow, ensure};
use forge_core::{Status, Store};
use forge_desktop::{
    history::Role,
    host::{self, Command, Event},
};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[test]
#[ignore = "Real authenticated host clarification; disposable project, no shell or file creation by the model"]
fn clarifies_before_delivering_with_the_human_choice() -> Result<()> {
    let directory = std::path::PathBuf::from(
        std::env::var_os("FORGE_QUESTION_TEST_DIR")
            .ok_or_else(|| anyhow!("FORGE_QUESTION_TEST_DIR required"))?,
    );
    ensure!(
        directory.is_absolute() && !directory.exists(),
        "Use a fresh disposable directory"
    );
    std::fs::create_dir_all(&directory)?;
    let store = Arc::new(Store::open(&directory.join("state.db"))?);
    let work = store.create(&directory, "")?;
    let runtime = tokio::runtime::Runtime::new()?;
    let (events, rx) = mpsc::channel();
    let (tx, commands) = tokio::sync::mpsc::unbounded_channel();
    let task_store = store.clone();
    let id = work.id.clone();
    let task = runtime.spawn(async move {
        let result = host::run(task_store, id, events.clone(), commands).await;
        if let Err(e) = &result {
            let _ = events.send(Event::Error(e.to_string()));
        }
        result
    });
    let check = (|| -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(240);
        let mut structured = false;
        let mut replied_during_turn = false;
        let mut answered = false;
        let mut clarification = String::new();
        let mut final_text = String::new();
        while Instant::now() < deadline {
            let event = match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(event) => event,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(e) => return Err(e.into()),
            };
            match event {
                Event::Ready {..} => tx.send(Command::Send {
                    text:"Quero um convite para reunir meus amigos, mas ainda não decidi o tom. Antes de escrever, pergunte se prefiro Acolhedor ou Festivo, usando a pergunta estruturada do host se ela estiver disponível. Aguarde minha resposta. Depois entregue só duas frases de convite em português e registre o resultado no Forge. Não crie arquivos nem use shell ou navegador; o convite fica na conversa. Não invente data ou local.".into(), model:None
                })?,
                Event::Error(e)|Event::SendFailed(e)=>return Err(anyhow!(e)),
                Event::Protocol(p)=>match p["method"].as_str() {
                    Some("forge/questions")=>{
                        ensure!(!answered,"Unexpected second question");
                        let request:forge_desktop::questions::Questions=serde_json::from_value(p["params"]["questions"].clone())?;
                        ensure!(request.questions.len()==1,"Expected one preference question");
                        let question=&request.questions[0];
                        ensure!(!question.is_secret,"Never answer a secret request");
                        let labels=serde_json::to_string(question)?.to_lowercase();
                        ensure!(labels.contains("acolhedor") && labels.contains("festivo"),"Unexpected preference request");
                        ensure!(store.read(&work.id)?.delivery.is_none(),"Delivered before the person's decision");
                        tx.send(Command::Answer {id:p["params"]["id"].as_str().ok_or_else(||anyhow!("Missing request id"))?.into(),answers:std::collections::HashMap::from([(question.id.clone(),"Acolhedor".into())])})?;
                        clarification=question.question.clone(); structured=true; answered=true;
                    }
                    Some("forge/permission")=>return Err(anyhow!("Unexpected tool permission; no automatic grant")),
                    Some("item/completed") if p["params"]["item"]["type"]=="agentMessage"=>{
                        final_text=p["params"]["item"]["text"].as_str().unwrap_or("").into();
                        if !answered && p["params"]["item"]["delivery"]=="async"
                            && p["params"]["item"]["questions"].as_array().is_some_and(|q|!q.is_empty()) {
                            ensure!(store.read(&work.id)?.delivery.is_none(),"Delivered before asking the preference");
                            let question=final_text.to_lowercase();
                            ensure!(question.contains("acolhedor") && question.contains("festivo"),"Unexpected async question");
                            clarification=final_text.clone(); final_text.clear();
                            structured=true; replied_during_turn=true; answered=true;
                            tx.send(Command::Send {text:"Prefiro acolhedor. Pode escrever o convite agora.".into(),model:None})?;
                        }
                    }
                    Some("turn/completed")=>{
                        ensure!(p["params"]["turn"]["status"]=="completed","Host turn failed");
                        if !answered {
                            ensure!(store.read(&work.id)?.delivery.is_none(),"Delivered without waiting for the choice");
                            let question=final_text.to_lowercase();
                            ensure!(question.contains("acolhedor") && question.contains("festivo"),"No usable preference question: {final_text}");
                            clarification=final_text.clone(); final_text.clear(); answered=true;
                            tx.send(Command::Send {text:"Prefiro acolhedor. Pode escrever o convite agora.".into(),model:None})?;
                        } else {
                            let record=store.read(&work.id)?;
                            ensure!(record.delivery.is_some() && record.status==Status::Completed,"No inspectable delivery");
                            ensure!(format!("{} {}",record.objective,record.done_when.join(" ")).to_lowercase().contains("acolhedor"),"Saved agreement lost the chosen tone");
                            ensure!(!final_text.trim().is_empty(),"No invitation in the conversation");
                            std::fs::write(directory.join("clarification.json"),serde_json::to_vec_pretty(&serde_json::json!({"structuredQuestion":structured,"repliedDuringActiveTurn":replied_during_turn,"waitedForChoice":true,"operatorFixtureChoice":"Acolhedor","clarification":clarification,"response":final_text,"work":record,"scope":"Real host through production transport; test-operator choice, not human UI acceptance"}))?)?;
                            ensure!(replied_during_turn,"This run did not exercise an async question during an active turn");
                            eprintln!("Real clarification and delivery passed; structured question used: {structured}");
                            return Ok(());
                        }
                    }
                    _=>{}
                },
                _=>{}
            }
        }
        Err(anyhow!("Clarification did not complete"))
    })();
    let _ = tx.send(Command::Close);
    runtime.block_on(task)??;
    check
}

#[test]
#[ignore = "Requires installed, signed-in Codex and consumes model usage"]
fn creates_delivers_and_resumes_without_legacy_engine() -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let directory = std::env::var_os("FORGE_LIVE_TEST_DIR")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| anyhow!("Set FORGE_LIVE_TEST_DIR to a disposable directory"))?;
    std::fs::create_dir_all(&directory)?;
    ensure!(
        std::fs::read_dir(&directory)?.next().is_none(),
        "Use an empty disposable directory"
    );
    let store = Arc::new(Store::open(&directory.join("state.sqlite3"))?);
    let work = store.create(
        &directory,
        "Create a tiny offline greeting page and a four-line poem",
    )?;
    let (events, rx) = mpsc::channel();
    let (tx, commands) = tokio::sync::mpsc::unbounded_channel();
    let task_store = store.clone();
    let task_id = work.id.clone();
    let task = runtime.spawn(async move {
        let result = host::run(task_store, task_id, events.clone(), commands).await;
        if let Err(e) = &result {
            let _ = events.send(Event::Error(e.to_string()));
        }
        result
    });
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut sent = false;
    let mut completed = false;
    let mut stream = false;
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_secs(30))? {
            Event::Ready { .. } => {
                tx.send(Command::Send{text:"In this disposable project only: create index.html with a Portuguese greeting and accessible HTML, and poema.txt with a four-line original poem. Verify both files, then record the actual delivery with forge_work including both artifact paths and honest observations. No external services, publication, repository operations or unrelated files. Work directly; this is a small task.".into(),model:None})?;
                sent = true;
            }
            Event::Protocol(p) => {
                if p["method"] == "item/agentMessage/delta" {
                    stream = true;
                }
                if p["method"] == "forge/permission" {
                    return Err(anyhow!(
                        "Host requested a real permission; no automatic acceptance: {}",
                        p["params"]["request"]["reason"]
                    ));
                }
                if p["method"] == "turn/completed" {
                    ensure!(
                        p["params"]["turn"]["status"] == "completed",
                        "Turn failed: {p}"
                    );
                    completed = true;
                    break;
                }
            }
            Event::Error(e) | Event::SendFailed(e) => return Err(anyhow!(e)),
            _ => {}
        }
    }
    ensure!(
        sent && completed && stream,
        "Live conversation did not complete and stream"
    );
    ensure!(
        directory.join("index.html").is_file() && directory.join("poema.txt").is_file(),
        "No actual artifacts"
    );
    let page = std::fs::read_to_string(directory.join("index.html"))?;
    ensure!(
        page.contains("<html") && page.contains("lang="),
        "Missing HTML structure"
    );
    ensure!(
        std::fs::read_to_string(directory.join("poema.txt"))?
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count()
            == 4,
        "Expected four poem lines"
    );
    let record = store.read(&work.id)?;
    ensure!(record.status == Status::Completed, "No durable delivery");
    std::fs::write(
        directory.join("verified-delivery.json"),
        serde_json::to_vec_pretty(&record)?,
    )?;
    tx.send(Command::Close)?;
    runtime.block_on(task)??;
    let original = store.session(&work.id)?.thread;
    let (events, rx) = mpsc::channel();
    let (tx, commands) = tokio::sync::mpsc::unbounded_channel();
    let task_store = store.clone();
    let task_id = work.id.clone();
    let task = runtime.spawn(async move {
        let result = host::run(task_store, task_id, events.clone(), commands).await;
        if let Err(e) = &result {
            let _ = events.send(Event::Error(e.to_string()));
        }
        result
    });
    loop {
        match rx.recv_timeout(Duration::from_secs(90))? {
            Event::Ready { thread, messages } => {
                ensure!(Some(thread) == original, "Resumed another conversation");
                ensure!(
                    messages.iter().any(|m| m.role == Role::User)
                        && messages.iter().any(|m| m.role == Role::Agent),
                    "History missing"
                );
                break;
            }
            Event::Error(e) | Event::SendFailed(e) => return Err(anyhow!(e)),
            _ => {}
        }
    }
    tx.send(Command::Close)?;
    runtime.block_on(task)??;
    Ok(())
}

#[test]
#[ignore = "Requires signed-in host; checks actual image input and resumed history"]
fn sees_image_and_preserves_it_in_resumed_conversation() -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let directory = std::path::PathBuf::from(
        std::env::var_os("FORGE_IMAGE_TEST_DIR")
            .ok_or_else(|| anyhow!("Set FORGE_IMAGE_TEST_DIR"))?,
    );
    std::fs::create_dir_all(&directory)?;
    ensure!(
        std::fs::read_dir(&directory)?.next().is_none(),
        "Use an empty directory"
    );
    let path = directory.join("reference.png");
    let mut fixture = image::RgbImage::from_pixel(256, 256, image::Rgb([210, 25, 25]));
    for (x, y, pixel) in fixture.enumerate_pixels_mut() {
        if (x as i32 - 128).pow(2) + (y as i32 - 128).pow(2) < 75_i32.pow(2) {
            *pixel = image::Rgb([20, 60, 230]);
        }
    }
    fixture.save(&path)?;
    let store = Arc::new(Store::open(&directory.join("state.sqlite3"))?);
    let work = store.create(&directory, "Image input verification")?;
    store.update_session(&work.id, |s| {
        s.attachments = vec![path.canonicalize()?.to_string_lossy().into_owned()];
        Ok(())
    })?;
    let mut reply = String::new();
    let mut original = None;
    for resume in [false, true] {
        let (events, rx) = mpsc::channel();
        let (tx, commands) = tokio::sync::mpsc::unbounded_channel();
        let task_store = store.clone();
        let id = work.id.clone();
        let task = runtime.spawn(async move {
            let result = host::run(task_store, id, events.clone(), commands).await;
            if let Err(e) = &result {
                let _ = events.send(Event::Error(e.to_string()));
            }
            result
        });
        let deadline = Instant::now() + Duration::from_secs(180);
        let mut completed = false;
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_secs(30))? {
                Event::Ready { thread, messages } => {
                    if resume {
                        ensure!(Some(thread) == original, "Changed thread");
                        ensure!(
                            messages
                                .iter()
                                .any(|m| m.role == Role::User && !m.images.is_empty()),
                            "Image missing in resumed history"
                        );
                        std::fs::write(
                            directory.join("resumed-history.json"),
                            serde_json::to_vec_pretty(&messages)?,
                        )?;
                        completed = true;
                        break;
                    }
                    original = Some(thread);
                    tx.send(Command::Send{text:"Descreva em uma frase em português a forma geométrica e as duas cores da imagem anexada. Use a própria imagem; não use ferramentas para ler arquivos e não altere arquivos.".into(),model:None})?;
                }
                Event::Protocol(p) => {
                    if p["method"] == "forge/permission" {
                        return Err(anyhow!("Unexpected permission; not approved"));
                    }
                    if p["method"] == "item/completed"
                        && p["params"]["item"]["type"] == "agentMessage"
                    {
                        reply = p["params"]["item"]["text"].as_str().unwrap_or("").into();
                    }
                    if p["method"] == "turn/completed" {
                        ensure!(p["params"]["turn"]["status"] == "completed", "Turn failed");
                        completed = true;
                        break;
                    }
                }
                Event::Error(e) | Event::SendFailed(e) => return Err(anyhow!(e)),
                _ => {}
            }
        }
        ensure!(completed, "Timed out");
        if resume {
            drop(tx); // The desktop disconnects by closing its command channel.
        } else {
            tx.send(Command::Close)?;
        }
        runtime.block_on(task)??;
    }
    let lower = reply.to_lowercase();
    ensure!(
        lower.contains("azul")
            && lower.contains("vermelh")
            && (lower.contains("círculo") || lower.contains("circulo")),
        "Image description did not match fixture: {reply}"
    );
    ensure!(
        store.session(&work.id)?.attachments.is_empty(),
        "Sent attachment still in draft"
    );
    ensure!(
        store.session(&work.id)?.pending.is_none(),
        "Unresolved send"
    );
    std::fs::write(directory.join("verified-image-response.txt"), reply)?;
    Ok(())
}
