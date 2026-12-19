# CodeDeer

**Evidence for AI code reviews** · Built in Rust by [@gojodennis](https://github.com/gojodennis) · [Apache 2.0](LICENSE)

CodeDeer checks review comments against your Git working tree. Give it a claim like “this division can receive zero” and it looks for the failing path and any guard that might prevent it. Each investigation saves the quoted code, assumptions and verdict so you can recheck the evidence after an edit.

Use `codedeer review` with your own OpenAI-compatible model, or import findings with `codedeer verify findings.json --offline` to collect source evidence locally. Offline claims stay unverified.

| Command | What you get |
| --- | --- |
| `codedeer init` | A user config with no stored key |
| `codedeer review --base main` | Findings about tracked changes, checked by a separate critic prompt |
| `codedeer verify findings.json` | Evidence for an existing review |
| `codedeer explain receipt.json` | A readable record with numbered snippets |
| `codedeer recheck receipt.json` | A freshness check against the current checkout |

CodeDeer is an independent project informed by Alibaba's OpenCodeReview. See [the engineering reference](UPSTREAM.md) for attribution and design decisions.

## Run the free demo

Install stable Rust (edition 2024), Cargo and Git. Only the fixture harness needs Python (3.10+). It creates a temporary Git repository, makes a local baseline commit there, starts a scripted HTTP server on loopback, runs the binary and checks the results. No key or external inference is needed. The first Cargo build may fetch dependencies.

```sh
git clone https://github.com/gojodennis/codedeer.git
cd codedeer
```

PowerShell

```powershell
cargo build --locked
.\target\debug\codedeer.exe --help
python fixtures/demo.py
$rc = (Resolve-Path .\target\debug\codedeer.exe).Path
```

Linux

```sh
cargo build --locked
./target/debug/codedeer --help
python3 fixtures/demo.py
rc="$PWD/target/debug/codedeer"
```

The first line prints an artifact directory. It contains the working tree in `repo/`, the diff, `claims.json`, individual run directories, JSON reports and `offline.md`. The scripted server exits after the demo. To inspect a saved result in PowerShell, substitute the printed path below.

```powershell
$demo = 'C:\replace-with-printed-path'
Set-Location "$demo\repo"
$run = Get-Content -Raw "$demo\verify.json" | ConvertFrom-Json
$receipt = Join-Path $run.directory 'claim-F001.json'
& $rc explain $receipt
& $rc recheck $receipt
& $rc verify "$demo\claims.json" --offline --format markdown
```

## Use your own repository and key

Run `cargo install --locked --path .` from this Rust directory to put the binary on your Cargo PATH. From the **root of the project being reviewed**, run `codedeer init` once. It creates `~/.codedeer/config.toml` (under USERPROFILE on Windows) without overwriting existing settings. Edit the commented model section in [the template](config.example.toml). Set the provider to `openai-compatible`, supply the model name and the server's API root, usually ending in `/v1`. The client appends `/chat/completions`. Use HTTPS for remote inference. An HTTP server on localhost, 127.0.0.1 or [::1] can omit `api_key_env`. Use a trusted config only. A custom file requires explicit `--config PATH`.

For remote calls set `api_key_env = "CODEDEER_API_KEY"` and inject that variable through a secret manager or enter it at a hidden prompt. Never put the key in TOML or command arguments.

PowerShell 7

```powershell
$env:CODEDEER_API_KEY = Read-Host 'Provider key' -MaskInput
codedeer review
codedeer review --base main --format json > "$HOME/review.json"
Remove-Item Env:CODEDEER_API_KEY
```

Linux with Bash

```bash
read -rs -p 'Provider key ' CODEDEER_API_KEY
export CODEDEER_API_KEY
codedeer review --rules review-intent.md --format markdown
codedeer review --base main --format json > "$HOME/review.json"
unset CODEDEER_API_KEY
```

Omit `--rules` unless the named file is tracked and allowed. Pass an exact repo-relative path with forward slashes. The file supplies optional intent as data. The tool never loads project provider settings automatically. Use `ignore = ["vendor", "private/settings.py"]` under `[review]` for exact paths or directory prefixes.

## Import a review

Save a single object, an array or an object containing a `claims` array as `findings.json`. Use a real tracked path and one-based current line. Severity can be low, medium, high or critical. IDs are unique ignoring ASCII case, up to 64 letters, digits, underscores or hyphens. Exact duplicates except for ID become aliases.

```json
{
  "id": "F001",
  "file": "changed.py",
  "line": 2,
  "claim": "Division by zero",
  "trigger": "ratio(0)",
  "expected": "Return 0",
  "assumptions": ["Zero reaches division"],
  "severity": "high"
}
```

```sh
codedeer verify findings.json --offline --format json
codedeer verify findings.json --out ../private-runs --format markdown
codedeer explain ../private-runs/RUN/claim-F001.json
codedeer recheck ../private-runs/RUN/claim-F001.json
codedeer recheck ../private-runs/RUN/claim-F001.json --again
```

Replace RUN with the printed directory name. Verification uses the configured model unless disabled. Use `--offline` to force reference checking. Without a model, discovery and `--again` require setup. Explain and ordinary recheck work offline. Freshness compares HEAD, the re-resolved base, a hash of the filtered diff and full normalized hashes and contents for retrieved snippets. Unavailable evidence is stale. This cannot establish that every relevant file, rule or dependency is unchanged. Fresh investigation uses the original claim and base selection against today's checkout. Supply any optional rules again.

Every run gets a new directory under `~/.codedeer/runs` or `--out`. It contains `summary.json` with all decisions, exclusions and run usage, plus versioned `claim-ID.json` receipts. JSON goes to stdout and status to stderr. Markdown includes numbered snippets. Exit 0 means processing completed, including valid abstentions. Exit 2 can signal an incomplete report or CLI usage error. Other errors exit nonzero. Inspect `incomplete`, `error`, `skipped` and each receipt before using results.

## Evidence and limits

- Git supplies tracked paths and base blobs. The current working copy includes staged and unstaged edits together. Unborn HEAD uses an empty base. An explicit base means that commit directly. Untracked files are excluded. Deleted text is visible to discovery, but findings must cite added current lines. Exact-content renames are paired, edited renames appear as deletion and addition. File modes and CRLF-only differences are ignored.
- The in-memory snapshot is built once, without running clean filters, external diff programs, hooks, tests or project commands. Avoid concurrent writes during capture. Source must be UTF-8, up to 256 KiB per file. Git output and each side are capped around 32 MiB with 500,000 combined lines. Large repositories can fail closed. Generated, sensitive, binary and linked files use conservative exclusions.
- The critic can request numbered ranges (40 lines, 8 KiB), eight literal text matches, the first 40 previous lines or up to 12 changed lines. References are potential text matches. A decision requires a tool round, cited lines, an explicit path and assumption assessments. Rust checks exact quotes, source IDs and locations. It cannot prove that the model's reasoning follows from the code. SUPPORTED and CONTRADICTED are model interpretations. UNVERIFIED covers uncertainty, offline work and failures. Bug origin stays unknown even when a source line predates the diff. There is no reproduction or automatic fixing.
- Budgets cover the entire inference run, including discovery. The defaults allow 10 requests, 12 tools, eight investigated claims, 64,000 bytes each of request bodies and response bodies and 120 seconds for inference including elapsed setup time. Git subprocesses have output caps but no hard wall-clock timeout. No automatic retries, proxies or redirects. Provider token counts are retained when supplied. Charges depend on the provider. Inputs above 256 claims or 1 MB are rejected. An oversized diff can exhaust context before the first request.
- Remote use sends selected diffs, rules, claims and snippets off the machine. Path and content heuristics miss secrets and may skip legitimate files. Inspect changes and ignore sensitive paths before use. Prefer a local server or offline verification for confidential work. Treat reports and Markdown as untrusted, sensitive data. Store outside source control, protect permissions and delete the run or demo directory when finished. No database or cloud receipt store.

## Reproduce checks and compare

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
python fixtures/demo.py
```

The six labeled Python cases and triggers are defined before inference in [demo.py](fixtures/demo.py). The changed division and cross-file caller are new bugs. The empty-list issue is pre-existing. A guard and harmless integer addition disprove imported claims. A plugin contract is unknown. Discovery-only uses `review --discovery-only`. The full run performs independent discovery with a critic. Verification uses fixed imports. For a paired comparison, also compare every candidate in the full report against just its supported subset.

**Opt-in live comparison costs money.** From this directory, after building, use `python fixtures/demo.py --live /absolute/path/config.toml`. Budget enough for separate discovery, review and verification runs, e.g. 24 requests and 24 tools per run. Add `--ocr "provider/model"` only after installing the reference CLI and independently configuring it to the same provider and model. This invokes `ocr review --format json --output ...` in the identical working tree. The label records the chosen model, it does not configure OCR. Retain the CLI version, settings, diff, commit, wall times, requests and any provider usage. Record unknown costs or unavailable OCR telemetry as unknown.

Human-check each finding against the stated trigger. In the artifact directory create `matches.json` mapping each measured mode (`discovery`, `review`, `verify`, optionally `ocr`) to an array with one label per reported finding. Count all discovery candidates, supported review and verification claims, and reported OCR findings. Use `changed` and `caller` for matching new bugs, `existing` only for verification, `false` for a false positive or `unclear` for an unresolved match. Then run `python fixtures/score.py /path/to/artifacts`. Precision counts unique true matches divided by reported findings, recall counts unique matches divided by the two new bugs or three verification bugs. Duplicates and unclear matches are shown separately. Repeat live runs to account for model variance.

## Verified here

Windows, Rust 1.97.0, Python 3.13.9. Locked build, help, formatting, Clippy with warnings denied, ten Rust tests and the loopback demo passed. The scripted review yielded two supported, two contradicted and one unverified. Fixed imports added one supported pre-existing case. Fabricated quotes and zero tool budget left all six unverified. The demo also checked Markdown, offline explanation, re-investigation, freshness and zero requests for an empty diff.

The [Linux CI run](https://github.com/gojodennis/codedeer/actions/runs/50517425712) also passed formatting, Clippy, tests, the locked build and the scripted demo. No paid model, upstream Go comparison or dedicated Python 3.14 run was performed. Go, Make and ocr were unavailable on the Windows host. The mock exercises the protocol and cannot establish review quality. The next useful experiment is a human-scored run with one real compatible model on these same snapshots.
