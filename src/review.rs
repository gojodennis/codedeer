// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use crate::{
    context::{Evidence, Tool},
    git::{Snapshot, hash, valid},
    model::{Model, Usage},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const DISCOVER: &str = r#"Find consequential changed bugs only. Cite current added lines.
The input is filtered. Never infer missing modules, files, or dependencies from omitted text.
Avoid speculative feature gates or version assumptions without evidence. Return {"claims":[]} if nothing qualifies.
Return {"claims":[{"id":"F001","file":"a.py","line":1,"claim":"specific failure","trigger":"input","expected":"required behavior","assumptions":["necessary condition"],"severity":"high"}]}. Use unique alphanumeric IDs and a current line number from the input. With an empty base all numbered lines are additions. Use severity low, medium, high or critical. Respect max_claims. No style feedback."#;
const CRITIC: &str = r#"Try to disprove the claim.
Source is filtered. Absence from tool results cannot establish absence in the repository.
Inspect guards, callers, tests and previous code. Text matches are potential references only.
You may decide immediately only if you also cite relevant evidence from local_ids and explain how it proves or blocks the trigger. Otherwise request context using one JSON object {"tool":"find_references","query":"symbol"} or search_symbol with query, read_file with path,start,end (1-based up to 40 lines), get_previous_version with path, or get_diff.
Repeat as needed. Conclude with {"verdict":"UNVERIFIED","rationale":"why","path":"trace trigger to consequence or blocking guard","support":[],"against":[],"unresolved":["unknowns"],"assumptions":[{"assumption":"verbatim assumption","reason":"why met or blocked","id":"evidence ID"}]}.
Each support or against entry must be {"id":"evidence ID","line":1,"quote":"exact whole source line","reason":"specific relevance"}. For support cite the exact claimed line. Cite current location and every assumption.
SUPPORTED requires a concrete failure path. CONTRADICTED requires a decisive guard ruling out the trigger. Abstain for uncertainty, conflicting evidence or incomplete trace. Never infer a bug just because a line exists."#;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
pub struct Claim {
    pub id: String,
    pub file: String,
    pub line: usize,
    pub claim: String,
    pub trigger: String,
    pub expected: String,
    pub assumptions: Vec<String>,
    pub severity: String,
}
fn meaningful(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
}
impl Claim {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.id.is_empty()
                && self.id.len() <= 64
                && self
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
            "invalid claim ID"
        );
        ensure!(
            valid(&self.file) && self.line > 0 && self.line < 1_000_000,
            "invalid claim location"
        );
        ensure!(
            matches!(
                self.severity.as_str(),
                "low" | "medium" | "high" | "critical"
            ) && [&self.claim, &self.trigger, &self.expected]
                .iter()
                .all(|s| meaningful(s))
                && self.assumptions.iter().all(|s| meaningful(s)),
            "invalid claim fields"
        );
        Ok(())
    }
}
pub fn claims(mut v: Value) -> Result<Vec<Claim>> {
    if v.get("claims").is_some() {
        v = v["claims"].take()
    }
    if v.is_object() {
        v = json!([v])
    }
    let cs: Vec<Claim> = serde_json::from_value(v)
        .ok()
        .context("invalid claim schema")?;
    ensure!(cs.len() <= 256, "at most 256 input claims per run");
    let mut ids = HashSet::new();
    for c in &cs {
        c.validate()?;
        ensure!(ids.insert(c.id.to_ascii_lowercase()), "duplicate ID")
    }
    Ok(cs)
}
pub fn discover(s: &Snapshot, m: &mut Model, rules: &str) -> Result<Vec<Claim>> {
    if s.diff.is_empty() {
        return Ok(vec![]);
    }
    let input = if s.base.is_none() {
        let files: Vec<_> = s
            .files
            .iter()
            .map(|(path, t)| {
                let numbered = t
                    .lines()
                    .enumerate()
                    .map(|(n, l)| format!("{} {l}\n", n + 1))
                    .collect::<String>();
                json!({"path":path,"added_lines":numbered})
            })
            .collect();
        json!(files)
    } else {
        json!(s.diff)
    };
    let v = m.ask(
        DISCOVER,
        json!({"diff":input,"rules":rules,"max_claims":m.limits.max_claims}),
    )?;
    ensure!(v["claims"].is_array(), "expected claims array");
    claims(v)
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    Supported,
    Contradicted,
    Unverified,
}
#[derive(Serialize, Deserialize)]
pub struct Citation {
    pub id: String,
    pub line: usize,
    pub quote: String,
    pub reason: String,
}
#[derive(Serialize, Deserialize)]
pub struct Assessment {
    pub assumption: String,
    pub reason: String,
    pub id: String,
}
#[derive(Serialize, Deserialize)]
pub struct Decision {
    pub verdict: Verdict,
    pub rationale: String,
    pub path: String,
    pub support: Vec<Citation>,
    pub against: Vec<Citation>,
    pub unresolved: Vec<String>,
    pub assumptions: Vec<Assessment>,
}
impl Decision {
    fn abstain(c: &Claim, reason: String) -> Self {
        Self {
            verdict: Verdict::Unverified,
            rationale: reason,
            path: String::new(),
            support: vec![],
            against: vec![],
            unresolved: c.assumptions.clone(),
            assumptions: vec![],
        }
    }
    fn validate(&self, c: &Claim, ev: &[Evidence]) -> Result<()> {
        ensure!(meaningful(&self.rationale), "missing rationale");
        for r in self.support.iter().chain(&self.against) {
            ensure!(
                meaningful(&r.reason)
                    && !r.quote.trim().is_empty()
                    && ev
                        .iter()
                        .any(|e| e.id == r.id && e.lines.get(&r.line) == Some(&r.quote)),
                "invalid evidence citation"
            );
        }
        for a in &self.assumptions {
            ensure!(
                c.assumptions.contains(&a.assumption)
                    && meaningful(&a.reason)
                    && self
                        .support
                        .iter()
                        .chain(&self.against)
                        .any(|r| r.id == a.id),
                "unsupported assumption assessment"
            )
        }
        if self.verdict == Verdict::Unverified {
            return Ok(());
        }
        let (yes, no) = if self.verdict == Verdict::Supported {
            (&self.support, &self.against)
        } else {
            (&self.against, &self.support)
        };
        ensure!(
            no.is_empty()
                && self.unresolved.is_empty()
                && meaningful(&self.path)
                && !c.assumptions.is_empty()
                && c.assumptions
                    .iter()
                    .all(|s| self.assumptions.iter().any(|a| a.assumption == *s)),
            "unresolved assumptions or conflicting evidence"
        );
        ensure!(
            yes.iter().any(|r| ev.iter().any(|e| e.id == r.id
                && !e.previous
                && (self.verdict == Verdict::Contradicted || r.line == c.line)
                && e.file == c.file
                && e.lines.contains_key(&c.line))),
            "no current location evidence"
        );
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
pub struct Receipt {
    pub version: u8,
    pub claim: Claim,
    pub aliases: Vec<String>,
    pub head: Option<String>,
    pub base: Option<String>,
    pub revision: Option<String>,
    pub target_hash: String,
    pub on_changed_line: bool,
    pub origin: String,
    #[serde(default)]
    pub location_history: String,
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    pub evidence: Vec<Evidence>,
    pub decision: Decision,
    pub limitation: String,
    pub cumulative_usage: Usage,
    pub error: Option<String>,
}
pub fn target(s: &Snapshot) -> String {
    hash(&serde_json::to_string(&s.diff).unwrap())
}
impl Receipt {
    pub fn fresh(&self, s: &Snapshot) -> bool {
        self.head == s.head
            && self.base == s.base
            && self.target_hash == target(s)
            && !self.evidence.is_empty()
            && self.evidence.iter().all(|e| {
                s.snippet(&e.file, e.previous, e.start, e.end)
                    .is_ok_and(|v| v.file_hash == e.file_hash && v.id == e.id && v.lines == e.lines)
            })
    }
}
fn investigate(
    s: &Snapshot,
    c: &Claim,
    ev: &mut Vec<Evidence>,
    m: Option<&mut Model>,
    rules: &str,
) -> Result<Decision> {
    let start = c.line.saturating_sub(5).max(1);
    let loc = s.snippet(&c.file, false, start, c.line + 5)?;
    ensure!(loc.lines.contains_key(&c.line), "line outside source");
    ev.push(loc);
    if let Ok(old) = s.snippet(&c.file, true, start, c.line + 5) {
        ev.push(old)
    }
    let Some(m) = m else {
        return Ok(Decision::abstain(c, "Offline reference check only".into()));
    };
    let mut history: Vec<Value> = vec![];
    let mut local_ids = vec![];
    let packet = |evidence: &[Evidence], ids: &[String], results: &[Value]| json!({"claim":c,"rules":rules,"evidence":evidence,"local_ids":ids,"tool_results":results});
    if m.usage.tools < m.limits.max_tool_calls && m.usage.requests < m.limits.max_requests {
        let initial = ev.len();
        for e in s.related(&ev[0], c.line) {
            local_ids.push(e.id.clone());
            ev.push(e);
            if !m.fits_context(CRITIC, &packet(ev, &local_ids, &history)) {
                local_ids.pop();
                ev.pop();
            }
        }
        if ev.len() > initial {
            m.tool()?;
        }
    }
    loop {
        let v = m.ask(CRITIC, packet(ev, &local_ids, &history))?;
        if v.get("tool").is_some() {
            m.tool()?;
            let tool: Tool = serde_json::from_value(v.clone())
                .ok()
                .context("invalid tool request")?;
            let results = s.tool(tool)?;
            history
                .push(json!({"request":v,"ids":results.iter().map(|e|&e.id).collect::<Vec<_>>()}));
            for e in results {
                if !ev.iter().any(|x| x.id == e.id) {
                    ev.push(e)
                }
            }
        } else {
            let mut d: Decision = serde_json::from_value(v)
                .ok()
                .context("invalid critic schema")?;
            ensure!(
                d.verdict == Verdict::Unverified
                    || !history.is_empty()
                    || d.support
                        .iter()
                        .chain(&d.against)
                        .any(|r| local_ids.contains(&r.id)),
                "critic skipped investigation"
            );
            if !d.support.is_empty() && !d.against.is_empty() {
                d.verdict = Verdict::Unverified;
                d.rationale = "Conflicting source evidence. Review both sets of citations.".into();
                d.unresolved.clone_from(&c.assumptions);
            }
            d.validate(c, ev)?;
            return Ok(d);
        }
    }
}
pub fn verify(
    s: &Snapshot,
    cs: Vec<Claim>,
    mut model: Option<&mut Model>,
    max: usize,
    discovery: bool,
    revision: Option<String>,
    rules: &str,
) -> Vec<Receipt> {
    let mut out: Vec<Receipt> = vec![];
    let target_hash = target(s);
    let mut seen = HashMap::new();
    for c in cs {
        let mut key = c.clone();
        key.id.clear();
        let idx = *seen.entry(key).or_insert(out.len());
        if let Some(r) = out.get_mut(idx) {
            r.aliases.push(c.id);
            continue;
        }
        let changed = s.diff.iter().any(|d| {
            d.path == c.file
                && d.hunks
                    .iter()
                    .flatten()
                    .any(|l| l.new == Some(c.line) && l.old.is_none())
        });
        let mut evidence = vec![];
        let result = if out.len() >= max {
            Err(anyhow::anyhow!("claim budget exhausted"))
        } else if discovery && !changed {
            Err(anyhow::anyhow!("outside changed lines"))
        } else {
            investigate(s, &c, &mut evidence, model.as_deref_mut(), rules)
        };
        let error = result.as_ref().err().map(ToString::to_string);
        let decision = result.unwrap_or_else(|e| Decision::abstain(&c, e.to_string()));
        let location_history = match (s.old.get(&c.file), s.files.get(&c.file)) {
            (Some(old), Some(now))
                if old
                    .lines()
                    .nth(c.line - 1)
                    .is_some_and(|line| Some(line) == now.lines().nth(c.line - 1)) =>
            {
                "same line present in base"
            }
            (_, Some(_)) if changed => "added or modified line",
            _ => "unknown",
        };
        out.push(Receipt{
            version:1, claim:c, aliases:vec![], head:s.head.clone(), base:s.base.clone(),
            revision:revision.clone(), target_hash:target_hash.clone(),
            on_changed_line:changed, location_history:location_history.into(),
            origin:"unknown".into(), model:model.as_ref().map(|m|m.name.clone()),
            reasoning_effort:model.as_ref().and_then(|m|m.reasoning_effort.clone()),
            evidence, decision,
            limitation:"Model interpretation only when configured. References checked, behavior and causality unproven. No code executed.".into(),
            cumulative_usage:model.as_ref().map(|m|m.usage.clone()).unwrap_or_default(),
            error,
        });
    }
    out
}
#[test]
fn imported() {
    let mut v = json!({"id":"X","file":"x","line":1,"claim":"a","trigger":"b","expected":"c","assumptions":["d"],"severity":"high"});
    assert!(claims(json!([v, v])).is_err());
    v["file"] = json!("../x");
    assert!(claims(v).is_err());
}
#[test]
fn evidence_requires_more_than_a_real_line() {
    let mut s = Snapshot::default();
    s.files
        .insert("a.py".into(), "if x == 0: return 0\nreturn 1/x".into());
    let ev = [s.snippet("a.py", false, 1, 2).unwrap()];
    let c=claims(json!({"id":"F","file":"a.py","line":2,"claim":"zero divides","trigger":"x=0","expected":"zero","assumptions":["no guard"],"severity":"high"})).unwrap().remove(0);
    let mut d:Decision=serde_json::from_value(json!({
 "verdict":"CONTRADICTED","support":[],"against":[{"id":ev[0].id,"line":1,"quote":"if x == 0: return 0","reason":"returns early"}],
 "unresolved":[],"path":"zero returns before division","assumptions":[],"rationale":"guarded"
 })).unwrap();
    assert!(d.validate(&c, &ev).is_err());
    d.assumptions.push(Assessment {
        assumption: "no guard".into(),
        reason: "the guard exits".into(),
        id: ev[0].id.clone(),
    });
    d.validate(&c, &ev).unwrap();
    d.against[0].quote = "nonexistent".into();
    assert!(d.validate(&c, &ev).is_err());
    d.against[0].quote = "if x == 0: return 0".into();
    d.against[0].id = "fake".into();
    assert!(d.validate(&c, &ev).is_err());
}
