// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    process::{Command, Output},
};
use tempfile::{TempDir, tempdir};
const CLAIM: &str = r#"{"id":"F001","file":"a.py","line":2,"claim":"Zero divides","trigger":"x=0","expected":"return zero","assumptions":["No guard"],"severity":"high"}"#;
fn git(dir: &Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=/dev/null"
            ])
            .args(args)
            .status()
            .unwrap()
            .success()
    )
}
fn setup() -> TempDir {
    let tmp = tempdir().unwrap();
    let p = tmp.path();
    git(p, &["init", "-q"]);
    fs::write(p.join("a.py"), "def f(x):\n    return 1/x\n").unwrap();
    fs::write(p.join("claims.json"), CLAIM).unwrap();
    fs::write(p.join("settings.toml"), "").unwrap();
    git(p, &["add", "a.py"]);
    tmp
}
fn run(p: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_codedeer"))
        .current_dir(p)
        .env("TEST_PROVIDER_KEY", "unique-credential-placeholder")
        .args([
            "--config",
            "settings.toml",
            "--out",
            "runs",
            "--format",
            "json",
        ])
        .args(args)
        .output()
        .unwrap()
}
fn report(out: Output, code: i32) -> Value {
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}
#[test]
fn lifecycle() {
    let tmp = setup();
    let p = tmp.path();
    let v = report(run(p, &["verify", "claims.json"]), 0);
    assert!(v["head"].is_null());
    assert_eq!(v["changed"][0][1], "added");
    assert_eq!(v["skipped"]["claims.json"], "untracked");
    assert_eq!(v["receipts"][0]["decision"]["verdict"], "UNVERIFIED");
    let receipt = format!("{}/claim-F001.json", v["directory"].as_str().unwrap());
    assert_eq!(
        report(run(p, &["explain", &receipt]), 0)["claim"]["id"],
        "F001"
    );
    assert_eq!(
        report(run(p, &["recheck", &receipt]), 0)["status"],
        "unchanged"
    );
    git(
        p,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-qm",
            "base",
        ],
    );
    let empty = report(run(p, &["verify", "claims.json"]), 0);
    assert_eq!(empty["changed"], json!([]));
    git(p, &["mv", "a.py", "new name.py"]);
    fs::write(p.join(".env"), "sensitive").unwrap();
    fs::write(p.join("b"), [0, 1]).unwrap();
    git(p, &["add", "-f", ".env", "b"]);
    let moved = report(run(p, &["verify", "claims.json"]), 2);
    assert_eq!(moved["changed"][0][1], "renamed");
    assert_eq!(moved["skipped"]["b"], "binary");
    assert_eq!(moved["skipped"][".env"], "sensitive path");
    assert_eq!(
        report(run(p, &["recheck", &receipt]), 0)["status"],
        "stale or unavailable"
    );
    fs::remove_file(p.join("new name.py")).unwrap();
    assert_eq!(
        report(run(p, &["verify", "claims.json"]), 2)["changed"][0][1],
        "deleted"
    );
}
#[test]
fn http_failures() {
    for (status, body) in [
        (401, "unique-credential-placeholder"),
        (429, "busy"),
        (302, "redirect"),
        (200, "bad JSON"),
        (200, r#"{"choices":[{"message":{"content":"oops"}}]}"#),
    ] {
        let tmp = setup();
        let p = tmp.path();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        fs::write(p.join("settings.toml"),format!("[model]\nprovider='openai-compatible'\nname='test'\nbase_url='http://{}/v1'\napi_key_env='TEST_PROVIDER_KEY'\nreasoning_effort='high'",server.local_addr().unwrap())).unwrap();
        let t = std::thread::spawn(move || {
            let (mut client, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&client);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0)
            }
            assert!(headers.contains("Bearer unique-credential-placeholder"));
            assert!(headers.contains("user-agent: codedeer/"));
            assert!(!headers.contains("x-opencode-session"));
            let len = headers
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            let request: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(request["reasoning_effort"], "high");
            let data: Value =
                serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
            assert_eq!(
                data["diff"][0]["added_lines"],
                "1 def f(x):\n2     return 1/x\n"
            );
            write!(client,"HTTP/1.1 {status} reply\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let out = run(p, &["review", "--all"]);
        assert!(!format!("{out:?}").contains("unique-credential-placeholder"));
        let v = report(out, 2);
        assert_eq!(v["incomplete"], true);
        if status != 200 {
            assert_eq!(v["error"], format!("provider HTTP {status}"))
        }
        t.join().unwrap();
    }
}
#[test]
fn limits() {
    for (k, reason) in [
        ("max_requests", "request"),
        ("max_seconds", "time"),
        ("max_context_bytes", "context"),
        ("max_response_bytes", "response"),
    ] {
        let tmp = setup();
        let p = tmp.path();
        fs::write(p.join("settings.toml"),format!("[model]\nprovider='openai-compatible'\nname='test'\nbase_url='http://127.0.0.1:1/v1'\n[review]\n{k}=0")).unwrap();
        let v = report(run(p, &["verify", "claims.json"]), 2);
        assert_eq!(
            v["receipts"][0]["error"],
            format!("{reason} budget exhausted")
        );
        assert_eq!(v["usage"]["requests"], 0);
    }
}

#[test]
fn init_and_filters() {
    let tmp = setup();
    let p = tmp.path();
    let cfg = p.join("custom.toml");
    for success in [true, false] {
        let result = Command::new(env!("CARGO_BIN_EXE_codedeer"))
            .args(["init", "--config"])
            .arg(&cfg)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), success);
    }
    let files = [
        ("ignored.py", "x"),
        ("generated.py", "# DO NOT EDIT"),
        ("unsafe.py", "api_key = 'placeholder'"),
        ("large.py", &"a".repeat(300_000)),
    ];
    for (name, t) in files {
        fs::write(p.join(name), t).unwrap();
        git(p, &["add", name])
    }
    fs::write(p.join("settings.toml"), "[review]\nignore=['ignored.py']").unwrap();
    let v = report(run(p, &["verify", "claims.json"]), 0);
    for (name, reason) in [
        ("ignored.py", "ignored"),
        ("unsafe.py", "possible secret"),
        ("generated.py", "generated"),
        ("large.py", "oversized"),
    ] {
        assert_eq!(v["skipped"][name], reason)
    }
    assert!(!run(p, &["review"]).status.success());
    assert!(
        !run(p, &["verify", "claims.json", "--base", "--help"])
            .status
            .success()
    );
}
#[test]
fn duplicate_claims_and_stale_source() {
    let tmp = setup();
    let p = tmp.path();
    let second = CLAIM.replace("F001", "F002");
    fs::write(p.join("claims.json"), format!("[{CLAIM},{second}]")).unwrap();
    let v = report(run(p, &["verify", "claims.json"]), 0);
    assert_eq!(v["receipts"][0]["aliases"], json!(["F002"]));
    let receipt = format!("{}/claim-F001.json", v["directory"].as_str().unwrap());
    fs::write(p.join("a.py"), "def f(x):\n    return 1\n").unwrap();
    assert_eq!(
        report(run(p, &["recheck", &receipt]), 0)["status"],
        "stale or unavailable"
    );
}
#[cfg(unix)]
#[test]
fn replaced_by_symlink() {
    let tmp = setup();
    let p = tmp.path();
    fs::remove_file(p.join("a.py")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", p.join("a.py")).unwrap();
    let v = report(run(p, &["verify", "claims.json"]), 2);
    assert_eq!(v["skipped"]["a.py"], "link");
}
#[test]
fn clean_terminal_and_full_snapshot() {
    let tmp = setup();
    let p = tmp.path();
    git(
        p,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-qm",
            "base",
        ],
    );
    let out = Command::new(env!("CARGO_BIN_EXE_codedeer"))
        .current_dir(p)
        .args([
            "--config",
            "settings.toml",
            "--out",
            "runs",
            "verify",
            "claims.json",
            "--offline",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("CodeDeer  /  Verification") && text.contains("1 unverified"));
    assert!(!text.contains('\x1b') && !text.contains("##") && !text.contains("{\"supported\""));
    assert!(
        !run(p, &["review", "--all", "--base", "HEAD"])
            .status
            .success()
    );
    let snap = codedeer::git::Snapshot::load(p, Some(":empty:"), &[], None).unwrap();
    assert_eq!(snap.diff.len(), 1);
    assert!(snap.head.is_some() && snap.base.is_none());
}
