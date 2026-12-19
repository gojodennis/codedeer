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

[Back to the guides](README.md)
