// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use similar::TextDiff;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

const FILE: u64 = 256 * 1024;
const TOTAL: usize = 32 * 1024 * 1024;

pub fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s))
}
pub fn valid(p: &str) -> bool {
    !p.contains(['\\', ':'])
        && !p.chars().any(char::is_control)
        && p.split('/').all(|s| {
            !matches!(s, "" | "." | "..")
                && !s.eq_ignore_ascii_case(".git")
                && !s.ends_with([' ', '.'])
        })
}
fn excluded(p: &str, ignore: &[String]) -> Option<&'static str> {
    let l = p.to_lowercase();
    if !valid(p) {
        return Some("unsafe path");
    }
    if ignore
        .iter()
        .any(|i| p == i || p.starts_with(&format!("{i}/")))
    {
        return Some("ignored");
    }
    if l.split('/').any(|s| {
        s.starts_with(".env")
            || matches!(
                s,
                ".ssh"
                    | ".aws"
                    | ".npmrc"
                    | ".netrc"
                    | ".pypirc"
                    | ".git-credentials"
                    | ".docker"
                    | ".kube"
            )
            || [
                "secret",
                "credential",
                "id_rsa",
                "id_ed25519",
                "private_key",
                "password",
            ]
            .iter()
            .any(|k| s.contains(k))
    }) || [".key", ".pem", ".p12", ".pfx", ".jks"]
        .iter()
        .any(|e| l.ends_with(e))
    {
        return Some("sensitive path");
    }
    if l.contains(".generated.") || l.ends_with(".min.js") || l.ends_with("_pb2.py") {
        return Some("generated");
    }
    None
}
pub fn sensitive(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    [
        "-----begin private",
        "private key-----",
        "ghp_",
        "github_pat_",
        "akia",
        "authorization: bearer ",
        "api_key=",
        "api-key:",
        "token =",
        "secret =",
        "://user:",
        "api_key =",
        "password=",
        "password =",
        "token=",
        "secret=",
    ]
    .iter()
    .any(|x| l.contains(x))
        || l.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .any(|w| w.starts_with("sk-") && w.len() > 12)
        || std::env::var("CODEDEER_API_KEY").is_ok_and(|k| !k.is_empty() && s.contains(&k))
}
fn source(bytes: Vec<u8>, key: Option<&str>) -> Result<String, &'static str> {
    if bytes.len() > FILE as usize {
        return Err("oversized");
    }
    if bytes.contains(&0) {
        return Err("binary");
    }
    let s = String::from_utf8(bytes)
        .map_err(|_| "non-UTF8")?
        .replace("\r\n", "\n");
    if sensitive(&s) || key.is_some_and(|k| s.contains(k)) {
        return Err("possible secret");
    }
    if s.lines()
        .take(5)
        .any(|l| l.contains("DO NOT EDIT") || l.contains("@generated"))
    {
        return Err("generated");
    }
    Ok(s)
}
pub fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>> {
    ensure!(path.is_file(), "expected regular file");
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= max, "file too large");
    Ok(bytes)
}
fn git(root: &Path, args: &[&str], input: Vec<u8>) -> Result<Vec<u8>> {
    let mut c = Command::new("git")
        .current_dir(root)
        .args([
            "--no-pager",
            "--no-replace-objects",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut stdin = c.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let mut out = vec![];
    c.stdout
        .take()
        .unwrap()
        .take(TOTAL as u64 + 1)
        .read_to_end(&mut out)?;
    if out.len() > TOTAL {
        let _ = c.kill();
        let _ = c.wait();
        bail!("Git output exceeded snapshot limit")
    }
    ensure!(c.wait()?.success(), "git {} failed", args[0]);
    writer.join().unwrap()?;
    Ok(out)
}
fn list(root: &Path, args: &[&str]) -> Result<Vec<String>> {
    Ok(String::from_utf8(git(root, args, vec![])?)?
        .split_terminator('\0')
        .map(String::from)
        .collect())
}
#[derive(Serialize, Debug)]
pub struct Line {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
}
#[derive(Serialize, Debug)]
pub struct Change {
    pub path: String,
    pub from: Option<String>,
    pub status: &'static str,
    pub hunks: Vec<Vec<Line>>,
}
#[derive(Default)]
pub struct Snapshot {
    pub head: Option<String>,
    pub base: Option<String>,
    pub old: BTreeMap<String, String>,
    pub files: BTreeMap<String, String>,
    pub diff: Vec<Change>,
    pub skipped: BTreeMap<String, &'static str>,
}
impl Snapshot {
    pub fn load(
        root: &Path,
        base: Option<&str>,
        ignore: &[String],
        key: Option<&str>,
    ) -> Result<Self> {
        ensure!(
            git(root, &["rev-parse", "--show-prefix"], vec![])?
                .trim_ascii()
                .is_empty(),
            "run from repository root"
        );
        let resolve = |rev: &str| -> Result<String> {
            let out = git(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    &format!("{rev}^{{commit}}"),
                ],
                vec![],
            )?;
            Ok(String::from_utf8(out)?.trim().into())
        };
        let head = resolve("HEAD").ok();
        if head.is_none() {
            git(root, &["symbolic-ref", "HEAD"], vec![])?;
        }
        let base = match base {
            Some(":empty:") => None,
            Some(b) => Some(resolve(b).context("invalid base")?),
            None => head.clone(),
        };
        let mut s = Self {
            head,
            base,
            ..Default::default()
        };
        let mut total = 0;
        let mut tracked = BTreeSet::new();
        let canonical_root = root.canonicalize()?;
        for item in list(root, &["ls-files", "--stage", "-z"])? {
            let (meta, p) = item.split_once('\t').context("invalid index")?;
            tracked.insert(p.to_owned());
            if let Some(reason) = excluded(p, ignore) {
                s.skipped.insert(p.into(), reason);
                continue;
            }
            if !meta.starts_with("100") || !meta.ends_with(" 0") {
                s.skipped.insert(p.into(), "link, submodule or conflict");
                continue;
            }
            let mut path = root.to_owned();
            for part in p.split('/') {
                path.push(part);
                match fs::symlink_metadata(&path) {
                    Ok(m) if m.is_symlink() || fs::read_link(&path).is_ok() => {
                        s.skipped.insert(p.into(), "link");
                        break;
                    }
                    Ok(_) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(e) => return Err(e.into()),
                }
            }
            if s.skipped.contains_key(p) || !path.exists() {
                continue;
            }
            if !path.is_file() || !path.canonicalize()?.starts_with(&canonical_root) {
                s.skipped.insert(p.into(), "unsafe file");
                continue;
            }
            if path.metadata()?.len() > FILE {
                s.skipped.insert(p.into(), "oversized");
                continue;
            }
            let bytes = read_limited(&path, FILE)?;
            total += bytes.len();
            ensure!(total <= TOTAL, "snapshot exceeds 32 MiB");
            match source(bytes, key) {
                Ok(t) => {
                    s.files.insert(p.into(), t);
                }
                Err(r) => {
                    s.skipped.insert(p.into(), r);
                }
            }
        }
        if let Some(b) = &s.base {
            let mut jobs = vec![];
            let mut input = String::new();
            let mut size = 0;
            for item in list(root, &["ls-tree", "-rlz", b])? {
                let (meta, p) = item.split_once('\t').context("invalid tree")?;
                if s.skipped.contains_key(p) {
                    continue;
                }
                if let Some(r) = excluded(p, ignore) {
                    s.skipped.insert(p.into(), r);
                    continue;
                }
                if !meta.starts_with("100") {
                    s.skipped.insert(p.into(), "link or submodule");
                    continue;
                }
                let fields: Vec<_> = meta.split_whitespace().collect();
                let n: usize = fields[3].parse()?;
                if n > FILE as usize {
                    s.skipped.insert(p.into(), "oversized base");
                    continue;
                }
                size += n + 100;
                ensure!(size <= TOTAL, "base exceeds 32 MiB");
                input.push_str(fields[2]);
                input.push('\n');
                jobs.push((p.to_owned(), n));
            }
            let data = git(root, &["cat-file", "--batch"], input.into_bytes())?;
            let mut rest = data.as_slice();
            for (p, n) in jobs {
                let i = rest
                    .iter()
                    .position(|&b| b == b'\n')
                    .context("missing blob")?
                    + 1;
                ensure!(rest.len() > i + n && rest[i + n] == b'\n', "invalid blob");
                match source(rest[i..i + n].to_vec(), key) {
                    Ok(t) => {
                        s.old.insert(p, t);
                    }
                    Err(r) => {
                        s.skipped.insert(p, r);
                    }
                }
                rest = &rest[i + n + 1..];
            }
        }
        s.files.retain(|p, _| !s.skipped.contains_key(p));
        for p in list(root, &["ls-files", "--others", "--exclude-standard", "-z"])? {
            if !tracked.contains(&p) {
                s.skipped.entry(p).or_insert("untracked");
            }
        }
        let lines: usize = s
            .files
            .values()
            .chain(s.old.values())
            .map(|t| t.lines().count())
            .sum();
        ensure!(lines <= 500_000, "snapshot exceeds 500,000 lines");
        s.changes();
        Ok(s)
    }
    fn changes(&mut self) {
        let deleted: BTreeMap<_, _> = self
            .old
            .iter()
            .filter(|(p, _)| !self.files.contains_key(*p))
            .map(|(p, t)| (p.clone(), t))
            .collect();
        let mut by_content: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
        for (p, t) in &deleted {
            by_content.entry(t).or_default().push(p);
        }
        let mut renamed = BTreeSet::new();
        for (p, t) in &self.files {
            if self.old.get(p) == Some(t) {
                continue;
            }
            let from = if !self.old.contains_key(p) {
                by_content.get_mut(t.as_str()).and_then(Vec::pop).cloned()
            } else {
                None
            };
            if let Some(f) = &from {
                renamed.insert(f.clone());
            }
            let status = if from.is_some() {
                "renamed"
            } else if self.old.contains_key(p) {
                "modified"
            } else {
                "added"
            };
            let before = self
                .old
                .get(from.as_ref().unwrap_or(p))
                .map_or("", String::as_str);
            self.diff.push(change(p, from, status, before, t));
        }
        for (p, t) in deleted {
            if renamed.contains(&p) {
                continue;
            }
            self.diff.push(change(&p, None, "deleted", t, ""));
        }
    }
}
fn change(p: &str, from: Option<String>, status: &'static str, a: &str, b: &str) -> Change {
    let d = TextDiff::configure()
        .timeout(Duration::from_millis(100))
        .diff_lines(a, b);
    let hunks = d
        .grouped_ops(2)
        .iter()
        .map(|ops| {
            ops.iter()
                .flat_map(|op| d.iter_changes(op))
                .map(|c| Line {
                    old: c.old_index().map(|n| n + 1),
                    new: c.new_index().map(|n| n + 1),
                    text: c.value().to_owned(),
                })
                .collect()
        })
        .collect();
    Change {
        path: p.into(),
        from,
        status,
        hunks,
    }
}
#[test]
fn coordinates() {
    let d = change("x", None, "modified", "a\nb\n", "b\nc\n");
    let h = &d.hunks[0];
    assert_eq!((h[0].old, h[0].new), (Some(1), None));
    assert_eq!((h[1].old, h[1].new), (Some(2), Some(1)));
    assert_eq!(h[2].old, None);
    for p in [
        "../x",
        "/x",
        "C:/x",
        "a\\b",
        ".git/config",
        ".env.local",
        "key.pem",
    ] {
        assert!(excluded(p, &[]).is_some())
    }
}
