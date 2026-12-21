// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use crate::git::{Snapshot, hash, valid};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// Deliberately narrow. These are search hints, not resolved symbols.
fn declaration(line: &str) -> Option<&str> {
    let (prefix, _) = line.split_once('(')?;
    let mut words = prefix.split_whitespace().rev();
    let name = words.next()?;
    matches!(words.next()?, "def" | "fn" | "function" | "func").then_some(name)
}

fn calls(line: &str) -> impl Iterator<Item = &str> {
    line.match_indices('(').filter_map(|(i, _)| {
        let prefix = line[..i].trim_end();
        let name = prefix
            .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
            .next()?;
        (name.len() >= 3
            && name.len() <= 128
            && !prefix[..prefix.len() - name.len()].ends_with('.')
            && !matches!(name, "if" | "for" | "while" | "return" | "match" | "switch"))
        .then_some(name)
    })
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Evidence {
    pub id: String,
    pub file: String,
    pub previous: bool,
    pub start: usize,
    pub end: usize,
    pub file_hash: String,
    pub lines: BTreeMap<usize, String>,
}
#[derive(Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tool {
    GetDiff,
    ReadFile {
        path: String,
        start: usize,
        end: usize,
    },
    SearchSymbol {
        query: String,
    },
    FindReferences {
        query: String,
    },
    GetPreviousVersion {
        path: String,
    },
}
impl Snapshot {
    /// Look for a direct callee and callers (including tests) in filtered source.
    pub(crate) fn related(&self, loc: &Evidence, line: usize) -> Vec<Evidence> {
        let source = &loc.lines[&line];
        let mut owner = None;
        let mut guard = None;
        let first = line.saturating_sub(32).max(1);
        for (i, raw) in self.files[&loc.file]
            .lines()
            .enumerate()
            .take(line)
            .skip(first - 1)
        {
            let text = raw.trim_start();
            if text.starts_with('#') || text.starts_with("//") {
                continue;
            }
            if let Some(name) = declaration(text) {
                owner = Some(name);
                guard = None;
            } else if owner.is_some() && !text.is_empty() && text == raw {
                owner = None;
                guard = None;
            } else if owner.is_some()
                && i + 1 < loc.start
                && (text.starts_with("if ")
                    || text.starts_with("if(")
                    || text.starts_with("guard "))
            {
                guard = Some((&loc.file, i + 1, (i + 3).min(loc.start - 1)));
            }
        }
        let callee = calls(source).find(|name| Some(*name) != owner);
        let Some(ext) = std::path::Path::new(&loc.file).extension() else {
            return vec![];
        };
        if owner.is_none() && callee.is_none() {
            return vec![];
        }
        let mut definitions = vec![];
        let mut callers = vec![];
        let mut owner_count = 0;
        for (path, text) in &self.files {
            if std::path::Path::new(path).extension() != Some(ext) {
                continue;
            }
            for (i, raw) in text.lines().enumerate() {
                let n = i + 1;
                let row = raw.trim_start();
                if row.starts_with('#') || row.starts_with("//") || !row.contains('(') {
                    continue;
                }
                if let Some(name) = declaration(row) {
                    if Some(name) == owner {
                        owner_count += 1;
                    }
                    if Some(name) == callee && definitions.len() < 2 {
                        definitions.push((path, n, n + 5));
                    }
                } else if callers.len() < 2
                    && owner
                        .is_some_and(|name| name.len() >= 3 && calls(row).any(|call| call == name))
                    && (path != &loc.file || !loc.lines.contains_key(&n))
                {
                    callers.push((path, n.saturating_sub(2).max(1), n + 1));
                }
            }
        }
        if definitions.len() != 1 {
            definitions.clear();
        }
        definitions.extend(guard);
        if owner_count == 1 {
            definitions.extend(callers);
        }
        let mut extra: Vec<Evidence> = vec![];
        for (path, start, end) in definitions {
            if std::iter::once(loc)
                .chain(&extra)
                .any(|e| &e.file == path && start <= e.end && end >= e.start)
            {
                continue;
            }
            if let Ok(e) = self.snippet(path, false, start, end)
                && serde_json::to_vec(&e).is_ok_and(|v| v.len() <= 1024)
            {
                extra.push(e);
            }
            if extra.len() == 2 {
                break;
            }
        }
        extra
    }
    pub fn snippet(
        &self,
        path: &str,
        previous: bool,
        start: usize,
        end: usize,
    ) -> Result<Evidence> {
        ensure!(
            valid(path) && start > 0 && end >= start && end - start < 40,
            "invalid range or path"
        );
        let t = if previous { &self.old } else { &self.files }
            .get(path)
            .context("source unavailable")?;
        let mut lines = BTreeMap::new();
        let mut size = 0;
        for (i, line) in t.lines().enumerate().skip(start - 1).take(end - start + 1) {
            size += line.len();
            ensure!(size <= 8192, "snippet too large");
            lines.insert(i + 1, line.to_owned());
        }
        let end = *lines.keys().next_back().context("line outside file")?;
        let file_hash = hash(t);
        let id = format!(
            "E{}",
            &hash(&format!("{path}:{previous}:{start}:{end}:{file_hash}"))[..16]
        );
        Ok(Evidence {
            id,
            file: path.into(),
            previous,
            start,
            end,
            file_hash,
            lines,
        })
    }
    pub fn tool(&self, tool: Tool) -> Result<Vec<Evidence>> {
        let mut out = vec![];
        match tool {
            Tool::ReadFile { path, start, end } => {
                out.push(self.snippet(&path, false, start, end)?)
            }
            Tool::GetPreviousVersion { path } => out.push(self.snippet(&path, true, 1, 40)?),
            Tool::GetDiff => {
                for d in &self.diff {
                    for h in &d.hunks {
                        for l in h {
                            let e = match (l.old, l.new) {
                                (Some(i), None) => self.snippet(&d.path, true, i, i),
                                (None, Some(i)) => self.snippet(&d.path, false, i, i),
                                _ => continue,
                            };
                            if let Ok(e) = e {
                                out.push(e)
                            }
                            if out.len() == 12 {
                                return Ok(out);
                            }
                        }
                    }
                }
            }
            Tool::SearchSymbol { query } | Tool::FindReferences { query } => {
                ensure!(
                    !query.trim().is_empty() && query.len() <= 128,
                    "invalid query"
                );
                for (p, t) in &self.files {
                    for (i, l) in t.lines().enumerate() {
                        if l.contains(&query)
                            && let Ok(e) = self.snippet(p, false, i + 1, i + 1)
                        {
                            out.push(e)
                        }
                        if out.len() == 8 {
                            return Ok(out);
                        }
                    }
                }
            }
        }
        Ok(out)
    }
}
#[test]
fn related_code_is_bounded_and_skips_ambiguous_names() {
    let mut s = Snapshot::default();
    s.files.insert(
        "a.py".into(),
        "def display():\n    return lookup()\n".into(),
    );
    s.files
        .insert("b.py".into(), "def lookup():\n    return None\n".into());
    s.files.insert(
        "test.py".into(),
        "# display()\nassert redisplay()\nassert display()\n".into(),
    );
    s.files.insert("x.js".into(), "function lookup() {}".into());
    let loc = s.snippet("a.py", false, 1, 2).unwrap();
    let found = s.related(&loc, 2);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].lines[&2], "    return None");
    assert_eq!(found[1].file, "test.py");
    s.files
        .insert("other.py".into(), "def lookup(): pass".into());
    s.files
        .insert("test.py".into(), "# display()\nassert redisplay()\n".into());
    assert!(s.related(&loc, 2).is_empty());
}

#[test]
fn related_guard_outside_initial_window() {
    let mut s = Snapshot::default();
    s.files.insert(
        "a.rs".into(),
        format!(
            "fn ratio(x: i32) {{\n    if x == 0 {{ return; }}\n{}    consume(1/x);\n}}",
            "\n".repeat(8)
        ),
    );
    let loc = s.snippet("a.rs", false, 6, 12).unwrap();
    let found = s.related(&loc, 11);
    assert_eq!(found.len(), 1);
    assert!(found[0].lines[&2].contains("return"));
    assert!(found[0].end < loc.start);
}

#[test]
fn bounded() {
    let mut s = Snapshot::default();
    s.files.insert("a".into(), "f\n".repeat(100));
    assert_eq!(
        s.tool(Tool::SearchSymbol { query: "f".into() })
            .unwrap()
            .len(),
        8
    );
    assert!(s.snippet("a", false, 1, 41).is_err());
    assert!(s.snippet("a", false, 101, 101).is_err());
    assert!(serde_json::from_str::<Tool>(r#"{"tool":"exec"}"#).is_err());
}
