use super::*;
use renovel_domain::{PatchSet, ProjectCreationRequest};

fn fixture() -> (tempfile::TempDir, Actor) {
    let directory = tempfile::tempdir().unwrap();
    let storage = Arc::new(
        Storage::open(
            directory.path().join("test.db"),
            directory.path().join("blobs"),
        )
        .unwrap(),
    );
    let source = storage.ensure_wizard_source(uuid::Uuid::new_v4()).unwrap();
    let text = "第一章 起点\n😀第一句话。重复。重复。\n第二章 远方\n走向远方。";
    let revision = storage
        .append_source_revision(source.id, 0, text.as_bytes(), "UTF-8")
        .unwrap();
    let split = renovel_text::split::preview(text, &Default::default())
        .unwrap()
        .confirm()
        .unwrap();
    let split_revision = storage
        .append_split_revision(
            source.id,
            revision.revision,
            &split.input_hash,
            &serde_json::to_string(&split.options).unwrap(),
            &serde_json::to_vec(&split).unwrap(),
            split.nodes.len() as i64,
            split.chapter_count as i64,
        )
        .unwrap();
    let model = storage
        .create_model("mock", "mock", "Fixture", "{}")
        .unwrap();
    let (template, version) = storage
        .create_template_with_revision("Fixture", None, br#"{"schemaVersion":2}"#)
        .unwrap();
    let snapshot = storage
        .create_project_snapshot(&ProjectCreationRequest {
            project_name: "听书测试".into(),
            source_id: source.id,
            source_revision: revision.revision,
            split_revision: split_revision.revision,
            model_id: model.id,
            template_id: template.id,
            template_revision: version.revision,
            mode: "semi_automatic".into(),
            concurrency: 1,
            target_characters: 300,
            config_json: "{}".into(),
            idempotency_key: uuid::Uuid::new_v4().to_string(),
        })
        .unwrap();
    let progress = directory.path().join("listening");
    fs::create_dir(&progress).unwrap();
    let models = ModelStore::new(directory.path().join("models")).unwrap();
    let mut actor = Actor::new(
        storage,
        models,
        Arc::new(RwLock::new(ListeningSnapshot::default())),
        progress,
        Box::new(|| Ok(Box::new(UnavailableAudio))),
        Arc::new(|_| {}),
    );
    actor.open_project(snapshot.project_id.to_string()).unwrap();
    assert_eq!(actor.state.chapters.len(), 2);
    let loaded = actor.load_chapter(&actor.state.chapters[0].id).unwrap();
    actor.apply_chapter(loaded);
    (directory, actor)
}
fn rewrite(actor: &Actor, text: &str) {
    let snapshot = actor
        .storage
        .get_project_snapshot(actor.project_id().unwrap())
        .unwrap();
    let reader = runtime_core::reader::read_chapter(
        &actor.storage,
        snapshot.project_id,
        &actor.state.chapter_id,
        false,
    )
    .unwrap();
    let revision = actor
        .storage
        .get_source_revision(snapshot.source_id, snapshot.source_revision)
        .unwrap();
    let source_hash = revision.working_blob_hash.as_str();
    let patch = PatchSet {
        plan_id: "fixture".into(),
        chapter_id: actor.state.chapter_id.clone(),
        source_hash: source_hash.into(),
        original_hash: reader["sourceHash"].as_str().unwrap().into(),
        result_hash: runtime_core::sha256_hex(text.as_bytes()),
        quality_status: "accepted".into(),
        patches: vec![],
        budget: None,
    };
    actor
        .storage
        .append_rewrite_revision(
            snapshot.project_id,
            snapshot.source_id,
            snapshot.source_revision,
            snapshot.split_revision,
            &actor.state.chapter_id,
            source_hash,
            "fixture",
            source_hash,
            &uuid::Uuid::new_v4().to_string(),
            &patch,
            text,
            "accepted",
        )
        .unwrap();
}
#[test]
fn shared_reader_falls_back_and_changed_rewrite_blocks_resume() {
    let (_directory, mut actor) = fixture();
    assert_eq!(actor.state.source_type, "original");
    rewrite(&actor, "😀这是改写正文。重复。重复。");
    assert!(
        actor
            .control(ListeningCommand::Resume)
            .unwrap_err()
            .contains("正文已更新")
    );
    let id = actor.state.chapter_id.clone();
    actor.seek(&id, 5).unwrap();
    assert_eq!(actor.state.source_type, "rewrite");
    let read =
        runtime_core::reader::read_chapter(&actor.storage, actor.project_id().unwrap(), &id, false)
            .unwrap();
    assert_eq!(read["contentHash"], actor.state.content_hash);
    assert_eq!(actor.state.sentences[0].text, "😀这是改写正文。");
    rewrite(&actor, "  \n");
    actor.seek(&id, 0).unwrap();
    assert_eq!(actor.state.source_type, "original");
}
#[test]
fn paused_navigation_and_restore_keep_distinct_listening_bookmarks() {
    let (_directory, mut actor) = fixture();
    actor.state.sentence_index = 1;
    actor.state.position_ms = 530;
    actor.control(ListeningCommand::Pause).unwrap();
    let old_generation = actor.state.generation;
    actor.control(ListeningCommand::Next).unwrap();
    assert_eq!(actor.state.state, "paused");
    assert_eq!(actor.state.chapter_index, 1);
    assert_eq!(actor.state.position_ms, 0);
    assert!(actor.state.generation > old_generation);
    actor.control(ListeningCommand::Previous).unwrap();
    actor.state.sentence_index = 1;
    actor.state.position_ms = 530;
    actor.save().unwrap();
    let project = actor.state.project_id.clone();
    let chapter = actor.state.chapter_id.clone();
    // A restarted manager reads the persisted file; plain reading never writes this directory.
    actor.state.project_id.clear();
    actor
        .control(ListeningCommand::Start {
            project_id: project,
            chapter_id: chapter,
            offset_utf16: 0,
            restore: true,
        })
        .unwrap();
    assert_eq!(actor.state.sentence_index, 1);
    assert_eq!(actor.state.position_ms, 530);
}
#[test]
fn late_synthesis_is_deleted_without_clearing_the_new_pending_request() {
    let (directory, mut actor) = fixture();
    actor.stop_audio();
    actor.pending.insert(
        (actor.state.chapter_id.clone(), 0),
        PendingSynthesis {
            started: Instant::now(),
            characters: 3,
        },
    );
    let stale = directory.path().join("stale.wav");
    fs::write(&stale, b"stale").unwrap();
    actor.accept_synthesis(SynthesisResult {
        generation: actor.state.generation - 1,
        chapter_id: actor.state.chapter_id.clone(),
        sentence: 0,
        result: Ok(SegmentAudio {
            generation: 0,
            chapter_id: actor.state.chapter_id.clone(),
            sentence: 0,
            path: stale.clone(),
            duration_ms: 1000,
            synthesis_ms: 20,
            model_load_ms: 0,
        }),
    });
    assert!(!stale.exists());
    assert_eq!(actor.pending.len(), 1);
    assert!(actor.ready.is_empty());
}

fn fake_audio(actor: &Actor, sentence: usize) -> SegmentAudio {
    SegmentAudio {
        generation: actor.state.generation,
        chapter_id: actor.state.chapter_id.clone(),
        sentence,
        path: actor.cache.join(format!("test-{sentence}.wav")),
        duration_ms: 4000,
        synthesis_ms: 1600,
        model_load_ms: 0,
    }
}

#[test]
fn synthesis_advances_multiple_segments_while_the_first_is_still_playing() {
    let (_directory, mut actor) = fixture();
    let path = actor.models.path(&actor.state.model_id).unwrap();
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("installed.json"), b"{}").unwrap();
    actor.state.sentences = split_sentences("第一句。第二句。第三句。第四句。第五句。");
    actor.audio = Some(fake_audio(&actor, 0));
    actor.desired_playing = true;
    let (sender, requests) = mpsc::channel();
    actor.synth = sender;
    actor
        .control(ListeningCommand::Prefetch { segments: 3 })
        .unwrap();
    for sentence in 1..=3 {
        actor.tick().unwrap();
        let SynthesisJob::Generate(request) = requests.try_recv().unwrap() else {
            panic!("expected synthesis")
        };
        assert_eq!(request.sentence, sentence);
        assert_eq!(actor.audio.as_ref().unwrap().sentence, 0);
        actor.accept_synthesis(SynthesisResult {
            generation: actor.state.generation,
            chapter_id: actor.state.chapter_id.clone(),
            sentence,
            result: Ok(fake_audio(&actor, sentence)),
        });
    }
    actor.tick().unwrap();
    assert!(requests.try_recv().is_err());
    assert_eq!(actor.ready.len(), 3);
    actor
        .control(ListeningCommand::Prefetch { segments: 1 })
        .unwrap();
    assert_eq!(actor.ready.len(), 1);
    assert!(
        actor
            .ready
            .contains_key(&(actor.state.chapter_id.clone(), 1))
    );
    assert_eq!(actor.audio.as_ref().unwrap().sentence, 0);
    let restored = Actor::new(
        Arc::clone(&actor.storage),
        Arc::clone(&actor.models),
        Arc::clone(&actor.published),
        actor.progress.clone(),
        Box::new(|| Ok(Box::new(UnavailableAudio))),
        Arc::new(|_| {}),
    );
    assert_eq!(restored.state.prefetch_segments, 1);
    assert!(
        actor
            .control(ListeningCommand::Prefetch { segments: 9 })
            .is_err()
    );
}

#[test]
fn stopping_an_audition_keeps_engine_warm_and_does_not_hide_changed_body() {
    let (_directory, mut actor) = fixture();
    let path = actor.models.path(&actor.state.model_id).unwrap();
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("installed.json"), b"{}").unwrap();
    let (sender, requests) = mpsc::channel();
    actor.synth = sender;
    let chapter = actor.state.chapter_id.clone();
    actor
        .control(ListeningCommand::Preview {
            model_id: actor.state.model_id.clone(),
            speaker_id: actor.state.speaker_id,
        })
        .unwrap();
    actor
        .control(ListeningCommand::Prefetch { segments: 6 })
        .unwrap();
    // A rewrite can arrive while the preview's temporary text is shown.
    actor.state.chapter_id = chapter.clone();
    rewrite(&actor, "修改后的正文。");
    actor.state.chapter_id = "preview".into();
    actor.control(ListeningCommand::Stop).unwrap();
    assert!(
        requests.try_recv().is_err(),
        "audition stop must not unload the engine"
    );
    assert_eq!(actor.state.chapter_id, chapter);
    assert_eq!(actor.state.prefetch_segments, 6);
    assert!(!actor.desired_playing);
    assert!(
        actor
            .control(ListeningCommand::Resume)
            .unwrap_err()
            .contains("正文已更新")
    );
}

#[test]
fn kokoro_prefetch_dispatches_two_distinct_segments_before_either_completes() {
    let (_directory, mut actor) = fixture();
    actor.state.model_id = "kokoro-int8-multi-lang-v1_1".into();
    actor.state.sentences = split_sentences("第一句。第二句。第三句。第四句。");
    let (sender, requests) = mpsc::channel();
    actor.synth = sender;
    actor.prefetch().unwrap();
    let jobs: Vec<_> = requests.try_iter().collect();
    assert_eq!(jobs.len(), synthesis::concurrency(&actor.state.model_id));
    for (sentence, job) in jobs.into_iter().enumerate() {
        let SynthesisJob::Generate(request) = job else {
            panic!("expected synthesis")
        };
        assert_eq!(request.sentence, sentence);
    }
    actor.prefetch().unwrap();
    assert!(
        requests.try_recv().is_err(),
        "pending segments must not be submitted twice"
    );
}

#[test]
fn out_of_order_synthesis_keeps_earlier_request_pending_and_bounds_the_buffer() {
    let (_directory, mut actor) = fixture();
    actor.state.model_id = "kokoro-int8-multi-lang-v1_1".into();
    actor.state.sentences = split_sentences("第一句。第二句。第三句。第四句。");
    let (sender, requests) = mpsc::channel();
    actor.synth = sender;
    // Inject two accepted requests so this also exercises parallel completion
    // on a CI runner with fewer than four CPUs.
    for sentence in 0..2 {
        actor.pending.insert(
            (actor.state.chapter_id.clone(), sentence),
            PendingSynthesis {
                started: Instant::now(),
                characters: 3,
            },
        );
    }
    actor.accept_synthesis(SynthesisResult {
        generation: actor.state.generation,
        chapter_id: actor.state.chapter_id.clone(),
        sentence: 1,
        result: Ok(fake_audio(&actor, 1)),
    });
    actor.publish();
    assert_eq!(actor.state.buffer.preparing_sentence, Some(0));
    assert_eq!(actor.pending.len(), 1);
    assert!(
        !actor
            .ready
            .contains_key(&(actor.state.chapter_id.clone(), 0))
    );
    assert_eq!(
        actor.state.sentence_index, 0,
        "completion must not advance playback"
    );
    actor.prefetch().unwrap();
    assert!(actor.ready.len() + actor.pending.len() <= 3);
    for job in requests.try_iter() {
        let SynthesisJob::Generate(request) = job else {
            panic!("expected synthesis")
        };
        assert_eq!(
            request.sentence, 2,
            "do not repeat a pending or ready sentence"
        );
    }
    actor
        .control(ListeningCommand::Prefetch { segments: 1 })
        .unwrap();
    actor.accept_synthesis(SynthesisResult {
        generation: actor.state.generation,
        chapter_id: actor.state.chapter_id.clone(),
        sentence: 0,
        result: Ok(fake_audio(&actor, 0)),
    });
    assert_eq!(actor.ready.len(), 1);
    assert!(
        actor
            .ready
            .contains_key(&(actor.state.chapter_id.clone(), 0))
    );
}

#[test]
fn changing_speed_invalidates_all_pending_audio_without_restarting_playback() {
    let (directory, mut actor) = fixture();
    actor.audio = Some(fake_audio(&actor, 0));
    let old_generation = actor.state.generation;
    for sentence in 1..3 {
        actor.pending.insert(
            (actor.state.chapter_id.clone(), sentence),
            PendingSynthesis {
                started: Instant::now(),
                characters: 3,
            },
        );
    }
    actor
        .control(ListeningCommand::Speed { speed: 1.5 })
        .unwrap();
    assert!(actor.pending.is_empty());
    assert_eq!(actor.audio.as_ref().unwrap().generation, old_generation);
    for sentence in 1..3 {
        let path = directory.path().join(format!("late-{sentence}.wav"));
        fs::write(&path, b"audio").unwrap();
        let mut audio = fake_audio(&actor, sentence);
        audio.path = path.clone();
        audio.generation = old_generation;
        actor.accept_synthesis(SynthesisResult {
            generation: old_generation,
            chapter_id: actor.state.chapter_id.clone(),
            sentence,
            result: Ok(audio),
        });
        assert!(!path.exists());
    }
    assert!(actor.ready.is_empty());
}

#[test]
fn kokoro_rebuffer_waits_for_one_ahead_but_never_reorders_or_blocks_the_end() {
    let (_directory, mut actor) = fixture();
    actor.state.model_id = "kokoro-int8-multi-lang-v1_1".into();
    actor.state.sentences = split_sentences("第一句。第二句。第三句。");
    actor.state.state = "buffering".into();
    actor
        .ready
        .insert((actor.state.chapter_id.clone(), 0), fake_audio(&actor, 0));
    assert!(actor.playable_audio().is_none());
    actor
        .ready
        .insert((actor.state.chapter_id.clone(), 1), fake_audio(&actor, 1));
    assert_eq!(actor.playable_audio().unwrap().sentence, 0);
    actor.state.sentence_index = 1;
    actor.state.state = "playing".into();
    assert_eq!(
        actor.playable_audio().unwrap().sentence,
        1,
        "do not interrupt continuous playback to fill a reserve"
    );
    actor.state.sentence_index = 2;
    actor.state.state = "buffering".into();
    actor
        .ready
        .insert((actor.state.chapter_id.clone(), 2), fake_audio(&actor, 2));
    assert_eq!(actor.playable_audio().unwrap().sentence, 2);
    actor.state.sentence_index = 0;
    actor.state.prefetch_segments = 1;
    actor
        .ready
        .insert((actor.state.chapter_id.clone(), 0), fake_audio(&actor, 0));
    assert_eq!(
        actor.playable_audio().unwrap().sentence,
        0,
        "respect the single-segment preference"
    );
}
