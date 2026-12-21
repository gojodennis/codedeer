# Engineering reference

Local fork gojodennis/open-code-review at 0ec4f613d66e1d291b7d424f154235bebafc58bb, based on https://github.com/alibaba/open-code-review.
Copyright 2026 alibaba/open-code-review Contributors. See [Apache 2.0](LICENSE-APACHE).

CodeDeer is an independent Rust reimplementation by gojodennis. The prototype was developed in the fork's rust/ directory and separated into this repository with its own CLI, configuration and test harness. The original Go tree is unchanged. No icon assets are distributed here. The upstream icon notices remain in internal/viewer/static/icons/NOTICE and pages/public/provider-icons-NOTICE.txt in the reference tree. Alibaba does not sponsor or endorse this project.

| Upstream source under internal/ | Adaptation |
|---|---|
| diff/workspace.go, hunk.go, parser_test.go | Tracked working tree against one commit, paired line coordinates and rename handling |
| agent/selection.go, grouping.go, config/allowlist/secret_path.go, config/rules/sniffer.go | Explicit exclusions, one bounded diff, opt-in rules instead of automatic project config and grouping |
| llm/client.go, budget.go, providers.go | One synchronous Chat Completions provider, environment credentials and global limits |
| tool/file_read.go, code_search.go, code_comment.go and code_comment_test.go | Typed read-only requests and claim validation |
| model/review.go, workflow/report.go, session/ | Keep severity separate from verdict, save evidence instead of replaying whole sessions |

Consulted README, AGENTS, pages/src/content/docs/en/{architecture,configuration}.md and .opencodereview/rule.json. Skipped delegation, provider registry, editor integrations and telemetry. Go, make and ocr unavailable on the implementation host. No upstream tests or comparison run.
