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
    invalidate(&mut jobs, &cfg, true,None);
    assert_eq!(jobs[0].row.status, Status::Frozen);
    jobs[0].row.status = Status::Waiting(Instant::now());
    cfg.upload_url = "https://other.example/upload".into();
    invalidate(&mut jobs, &cfg, false,None);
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
            let payload = "https://cdn.example.com/done";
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
    let pause_path=dir.path().join("watch.pause");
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
    loop {
        if let Event::Rows(rows, _) = rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            if let Some(r) = rows.first() {
                if matches!(r.status, Status::Waiting(_)) {
                    waiting = true;
                }
                if !r.status.active() {
                    assert_eq!(r.status, Status::Success, "{}", r.message);
                    break;
                }
            }
        }
    }
    assert!(waiting);
    tx.send(Command::Stop).unwrap();
    engine.join().unwrap().unwrap();
    server.join().unwrap();
    let store = Store::at(&dir.path().join("test.db")).unwrap();
    assert_eq!(store.list(0, 5, "").unwrap().len(), 1);
}
