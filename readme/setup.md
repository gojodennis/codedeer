# Use your own repository and key

Run `cargo install --locked --path .` from the CodeDeer repository root to put the binary on your Cargo PATH. From the **root of the project being reviewed**, run `codedeer init` once. It creates `~/.codedeer/config.toml` (under USERPROFILE on Windows) without overwriting existing settings. Edit the commented model section in [the template](../config.example.toml). Set the provider to `openai-compatible`, supply the model name and the server's API root, usually ending in `/v1`. The client appends `/chat/completions`. Use HTTPS for remote inference. An HTTP server on localhost, 127.0.0.1 or [::1] can omit `api_key_env`. Use a trusted config only. A custom file requires explicit `--config PATH`.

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

## OpenCode Go

For [OpenCode Go](https://opencode.ai/docs/console/go/), use a bare model ID from [the model catalog](https://opencode.ai/inference/go/v1/models). For example, to request Hy4 Flash with high reasoning, set the model section to

```toml
[model]
provider = "openai-compatible"
base_url = "https://opencode.ai/inference/go/openai/v1"
name = "hy4-flash"
reasoning_effort = "high"
api_key_env = "CODEDEER_API_KEY"
```

Use the masked prompt above. The client sends `reasoning_effort` only when configured. Omit it for models that do not support the field.

Use `codedeer review --all` for a full review of eligible tracked files against an empty tree. This sends more code to the model and can consume more of your allowance than a regular diff. Check your ignore list and context budget first. The terminal uses color when supported. Set `NO_COLOR=1` to disable it.

While waiting for a model, the terminal shows the current request against the request cap, time spent on that request, and time left in the run budget. The spinner shows that CodeDeer is waiting. It cannot predict how long the provider will take. Use `--no-progress` to hide it. JSON, Markdown, and redirected output skip the animation automatically.

[Back to the guides](README.md)
