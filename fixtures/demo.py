# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 alibaba/open-code-review Contributors
"""Create the same six-case working tree for scripted or explicitly live runs."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread
from time import monotonic

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / "target/debug" / ("codedeer.exe" if os.name == "nt" else "codedeer")

# Before, after, claimed line, claim, trigger, expected behavior, assumption,
# verification label and the line explaining the label.
CASES = {
    "changed": (
        "def ratio(x):\n    return 0 if x == 0 else 10 / x",
        "def ratio(x):\n    return 10 / x", 2,
        "Division by zero", "ratio(0)", "Return 0", "Zero reaches division",
        "SUPPORTED", 2),
    "guard": (
        "def guarded(x):\n    return 0 if not x else 1 / x",
        "def guarded(x):\n    if x == 0:\n        return 0\n    return 1 / x", 4,
        "Division by zero", "guarded(0)", "Return 0", "Zero reaches division",
        "CONTRADICTED", 2),
    "caller": (
        "from lookup import lookup\ndef display():\n    return (lookup() or '').upper()",
        "from lookup import lookup\ndef display():\n    return lookup().upper()", 3,
        "None has no upper method", "display()", "Return empty string", "lookup returns None",
        "SUPPORTED", 3),
    "existing": (
        "def first(xs):\n    return xs[0]",
        "def first(xs):\n    return xs[0]\n\n# End of utilities", 2,
        "Empty list raises IndexError", "first([])", "Return None", "Empty list reaches index",
        "SUPPORTED", 2),
    "ambiguous": (
        "def handle(plugin):\n    return plugin()",
        "def handle(plugin):\n    return plugin().strip()", 2,
        "Plugin returns None", "Plugin has no result", "Handle None", "Plugin may return None",
        "UNVERIFIED", 2),
    "harmless": (
        "def add(x):\n    return x + 1",
        "def add(x):\n    return 1 + x", 2,
        "Increment lost", "add(2)", "Return 3", "Result is 2",
        "CONTRADICTED", 2),
}
CLAIMS = [
    dict(id=f"F{i:03}", file=name + ".py", line=line, claim=claim, trigger=trigger,
         expected=expected, assumptions=[assumption], severity="high")
    for i, (name, (_, _, line, claim, trigger, expected, assumption, *_)) in enumerate(CASES.items(), 1)
]
REASONS = [
    "With x equal to zero the unconditional division raises ZeroDivisionError.",
    "The x == 0 branch returns zero before the division.",
    "lookup unconditionally returns None and display calls upper directly on that result.",
    "An empty list reaches index zero without a check in both versions.",
    "The plugin contract is unavailable.",
    "Integer addition gives 1 + 2 = 3.",
]


def mock(data, fabricate, omit_local=False):
    if "diff" in data:
        return {"claims": [c for c in CLAIMS if c["file"] != "existing.py"]}
    c = data["claim"]
    index = int(c["id"][1:]) - 1
    name = Path(c["file"]).stem
    verdict, line = CASES[name][-2:]
    if not data["tool_results"] and not data.get("local_ids"):
        if name == "caller":
            return {"tool": "read_file", "path": "lookup.py", "start": 1, "end": 2}
        return {"tool": "find_references", "query": "return"}
    evidence = data["evidence"]
    reason = REASONS[index]
    refs = []
    for e, n in [(evidence[0], line)] + ([(evidence[-1], 2)] if name == "caller" and not omit_local else []):
        refs.append(dict(id=e["id"], line=n, reason=reason,
                         quote="invented" if fabricate else e["lines"][str(n)]))
    unknown = verdict == "UNVERIFIED"
    return dict(verdict=verdict, rationale=reason, path=reason,
                support=refs if verdict == "SUPPORTED" else [],
                against=refs if verdict == "CONTRADICTED" else [],
                unresolved=c["assumptions"] if unknown else [],
                assumptions=[] if unknown else [dict(assumption=c["assumptions"][0],
                                                      reason=reason, id=refs[-1]["id"])])


class Handler(BaseHTTPRequestHandler):
    fabricate = False
    omit_local = False

    def log_message(self, *_):
        pass

    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        data = json.loads(body["messages"][-1]["content"])
        reply = json.dumps(mock(data, self.fabricate, self.omit_local))
        payload = json.dumps({"choices": [{"message": {"content": reply}}]}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--live", type=Path, help="explicit opt-in, path to trusted model TOML")
    parser.add_argument("--ocr", help="also opt in to configured upstream model, give model label")
    args = parser.parse_args()
    if args.ocr and not args.live:
        parser.error("--ocr requires --live")
    out = Path(tempfile.mkdtemp(prefix="codedeer-"))
    repo = out / "repo"
    repo.mkdir()
    print(f"Artifacts in {out}", flush=True)

    def git(*cmd):
        return subprocess.check_output(["git", "-c", "core.autocrlf=false", "-c",
                                        "core.hooksPath=/dev/null", *cmd], cwd=repo)

    git("init", "-q")
    (repo / "lookup.py").write_text("def lookup():\n    return None\n")
    for name, case in CASES.items():
        (repo / (name + ".py")).write_text(case[0] + "\n")
    git("add", ".")
    git("-c", "user.name=Demo", "-c", "user.email=demo@example.org",
        "-c", "commit.gpgsign=false", "commit", "-qm", "baseline")
    for name, case in CASES.items():
        (repo / (name + ".py")).write_text(case[1] + "\n")
    (out / "changes.diff").write_bytes(git("diff", "--no-ext-diff", "--no-textconv"))
    claims = out / "claims.json"
    claims.write_text(json.dumps(CLAIMS, indent=2))
    server = None
    if args.live:
        config = args.live.resolve()
    else:
        server = HTTPServer(("127.0.0.1", 0), Handler)
        Thread(target=server.serve_forever, daemon=True).start()
        config = out / "mock.toml"
        config.write_text(f"""[model]
provider="openai-compatible"
name="scripted"
base_url="http://127.0.0.1:{server.server_port}/v1"
[review]
max_requests=20
max_context_bytes=200000
""")

    def run(label, *cmd, code=0, settings=config):
        proc = subprocess.run([BIN, "--config", settings, "--out", out / "runs",
                               "--format", "json", *cmd], cwd=repo, capture_output=True)
        if proc.returncode not in (code if isinstance(code, tuple) else (code,)):
            raise RuntimeError((proc.returncode, proc.stderr.decode(), proc.stdout.decode()[:500]))
        (out / (label + ".json")).write_bytes(proc.stdout)
        result = json.loads(proc.stdout)
        print(label, result.get("counts", result.get("status", "OK")))
        return result

    codes = (0, 2) if args.live else 0
    raw = run("discovery", "review", "--discovery-only", code=codes)
    reviewed = run("review", "review", code=codes)
    verified = run("verify", "verify", claims, code=codes)
    for result in (raw, reviewed, verified):
        if result["incomplete"]:
            print("Incomplete run, inspect summary before scoring:", result["directory"])
    if args.ocr:
        start = monotonic()
        subprocess.run(["ocr", "review", "--format", "json", "--output", out / "ocr.json"],
                       check=True, cwd=repo)
        (out / "ocr-meta.json").write_text(json.dumps(dict(
            seconds=monotonic()-start, model=args.ocr, head=reviewed["head"],
            version=subprocess.check_output(["ocr", "--version"], text=True).strip())))
    if server:
        assert raw["usage"]["requests"] == 1
        assert reviewed["usage"]["requests"] == 10
        assert verified["usage"]["requests"] == 11
        caller = next(r for r in verified["receipts"] if r["claim"]["file"] == "caller.py")
        assert caller["evidence"][-1]["file"] == "lookup.py"
        assert caller["evidence"][-1]["lines"]["2"] == "    return None"
        Handler.omit_local = True
        missing = run("missing-citation", "verify", claims, code=2)
        rejected = next(r for r in missing["receipts"] if r["claim"]["file"] == "caller.py")
        assert rejected["error"] == "critic skipped investigation"
        Handler.omit_local = False
        assert reviewed["counts"] == {"supported": 2, "contradicted": 2, "unverified": 1}
        for r in verified["receipts"]:
            assert r["decision"]["verdict"] == CASES[Path(r["claim"]["file"]).stem][-2]
        receipt = Path(verified["directory"]) / "claim-F001.json"
        run("explain", "explain", receipt)
        markdown = subprocess.check_output([BIN, "--config", config, "--out", out / "runs",
                                            "verify", claims, "--offline", "--format", "markdown"],
                                           cwd=repo, text=True)
        assert all(c["id"] in markdown for c in CLAIMS)
        (out / "offline.md").write_text(markdown)
        limits = out / "tool-limit.toml"
        limits.write_text(config.read_text() + "max_tool_calls=0\n")
        limited = run("tool-limit", "verify", claims, settings=limits, code=2)
        assert all(r["error"] == "tool budget exhausted" for r in limited["receipts"])
        assert run("fresh", "recheck", receipt)["status"] == "unchanged"
        run("again", "recheck", receipt, "--again")
        Handler.fabricate = True
        invalid = run("fabricated", "verify", claims, code=2)
        assert invalid["counts"]["unverified"] == 6
        assert invalid["receipts"][0]["error"] == "invalid evidence citation"
        (repo / "changed.py").write_text(CASES["changed"][0] + "\n")
        assert run("stale", "recheck", receipt)["status"].startswith("stale")
        git("restore", ".")
        assert run("empty", "review")["usage"]["requests"] == 0
        for name, case in CASES.items():
            (repo / (name + ".py")).write_text(case[1] + "\n")
        server.shutdown()
        server.server_close()
        print("Scripted protocol checks passed. No model quality measured.")


if __name__ == "__main__":
    main()
