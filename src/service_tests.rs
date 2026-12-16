use super::*;

fn fixture() -> Config {
    Config {
        upload_url: "https://example.org/upload".into(),
        auto_watch: true,
        ..Default::default()
    }
}
fn shot(rev: u64) -> Snapshot {
    let mut s = Snapshot::new(vec![1, 2, 3], 1, 1, "自动");
    s.revision = Some(rev);
    s
}

#[test]
fn independent_copy_is_not_a_duplicate() {
    let cfg = fixture();
    let a = shot(5);
    assert!(duplicate(&a, &shot(5), Duration::ZERO, &cfg));
    assert!(!duplicate(&a, &shot(6), Duration::ZERO, &cfg));
    assert!(!duplicate(&a, &shot(5), Duration::from_secs(5), &cfg));
}
#[test]
fn pause_and_target_switch_freeze_pending_work() {
    let mut cfg = fixture();
    let mut jobs = vec![Job::new("one".into(), shot(3), &cfg, 1)];
    invalidate(&mut jobs, &cfg, true, None);
    assert_eq!(jobs[0].row.status, Status::Frozen);
    jobs[0].row.status = Status::Waiting(Instant::now());
    cfg.upload_url = "https://other.example/upload".into();
    invalidate(&mut jobs, &cfg, false, None);
    assert_eq!(jobs[0].row.status, Status::Frozen);
    assert_ne!(jobs[0].target, cfg.target());
}
#[test]
fn thousand_jobs_keep_original_bytes_and_target() {
    let c = fixture();
    for i in 0u64..1000 {
        let mut j = Job::new(
            i.to_string(),
            Snapshot::new(i.to_le_bytes().into(), 1, 2, "自动"),
            &c,
            2,
        );
        let original = j.shot.as_ref().unwrap().data.clone();
        j.row.status = Status::Processing;
        j.row.status = Status::Waiting(Instant::now());
        let other = Snapshot::new((i + 1).to_le_bytes().into(), 1, 2, "手动");
        assert_ne!(original, other.data);
        assert!(Arc::ptr_eq(&original, &j.shot.unwrap().data));
        assert_eq!(j.target, c.target());
    }
}

#[test]
fn background_service_retries_original_when_source_changes() {
    exercise_upload(false);
}

#[test]
fn reparse_after_rule_change_uses_no_new_upload() {
    exercise_upload(true);
}

fn exercise_upload(reparse: bool) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut c = fixture();
    c.auto_watch = false;
    c.upload_url = format!("http://{}/upload", listener.local_addr().unwrap());
    c.confirm_http = true;
    c.request.body = "binary".into();
    c.upload.retry_delays_seconds = vec![1, 2];
    c.validate().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = Store::at(&dir.path().join("test.db")).unwrap();
    let path = dir.path().join("sample.png");
    let original = capture::encode(
        &image::DynamicImage::new_rgba8(8, 8),
        image::ImageFormat::Png,
    )
    .unwrap();
    std::fs::write(&path, &original).unwrap();
    let file = path.clone();
    c.history.thumbnail_enabled = true;
    let mut updated = c.clone();
    updated.response = Some("json.result.image".into());
    let server = thread::spawn(move || {
        for code in [429, 200] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            let mut data = vec![0; original.len()];
            stream.read_exact(&mut data).unwrap();
            assert_eq!(data, original);
            if code == 429 {
                std::fs::write(&file, b"replaced after original request").unwrap();
            }
            let payload = if reparse {
                r#"{"result":{"image":"https://cdn.example.com/done"}}"#
            } else {
                "https://cdn.example.com/done"
            };
            write!(
                stream,
                "HTTP/1.1 {code} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
            .unwrap();
        }
    });
    let (tx, cmd) = unbounded();
    let (events, rx) = unbounded();
    let pause_path = dir.path().join("watch.pause");
    let engine = thread::spawn(move || {
        run(
            Arc::new(c),
            cmd,
            &|e| {
                let _ = events.send(e);
            },
            Ok(db),
            &pause_path,
        )
    });
    tx.send(Command::Read(Some(path))).unwrap();
    let mut waiting = false;
    let mut reparsing = false;
    loop {
        if let Event::Rows(rows, _) = rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            if let Some(r) = rows.first() {
                if matches!(r.status, Status::Waiting(_)) {
                    waiting = true;
                }
                if r.status == Status::Unparsed {
                    assert!(!r.status.retry());
                    if !reparsing {
                        reparsing = true;
                        tx.send(Command::Apply(Arc::new(updated.clone()))).unwrap();
                        tx.send(Command::Reparse(r.id.clone())).unwrap();
                    }
                    continue;
                }
                if !r.status.active() {
                    assert_eq!(r.url, "https://cdn.example.com/done");
                    assert_eq!(r.status, Status::Success, "{}", r.message);
                    break;
                }
            }
        }
    }
    assert!(waiting);
    assert_eq!(reparsing, reparse);
    tx.send(Command::Stop).unwrap();
    engine.join().unwrap().unwrap();
    server.join().unwrap();
    let store = Store::at(&dir.path().join("test.db")).unwrap();
    let rows = store.list(0, 5, "").unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].thumb.is_none());
}

#[test]
fn pause_survives_restart_and_honors_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("watch.pause");
    let c = fixture();
    Pause::Manual.save(&path).unwrap();
    for trial in 0..2 {
        let (tx, rx) = unbounded();
        let p = path.clone();
        let cfg = c.clone();
        let (events, reader) = unbounded();
        let db = Store::at(&dir.path().join("test.db")).unwrap();
        let handle = thread::spawn(move || {
            run(
                Arc::new(cfg),
                rx,
                &|e| {
                    let _ = events.send(e);
                },
                Ok(db),
                &p,
            )
        });
        assert!(matches!(
            reader.recv_timeout(Duration::from_secs(5)),
            Ok(Event::Rows(_, true))
        ));
        if trial == 1 {
            tx.send(Command::Pause(Some(Duration::from_secs(900))))
                .unwrap();
        }
        tx.send(Command::Stop).unwrap();
        handle.join().unwrap().unwrap();
    }
    assert!(matches!(
        Pause::load(&path, now()).unwrap(),
        Pause::Until(_)
    ));
    Pause::Until(500).save(&path).unwrap();
    assert_eq!(Pause::load(&path, 499).unwrap(), Pause::Until(500));
    assert_eq!(Pause::load(&path, 500).unwrap(), Pause::Off);
    std::fs::write(&path, b"oops").unwrap();
    assert!(Pause::load(&path, 10).is_err());
    Pause::Off.save(&path).unwrap();
    assert_eq!(Pause::load(&path, 0).unwrap(), Pause::Off);
}
#[test]
fn frozen_jobs_release_memory_and_disk() {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::at(&dir.path().join("history.db")).unwrap();
    let mut cfg = fixture();
    cfg.cache.mode = "disk".into();
    let s = shot(4);
    db.cache(&cfg, "one", &s).unwrap();
    let mut jobs = vec![Job::new("one".into(), s, &cfg, 1)];
    invalidate(&mut jobs, &cfg, true, Some(&db));
    let deadline = jobs[0].expiry.unwrap();
    assert_eq!(db.restore(&cfg).unwrap()[0].state, "frozen");
    assert!(expire(&mut jobs[0], deadline, Some(&db)));
    assert!(jobs[0].shot.is_none() && !jobs[0].row.status.retry());
    assert!(db.restore(&cfg).unwrap().is_empty());
}
#[test]
fn interleaved_directory_fingerprint_is_bounded() {
    let c = fixture();
    let mut recent = Recent::default();
    let first = shot(1);
    let mut directory = shot(1);
    directory.source = "目录";
    directory.revision = None;
    let mut file_first = Recent::default();
    file_first.remember(&directory);
    assert!(file_first.contains(&first, &c));
    assert!(!file_first.contains(&shot(2), &c));
    recent.remember(&first);
    recent.remember(&shot(2));
    assert!(recent.contains(&directory, &c));
    assert!(!recent.contains(&shot(3), &c));
    for i in 4..250 {
        recent.remember(&shot(i));
    }
    assert_eq!(recent.0.len(), 128);
    assert!(recent.0.iter().all(|(s, _)| s.data.is_empty()));
}
#[test]
fn late_upload_never_overwrites_newer_clipboard() {
    assert!(!capture::smart(Some(11), Some(12), false));
    assert!(!capture::smart(Some(11), Some(11), false));
    assert!(!capture::smart(Some(12), Some(13), true));
    #[cfg(target_os = "macos")]
    assert!(capture::smart(Some(12), Some(12), true));
}

// Run the real acquisition, scheduler, HTTP, response mapping and SQLite paths.
// Only generated images and a loopback listener are involved.
#[test]
fn thousand_generated_uploads_over_loopback() {
    use std::io::{BufRead, BufReader, Read, Write};
    const COUNT: usize = 1000;
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut c = fixture();
    c.auto_watch = false;
    c.upload_url = format!("http://{}/upload", server.local_addr().unwrap());
    c.confirm_http = true;
    c.request.body = "binary".into();
    c.response = Some("json.result.url".into());
    let host = thread::spawn(move || {
        for i in 0..COUNT {
            let (mut sock, _) = server.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut r = BufReader::new(&sock);
            let mut len = 0;
            loop {
                let mut line = String::new();
                assert!(r.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    len = n.trim().parse::<usize>().unwrap();
                }
            }
            assert!((8..4096).contains(&len));
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            assert_eq!(&body[..8], b"\x89PNG\r\n\x1a\n");
            let payload = serde_json::json!({"result":{"url":format!("https://cdn.example/{i}")}})
                .to_string();
            write!(
                sock,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
            .unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let marker = dir.path().join("pause");
    let db = Store::at(&path).unwrap();
    let (tx, cmd) = unbounded();
    let (events, rx) = unbounded();
    let worker = thread::spawn(move || {
        run(
            Arc::new(c),
            cmd,
            &|event| {
                let _ = events.send(event);
            },
            Ok(db),
            &marker,
        )
    });
    let mut submitted = 0;
    let mut completed = 0;
    while completed < COUNT {
        while submitted < COUNT && submitted < completed + 8 {
            tx.send(Command::Test).unwrap();
            submitted += 1;
        }
        match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            Event::Refresh => completed += 1,
            Event::Rows(rows, _) => assert!(rows.len() <= 100),
            Event::Notice(n) => assert_eq!(n, "上传成功"),
            _ => {}
        }
    }
    tx.send(Command::Stop).unwrap();
    worker.join().unwrap().unwrap();
    host.join().unwrap();
    let db = Store::at(&path).unwrap();
    let count: usize =
        db.0.query_row("SELECT COUNT(DISTINCT url) FROM history", [], |r| r.get(0))
            .unwrap();
    assert_eq!(count, COUNT);
}
