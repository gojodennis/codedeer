// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use codedeer::{
    git::{Snapshot, read_limited, sensitive},
    model::{Config, Model},
    review::{self, Receipt, Verdict},
};
use serde_json::json;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Parser)]
#[command(
    version,
    about = "Investigate code review claims against tracked Git changes",
    after_help = "CodeDeer by gojodennis | https://github.com/gojodennis/CodeDeer"
)]
struct Cli {
    #[command(subcommand)]
    command: Action,
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[arg(long, global = true)]
    out: Option<PathBuf>,
    #[arg(long, global = true, value_enum, default_value = "terminal")]
    format: Format,
    /// Disable provider calls even when configured
    #[arg(long, global = true)]
    offline: bool,
    /// Explicit tracked source file containing rules or intent
    #[arg(long, global = true)]
    rules: Option<String>,
}
#[derive(Subcommand)]
enum Action {
    /// Create user configuration without credentials
    Init,
    /// Discover changed bugs and investigate them
    Review {
        /// Benchmark only. Collect candidates without calling the critic
        #[arg(long)]
        discovery_only: bool,
        #[arg(long)]
        base: Option<String>,
    },
    /// Investigate imported claims
    Verify {
        file: PathBuf,
        #[arg(long)]
        base: Option<String>,
    },
    /// Read a receipt offline
    Explain { file: PathBuf },
    /// Check freshness and optionally investigate again
    Recheck {
        file: PathBuf,
        #[arg(long)]
        again: bool,
    },
}
#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Terminal,
    Json,
    Markdown,
}
fn save(path: &Path, data: &[u8]) -> Result<()> {
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .create_new(true)
        .write(true)
        .open(path)?
        .write_all(data)?;
    Ok(())
}
fn receipt(path: &Path) -> Result<Receipt> {
    let r: Receipt = serde_json::from_slice(&read_limited(path, 4_000_000)?)
        .ok()
        .context("invalid receipt")?;
    ensure!(r.version == 1, "unsupported receipt version");
    r.claim.validate()?;
    Ok(r)
}
fn show(r: &Receipt, detail: bool) {
    let c = &r.claim;
    let d = &r.decision;
    println!(
        "## {} {} [{}] {}:{}\n\n{}\n\n{}",
        c.id,
        format!("{:?}", d.verdict).to_uppercase(),
        c.severity,
        c.file,
        c.line,
        c.claim,
        d.rationale
    );
    if r.model.is_some() && r.decision.verdict != Verdict::Unverified {
        println!("Model interpretation. No reproduction performed.");
    }
    if !r.aliases.is_empty() {
        println!("Equivalent IDs - {}", r.aliases.join(", "));
    }
    if !r.on_changed_line {
        println!("Outside added lines.")
    }
    if detail {
        println!(
            "\nLocation history - {}. Bug origin - {}",
            r.location_history, r.origin
        );
        println!("\nTrigger - {}\n\nExpected - {}", c.trigger, c.expected);
        if !d.path.is_empty() {
            println!("\nTrace - {}", d.path.escape_debug());
        }
        if !d.unresolved.is_empty() {
            println!("\nUnresolved - {}", d.unresolved.join(", ").escape_debug());
        }
        println!(
            "\nModel - {}. Base - {}\n\n{}",
            r.model.as_deref().unwrap_or("offline"),
            r.base.as_deref().unwrap_or("empty tree"),
            r.limitation
        );
        for a in &d.assumptions {
            println!("- {} - {} ({})", a.assumption, a.reason, a.id)
        }
        for (label, list) in [("Support", &d.support), ("Against", &d.against)] {
            for x in list {
                println!("- {label} {}:{} - {}", x.id, x.line, x.reason)
            }
        }
        for e in &r.evidence {
            println!(
                "\n{} {} ({})\n",
                e.id,
                e.file,
                if e.previous { "base" } else { "current" }
            );
            for (n, line) in &e.lines {
                println!("    {n:4} | {}", line.escape_debug())
            }
        }
    }
    println!();
}
fn main() -> Result<ExitCode> {
    let start = Instant::now();
    let cli = Cli::parse();
    if let Action::Explain { file } = &cli.command {
        let r = receipt(file)?;
        if matches!(cli.format, Format::Json) {
            println!("{}", serde_json::to_string_pretty(&r)?)
        } else {
            show(&r, true)
        }
        return Ok(ExitCode::SUCCESS);
    }
    let home = PathBuf::from(
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .context("missing home directory")?,
    )
    .join(".codedeer");
    let config = cli
        .config
        .clone()
        .unwrap_or_else(|| home.join("config.toml"));
    if matches!(cli.command, Action::Init) {
        if let Some(p) = config.parent() {
            fs::create_dir_all(p)?
        }
        save(&config, include_bytes!("../config.example.toml"))?;
        eprintln!(
            "Created {}. Uncomment [model] and configure your endpoint. Remote providers receive source snippets.",
            config.display()
        );
        return Ok(ExitCode::SUCCESS);
    }
    let cfg: Config = if cli.config.is_some() || config.try_exists()? {
        toml::from_str(std::str::from_utf8(&read_limited(&config, 65536)?)?)
            .ok()
            .context("invalid config TOML")?
    } else {
        Config::default()
    };
    let check_only = matches!(cli.command, Action::Recheck { again: false, .. });
    let mut model = if cli.offline || check_only {
        None
    } else {
        cfg.model
            .map(|p| Model::new(p, cfg.review.clone(), start))
            .transpose()?
    };
    let discovery_only = matches!(
        cli.command,
        Action::Review {
            discovery_only: true,
            ..
        }
    );
    let discovery = matches!(cli.command, Action::Review { .. });
    let mut prior = None;
    let base = match &cli.command {
        Action::Review { base, .. } | Action::Verify { base, .. } => base.clone(),
        Action::Recheck { file, .. } => {
            let r = receipt(file)?;
            let b = r.revision.clone();
            prior = Some(r);
            b
        }
        _ => unreachable!(),
    };
    let s = Snapshot::load(
        Path::new("."),
        base.as_deref(),
        &cfg.review.ignore,
        model.as_ref().and_then(Model::key),
    )?;
    if let Some(r) = prior.as_ref() {
        let status = if r.fresh(&s) {
            "unchanged"
        } else {
            "stale or unavailable"
        };
        let scope = "Recorded files and tracked diff only. Other context may have changed.";
        if check_only {
            if matches!(cli.format, Format::Json) {
                println!("{}", json!({"status":status,"scope":scope}))
            } else {
                println!("{status}. {scope}")
            }
            return Ok(ExitCode::SUCCESS);
        }
        eprintln!("{status}. {scope}");
        ensure!(model.is_some(), "--again needs a configured model")
    }
    let rules = cli
        .rules
        .map(|p| {
            s.files
                .get(&p)
                .context("rules must be an allowed tracked file")
        })
        .transpose()?
        .map_or("", String::as_str);
    if model.is_some() {
        eprintln!(
            "Sending selected source to the configured model. Filtering cannot guarantee secret removal."
        )
    }
    let mut failure = None;
    let cs = match cli.command {
        Action::Review { .. } => {
            let m = model
                .as_mut()
                .context("discovery needs a model. Run codedeer init or use verify --offline")?;
            match review::discover(&s, m, rules) {
                Ok(c) => c,
                Err(e) => {
                    failure = Some(e.to_string());
                    vec![]
                }
            }
        }
        Action::Verify { file, .. } => {
            let raw = read_limited(&file, 1_000_000)?;
            review::claims(
                serde_json::from_slice(&raw)
                    .ok()
                    .context("invalid claims JSON")?,
            )?
        }
        Action::Recheck { .. } => vec![prior.unwrap().claim],
        _ => unreachable!(),
    };
    let encoded = serde_json::to_string(&cs)?;
    ensure!(
        !sensitive(&encoded)
            && !model
                .as_ref()
                .and_then(Model::key)
                .is_some_and(|k| encoded.contains(k)),
        "sensitive claim suppressed"
    );
    let mut results = review::verify(
        &s,
        cs,
        if discovery_only { None } else { model.as_mut() },
        cfg.review.max_claims,
        discovery,
        base.clone(),
        rules,
    );
    if discovery_only {
        for r in &mut results {
            if let Some(m) = model.as_ref() {
                r.model = Some(m.name.clone());
                r.cumulative_usage = m.usage.clone()
            }
            if r.error.is_none() {
                r.decision.rationale = "Discovery only. Critic disabled.".into()
            }
        }
    }
    results.sort_by_key(|r| r.decision.verdict != Verdict::Supported);
    let incomplete = failure.is_some() || results.iter().any(|r| r.error.is_some());
    let out = cli.out.unwrap_or_else(|| home.join("runs"));
    fs::create_dir_all(&out)?;
    let run = out.join(format!(
        "{}-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        std::process::id()
    ));
    fs::create_dir(&run)?;
    for r in &results {
        save(
            &run.join(format!("claim-{}.json", r.claim.id)),
            &serde_json::to_vec_pretty(r)?,
        )?
    }
    let count = |v| results.iter().filter(|r| r.decision.verdict == v).count();
    let counts = json!({"supported":count(Verdict::Supported),"contradicted":count(Verdict::Contradicted),"unverified":count(Verdict::Unverified)});
    let summary = json!({
        "version":1,
        "mode":if discovery_only{"discovery"}else if discovery{"review"}else{"verify"},
        "base":s.base,"revision":base,"head":s.head,
        "changed":s.diff.iter().map(|d|(&d.path,d.status,&d.from)).collect::<Vec<_>>(),
        "skipped":s.skipped,"untracked_excluded":true,
        "incomplete":incomplete,"error":failure,
        "limits":cfg.review,"model":model.as_ref().map(|m|&m.name),
        "usage":model.as_ref().map(|m|&m.usage),
        "wall_ms":start.elapsed().as_millis(),"counts":counts,
        "receipts":results,
        "directory":run});
    let report = serde_json::to_string_pretty(&summary)?;
    save(&run.join("summary.json"), report.as_bytes())?;
    eprintln!("Receipts in {}", run.display());
    if matches!(cli.format, Format::Json) {
        println!("{report}")
    } else {
        for r in &results {
            show(r, matches!(cli.format, Format::Markdown))
        }
        println!(
            "{} changed files. Untracked files excluded. {counts}",
            s.diff.len()
        );
        for (p, why) in &s.skipped {
            println!("- Skipped {p:?} ({why})")
        }
        if incomplete {
            println!("Incomplete investigation. See summary.json.")
        }
        if let Some(e) = failure {
            eprintln!("{e}")
        }
    }
    Ok(if incomplete { 2 } else { 0 }.into())
}
