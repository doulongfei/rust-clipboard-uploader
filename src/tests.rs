use super::*;
use capture::Snapshot;
use config::Config;
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};
use storage::Store;
fn target() -> Config {
    Config {
        upload_url: "https://upload.example.com/upload".into(),
        ..Default::default()
    }
}
#[test]
fn unconfigured_legacy_and_insecure_destinations_are_not_armed() {
    for s in [
        "",
        "https://0x0.st",
        "http://example.com",
        "file:///tmp/path",
        "https://x:y@site.example",
    ] {
        let c = Config {
            upload_url: s.into(),
            ..Default::default()
        };
        assert!(c.validate().is_err(), "{s}");
    }
    assert!(config::parse("config_version: 99\nupload_url: https://example.org").is_err());
    assert!(config::parse("not: [valid").is_err());
}
#[test]
fn legacy_config_roundtrip() {
    let s="upload_url: https://example.com/upload\nheaders:\n  X-Key: aaa\nhotkey: null\nresponse: '[0].url'\nauto_watch: true\nmethod: put\n";
    let c = config::parse(s).unwrap();
    c.validate().unwrap();
    assert_eq!(c.method, "PUT");
    assert!(c.auto_watch);
    assert_eq!(c.headers["X-Key"], "aaa");
    assert!(config::parse(&serde_yaml::to_string(&c).unwrap()).unwrap() == c);
}
#[test]
fn docs_examples() {
    let doc = include_str!("../docs/architecture.md");
    let blocks = |lang: &str| {
        doc.split(&format!("\x60\x60\x60{lang}\n"))
            .skip(1)
            .map(|s| s.split("\x60\x60\x60").next().unwrap())
            .collect::<Vec<_>>()
    };
    let configs = blocks("yaml")
        .into_iter()
        .map(|s| config::parse(s).unwrap())
        .collect::<Vec<_>>();
    let responses = blocks("json");
    for c in configs.iter().take(5) {
        c.validate().unwrap();
    }
    assert!(configs[5].validate().is_err());
    assert_eq!(
        upload::parse(&configs[1], responses[0]).unwrap().url,
        "https://cdn.example.com/a.png"
    );
    assert!(upload::parse(&configs[1], responses[1]).is_err());
    assert_eq!(
        upload::parse(&configs[2], responses[2]).unwrap().url,
        "https://cdn.example.com/file/b.png"
    );
    assert_eq!(
        upload::parse(&configs[3], responses[3]).unwrap().url,
        "https://cdn.example.com/c.png"
    );
}
#[test]
fn legacy_paths_and_arrays() {
    let json = r#"{"data":[{"url":"https://cdn.example.com/a.png"}]}"#;
    for rule in ["json.data.url", "json.data[0].url", "json.data.0.url"] {
        let c = Config {
            response: Some(rule.into()),
            ..target()
        };
        assert_eq!(
            upload::parse(&c, json).unwrap().url,
            "https://cdn.example.com/a.png"
        );
    }
    let c = Config {
        response: Some("[0].url".into()),
        ..target()
    };
    assert!(upload::parse(&c, r#"[{"url":"https://cdn.example.com/a"}]"#).is_ok());
}
#[test]
fn imgbed_object_and_array() {
    let mut c = target();
    c.provider = "imgbed".into();
    c.imgbed.prefer_public_url = true;
    assert_eq!(
        upload::parse(&c, r#"{"src":"/file/a"}"#).unwrap().url,
        "https://upload.example.com/file/a"
    );
    let r=upload::parse(&c,r#"[{"src":"/file/a","url":"https://origin.example/a","publicUrl":"https://cdn.example/a"}]"#).unwrap();
    assert_eq!(r.url, "https://cdn.example/a");
    assert_eq!(r.src, "/file/a");
}
#[test]
fn json_pointer_and_type_check() {
    let c=config::parse("upload_url: https://example.com\nresponse_map:\n  success: { path: /ok, equals: true }\n  url_paths: ['/a~1b/~0url']").unwrap();
    assert!(upload::parse(&c, r#"{"ok":true,"a/b":{"~url":"https://cdn.example/x"}}"#).is_ok());
    assert!(upload::parse(
        &c,
        r#"{"ok":"true","a/b":{"~url":"https://cdn.example/x"}}"#
    )
    .is_err());
}
#[test]
fn never_copy_a_failed_response() {
    for s in [
        "",
        "false",
        "<html>oops</html>",
        "javascript:alert(1)",
        "https://x/a\nhttps://x/b",
        "https://a:b@x/a",
        r#"{"bad":1}"#,
    ] {
        assert!(upload::parse(&target(), s).is_err());
    }
    let mut c = target();
    c.response = Some("json.url".into());
    for s in [
        r#"{"url":null}"#,
        r#"{"url":42}"#,
        r#"{"other":"https://x"}"#,
        r#"{"url":{}}"#,
        "not-json",
    ] {
        assert!(upload::parse(&c, s).is_err());
    }
    c.provider = "imgbed".into();
    assert!(upload::parse(&c, r#"{"src":"//other.example/a"}"#).is_err());
}
#[test]
fn distinct_images_same_prefix() {
    let a = vec![255; 4096];
    let mut b = a.clone();
    b[1000] = 0;
    assert_ne!(
        Snapshot::new(a, 32, 32, "自动").hash,
        Snapshot::new(b, 32, 32, "自动").hash
    );
    assert!(!capture::smart(Some(5), Some(6), true));
    assert!(!capture::smart(Some(5), Some(5), false));
    assert!(!capture::smart(None, None, true));
}
#[test]
fn unicode_and_output() {
    let url = "https://img.example.com/file/2026/项目截图项目截图项目截图.png";
    assert!(short(url).chars().count() <= 50);
    assert_eq!(
        capture::formatted("markdown", "https://x/a"),
        "![](<https://x/a>)"
    );
    assert!(capture::formatted("html", "https://x/?a&b").contains("&amp;"));
    assert!(parse_hotkey("cmd+shift+u").is_some());
    assert!(parse_hotkey("zz+u").is_none());
}
#[test]
fn migrate_restore_and_commit_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY,url TEXT,src TEXT,uploaded_at TEXT);INSERT INTO history VALUES(11,'https://old','old','2024');").unwrap();
    drop(old);
    let mut db = Store::at(&path).unwrap();
    assert_eq!(db.list(0, 2, "old").unwrap()[0].id, 11);
    let mut c = target();
    c.cache.mode = "disk".into();
    let s = Snapshot::new(vec![1, 2, 3], 1, 1, "自动");
    db.cache(&c, "uuid", &s).unwrap();
    db.stage("uuid", "sending", storage::now() + 90).unwrap();
    drop(db);
    db = Store::at(&path).unwrap();
    let rows = db.restore(&c).unwrap();
    assert_eq!(rows[0].state, "sending");
    assert_eq!(rows[0].shot.data, s.data);
    let mut other = c.clone();
    other.upload_url = "https://other.example".into();
    assert!(db.restore(&other).unwrap().is_empty());
    db.finish(
        "uuid",
        &s,
        &upload::Link {
            url: "https://cdn.example/1".into(),
            ..Default::default()
        },
        100,
        true,
    )
    .unwrap();
    assert!(db.restore(&c).unwrap().is_empty());
    assert_eq!(db.list(0, 100, "").unwrap().len(), 2);
    assert_eq!(db.list(1, 1, "").unwrap()[0].id, 11);
    db.delete(None).unwrap();
    assert!(db.list(0, 5, "").unwrap().is_empty());
}
fn local(mut c: Config, code: u16, body: &str) -> (Result<upload::Link, upload::Failure>, String) {
    let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    c.upload_url = format!("http://{}/images", tcp.local_addr().unwrap());
    c.confirm_http = true;
    c.validate().unwrap();
    let payload=format!("HTTP/1.1 {code} Mock\r\nContent-Length: {}\r\nRetry-After: 3\r\nLocation: https://invalid.example/\r\nConnection: close\r\n\r\n{body}",body.len());
    let h = thread::spawn(move || {
        let (mut stream, _) = tcp.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut b = Vec::new();
        let mut chunk = [0; 2048];
        loop {
            let n = stream.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            b.extend_from_slice(&chunk[..n]);
            let req = String::from_utf8_lossy(&b).to_lowercase();
            if let Some((head, part)) = req.split_once("\r\n\r\n") {
                let len = head
                    .lines()
                    .find_map(|x| x.strip_prefix("content-length: "))
                    .and_then(|v| v.parse::<usize>().ok());
                if len.is_some_and(|n| part.len() >= n) || part.ends_with("0\r\n\r\n") {
                    break;
                }
            }
        }
        stream.write_all(payload.as_bytes()).unwrap();
        String::from_utf8(b).unwrap()
    });
    let v = upload::send(&upload::client(&c).unwrap(), &c, b"snapshot-a", || {});
    (v, h.join().unwrap())
}
#[test]
fn local_http_multipart() {
    let mut c = target();
    c.file_field = "image".into();
    c.request.fields.insert("album".into(), "notes".into());
    c.headers.insert("X-Key".into(), "example-key".into());
    c.request.query.insert("folder".into(), "a b".into());
    let (r, req) = local(c, 200, "https://cdn.example/a");
    assert_eq!(r.unwrap().url, "https://cdn.example/a");
    for part in [
        "POST /images?folder=a+b",
        "name=\"image\"",
        "snapshot-a",
        "notes",
        "example-key",
    ] {
        assert!(req.contains(part), "{part}")
    }
}
#[test]
fn local_http_binary_json() {
    let mut c = target();
    c.method = "PUT".into();
    c.request.body = "binary".into();
    let (r, req) = local(c.clone(), 200, "https://cdn.example/a");
    assert!(r.is_ok() && req.starts_with("PUT ") && req.ends_with("snapshot-a"));
    c.request.body = "json_base64".into();
    let (r, req) = local(c, 200, "https://cdn.example/a");
    assert!(r.is_ok() && req.ends_with(r#"{"image":"c25hcHNob3QtYQ=="}"#));
}
#[test]
fn local_http_failures() {
    use upload::Failure::*;
    assert!(matches!(local(target(), 429, "").0, Err(Retry(_, Some(3)))));
    for code in [307, 401, 413] {
        assert!(matches!(local(target(), code, "").0, Err(Reject(_))));
    }
    for code in [200, 202, 503] {
        assert!(matches!(local(target(), code, "<html>").0, Err(Unknown(_))));
    }
    let mut c = target();
    c.upload.max_response_bytes = 5;
    assert!(matches!(
        local(c, 200, "https://cdn.example/a").0,
        Err(Unknown(_))
    ));
}
