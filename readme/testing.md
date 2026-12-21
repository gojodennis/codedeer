# Reproduce checks and compare

Run the same checks as CI from the CodeDeer repository root.

```sh
python scripts/pre_push.py
```

Use Python 3.9+ (`python3` on some systems), Git and Rust with rustfmt and Clippy. The script checks formatting, runs Clippy and the Rust tests, builds the CLI and runs the mock review. It stops on the first failure. No API key or paid calls are needed.

To run this automatically before each push, check for existing hooks first. If you already use a hook manager, add the command above there. Otherwise, on macOS or Linux run `chmod +x .githooks/pre-push`, then on any platform run `git config --local core.hooksPath .githooks`. Undo that setting with `git config --local --unset core.hooksPath`. The hook checks the current working tree, including uncommitted edits.

The six labeled Python cases and triggers are defined before inference in [demo.py](../fixtures/demo.py). The changed division and cross-file caller are new bugs. The empty-list issue is pre-existing. A guard and harmless integer addition disprove imported claims. A plugin contract is unknown. Discovery-only uses `review --discovery-only`. The full run performs independent discovery with a critic. Verification uses fixed imports. For a paired comparison, also compare every candidate in the full report against just its supported subset.

## Compare live models

**Opt-in live comparison costs money.** From the repository root, after building, use `python fixtures/demo.py --live /absolute/path/config.toml`. Budget enough for separate discovery, review and verification runs, e.g. 24 requests and 24 tools per run. Add `--ocr "provider/model"` only after installing the reference CLI and independently configuring it to the same provider and model. This invokes `ocr review --format json --output ...` in the identical working tree. The label records the chosen model, it does not configure OCR. Retain the CLI version, settings, diff, commit, wall times, requests and any provider usage. Record unknown costs or unavailable OCR telemetry as unknown.

Human-check each finding against the stated trigger. In the artifact directory create `matches.json` mapping each measured mode (`discovery`, `review`, `verify`, optionally `ocr`) to an array with one label per reported finding. Count all discovery candidates, supported review and verification claims, and reported OCR findings. Use `changed` and `caller` for matching new bugs, `existing` only for verification, `false` for a false positive or `unclear` for an unresolved match. Then run `python fixtures/score.py /path/to/artifacts`. Precision counts unique true matches divided by reported findings, recall counts unique matches divided by the two new bugs or three verification bugs. Duplicates and unclear matches are shown separately. Repeat live runs to account for model variance.

## Recorded test results

Windows, Rust 1.97.0, Python 3.13.9. Locked build, help, formatting, Clippy with warnings denied, ten Rust tests and the loopback demo passed. The scripted review yielded two supported, two contradicted and one unverified. Fixed imports added one supported pre-existing case. Fabricated quotes and zero tool budget left all six unverified. The demo also checked Markdown, offline explanation, re-investigation, freshness and zero requests for an empty diff.

The [Linux CI run](https://github.com/gojodennis/CodeDeer/actions/runs/50517425712) also passed formatting, Clippy, tests, the locked build and the scripted demo. No paid model, upstream Go comparison or dedicated Python 3.14 run was performed. Go, Make and ocr were unavailable on the Windows host. The mock exercises the protocol and cannot establish review quality. The next useful experiment is a human-scored run with one real compatible model on these same snapshots.

[Back to the guides](README.md)
