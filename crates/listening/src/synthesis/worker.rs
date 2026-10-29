use super::*;

struct WorkerControl<'a> {
    receive: &'a mpsc::Receiver<SynthesisJob>,
    complete: &'a mpsc::Sender<SynthesisResult>,
    generation: &'a Arc<AtomicU64>,
    validating: &'a std::sync::atomic::AtomicBool,
}

enum Next {
    Request(SynthesisRequest),
    Release,
    Closed,
}

pub fn worker(
    models: Arc<ModelStore>,
    cache: PathBuf,
    generation: Arc<AtomicU64>,
) -> (mpsc::Sender<SynthesisJob>, mpsc::Receiver<SynthesisResult>) {
    let (send, receive) = mpsc::channel();
    let (complete, results) = mpsc::channel();
    std::thread::spawn(move || {
        let mut next = Next::Release;
        loop {
            while models.validating.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(50));
            }
            let request = match next {
                Next::Closed => break,
                Next::Request(request) => request,
                Next::Release => match receive.recv() {
                    Ok(SynthesisJob::Generate(request)) => request,
                    Ok(SynthesisJob::Release) => continue,
                    Err(_) => break,
                },
            };
            next = Next::Release;
            if request.generation != generation.load(Ordering::Acquire) {
                continue;
            }
            let started = Instant::now();
            let loaded = model(&request.model_id)
                .and_then(|manifest| Engine::load(manifest, &models.verify(&request.model_id)?));
            match loaded {
                Ok(engine) => {
                    *models.active.lock().unwrap() = request.model_id.clone();
                    let load_ms = started.elapsed().as_millis() as u64;
                    let synthesize = |request: &SynthesisRequest, load_ms| {
                        generate_audio(&engine, &cache, &generation, request, load_ms)
                    };
                    let lanes = concurrency(&request.model_id);
                    let control = WorkerControl {
                        receive: &receive,
                        complete: &complete,
                        generation: &generation,
                        validating: &models.validating,
                    };
                    next = run_loaded_model(request, load_ms, lanes, &control, &synthesize);
                    // Scoped workers have finished before dropping the only model
                    // and releasing the validation/model-switch lock.
                    drop(engine);
                    models.active.lock().unwrap().clear();
                }
                Err(error) => complete_request(&complete, &request, Err(error)),
            }
        }
        models.active.lock().unwrap().clear();
    });
    (send, results)
}

fn run_loaded_model(
    first: SynthesisRequest,
    load_ms: u64,
    lanes: usize,
    control: &WorkerControl<'_>,
    synthesize: &(impl Fn(&SynthesisRequest, u64) -> Result<SegmentAudio, String> + Sync),
) -> Next {
    let model_id = first.model_id.clone();
    let generation = control.generation;
    let complete = control.complete;
    let (jobs, requests) = mpsc::channel::<(SynthesisRequest, u64)>();
    let requests = Mutex::new(requests);
    std::thread::scope(|scope| {
        for _ in 0..lanes {
            let requests = &requests;
            scope.spawn(move || {
                loop {
                    // The receiver lock protects dequeue only, never inference.
                    let Ok((request, load_ms)) = requests.lock().unwrap().recv() else {
                        break;
                    };
                    if request.generation != generation.load(Ordering::Acquire) {
                        continue;
                    }
                    let result = synthesize(&request, load_ms);
                    complete_request(complete, &request, result);
                }
            });
        }
        let _ = jobs.send((first, load_ms));
        let mut last_request = Instant::now();
        let next = loop {
            if control.validating.load(Ordering::Acquire)
                || last_request.elapsed() > Duration::from_secs(300)
            {
                break Next::Release;
            }
            match control.receive.recv_timeout(Duration::from_millis(100)) {
                Ok(SynthesisJob::Generate(request)) => {
                    if request.generation != generation.load(Ordering::Acquire) {
                        continue;
                    }
                    if request.model_id != model_id {
                        break Next::Request(request);
                    }
                    let _ = jobs.send((request, 0));
                    last_request = Instant::now();
                }
                Ok(SynthesisJob::Release) => break Next::Release,
                Err(mpsc::RecvTimeoutError::Disconnected) => break Next::Closed,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        };
        // Drain accepted requests before validation; stale generations are skipped.
        drop(jobs);
        next
    })
}

fn complete_request(
    complete: &mpsc::Sender<SynthesisResult>,
    request: &SynthesisRequest,
    result: Result<SegmentAudio, String>,
) {
    let completed = SynthesisResult {
        generation: request.generation,
        chapter_id: request.chapter_id.clone(),
        sentence: request.sentence,
        result,
    };
    if let Err(undelivered) = complete.send(completed) {
        if let Ok(audio) = undelivered.0.result {
            let _ = fs::remove_file(audio.path);
        }
    }
}

fn generate_audio(
    engine: &Engine,
    cache: &Path,
    generation: &Arc<AtomicU64>,
    request: &SynthesisRequest,
    model_load_ms: u64,
) -> Result<SegmentAudio, String> {
    let started = Instant::now();
    let (samples, rate) = engine.generate(
        &request.text,
        request.speaker,
        request.speed,
        Arc::clone(generation),
        request.generation,
    )?;
    fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let path = cache.join(format!(
        "{}-{}.wav",
        request.generation,
        uuid::Uuid::new_v4()
    ));
    if let Err(error) = write_wave(&path, &samples, rate) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    Ok(SegmentAudio {
        generation: request.generation,
        chapter_id: request.chapter_id.clone(),
        sentence: request.sentence,
        path,
        duration_ms: samples.len() as u64 * 1000 / rate as u64,
        synthesis_ms: started.elapsed().as_millis() as u64,
        model_load_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    fn request(sentence: usize) -> SynthesisRequest {
        SynthesisRequest {
            generation: 0,
            chapter_id: "chapter".into(),
            sentence,
            text: "测试。".into(),
            model_id: "kokoro-int8-multi-lang-v1_1".into(),
            speaker: 3,
            speed: 1.0,
        }
    }

    fn audio(request: &SynthesisRequest) -> SegmentAudio {
        SegmentAudio {
            generation: request.generation,
            chapter_id: request.chapter_id.clone(),
            sentence: request.sentence,
            path: PathBuf::new(),
            duration_ms: 1000,
            synthesis_ms: 100,
            model_load_ms: 0,
        }
    }

    #[test]
    fn free_lane_accepts_more_work_before_the_slow_first_segment_finishes() {
        let (send, receive) = mpsc::channel();
        let (complete, results) = mpsc::channel();
        let (started, starts) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let blocked = Mutex::new(blocked);
        let peak = Arc::new(AtomicUsize::new(0));
        let observed_peak = Arc::clone(&peak);
        let worker = std::thread::spawn(move || {
            let generation = Arc::new(AtomicU64::new(0));
            let validating = AtomicBool::new(false);
            let active = AtomicUsize::new(0);
            let control = WorkerControl {
                receive: &receive,
                complete: &complete,
                generation: &generation,
                validating: &validating,
            };
            run_loaded_model(request(0), 0, 2, &control, &|request, _| {
                let count = active.fetch_add(1, Ordering::AcqRel) + 1;
                observed_peak.fetch_max(count, Ordering::AcqRel);
                started.send(request.sentence).unwrap();
                if request.sentence == 0 {
                    blocked
                        .lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(5))
                        .unwrap();
                }
                active.fetch_sub(1, Ordering::AcqRel);
                Ok(audio(request))
            })
        });
        assert_eq!(starts.recv_timeout(Duration::from_secs(5)).unwrap(), 0);
        for sentence in 1..=2 {
            send.send(SynthesisJob::Generate(request(sentence)))
                .unwrap();
            assert_eq!(
                starts.recv_timeout(Duration::from_secs(5)).unwrap(),
                sentence
            );
            assert_eq!(
                results
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .sentence,
                sentence
            );
        }
        send.send(SynthesisJob::Release).unwrap();
        assert!(
            !worker.is_finished(),
            "model lifetime must include every active synthesis"
        );
        release.send(()).unwrap();
        assert_eq!(
            results
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .sentence,
            0
        );
        assert!(matches!(worker.join().unwrap(), Next::Release));
        assert_eq!(peak.load(Ordering::Acquire), 2);
    }

    #[test]
    fn queued_old_generation_is_skipped_before_switching_models() {
        let (send, receive) = mpsc::channel();
        let (complete, results) = mpsc::channel();
        let (started, starts) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let blocked = Mutex::new(blocked);
        let generation = Arc::new(AtomicU64::new(0));
        let worker_generation = Arc::clone(&generation);
        let worker = std::thread::spawn(move || {
            let validating = AtomicBool::new(false);
            let control = WorkerControl {
                receive: &receive,
                complete: &complete,
                generation: &worker_generation,
                validating: &validating,
            };
            run_loaded_model(request(0), 0, 1, &control, &|request, _| {
                started.send(request.sentence).unwrap();
                blocked
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
                Ok(audio(request))
            })
        });
        assert_eq!(starts.recv_timeout(Duration::from_secs(5)).unwrap(), 0);
        send.send(SynthesisJob::Generate(request(1))).unwrap();
        generation.store(1, Ordering::Release);
        let mut next = request(2);
        next.generation = 1;
        next.model_id = crate::catalog::DEFAULT_MODEL.into();
        send.send(SynthesisJob::Generate(next)).unwrap();
        release.send(()).unwrap();
        let Next::Request(next) = worker.join().unwrap() else {
            panic!("model switch lost")
        };
        assert_eq!(next.generation, 1);
        assert_eq!(next.model_id, crate::catalog::DEFAULT_MODEL);
        assert!(starts.try_recv().is_err());
        assert_eq!(
            results.try_iter().count(),
            1,
            "old queued audio must not be synthesized"
        );
    }

    #[test]
    fn parallelism_keeps_small_devices_and_the_light_voice_serial() {
        assert_eq!(concurrency_for("kokoro-int8-multi-lang-v1_1", 2), 1);
        assert_eq!(concurrency_for("kokoro-int8-multi-lang-v1_1", 4), 2);
        assert_eq!(concurrency_for("kokoro-multi-lang-v1_1", 24), 2);
        assert_eq!(concurrency_for(crate::catalog::DEFAULT_MODEL, 24), 1);
    }
}
