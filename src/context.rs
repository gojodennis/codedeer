// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use crate::git::{Snapshot, hash, valid};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
