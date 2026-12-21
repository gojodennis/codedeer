# SPDX-License-Identifier: LicenseRef-MITNC-1.0
"""Run CodeDeer's CI checks on the current working tree."""
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def main():
    # Git hooks export repository paths. Tests must use their own temporary repos.
    env = os.environ.copy()
    local_vars = subprocess.check_output(
        ["git", "rev-parse", "--local-env-vars"], cwd=ROOT, text=True
    )
    for name in local_vars.splitlines():
        env.pop(name, None)
    # The demo uses assertions and expects the freshly built debug binary here.
    env.pop("PYTHONOPTIMIZE", None)
    env["CARGO_TARGET_DIR"] = str(ROOT / "target")
    checks = [
        ["cargo", "fmt", "--check"],
        ["cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "test", "--locked"],
        ["cargo", "build", "--locked"],
        [sys.executable, "fixtures/demo.py"],
    ]
    for step, cmd in enumerate(checks, 1):
        print(f"\n[{step}/{len(checks)}] {' '.join(cmd)}", flush=True)
        result = subprocess.run(cmd, cwd=ROOT, env=env, stdin=subprocess.DEVNULL)
        if result.returncode:
            print(f"Pre-push checks failed at step {step}.", file=sys.stderr)
            return 1
    print("\nAll pre-push checks passed.")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"Could not run pre-push checks. {error}")
