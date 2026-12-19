# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 alibaba/open-code-review Contributors
# SPDX-License-Identifier: Apache-2.0
"""Score human-matched findings. One input row per reported finding."""
import json
import sys
from pathlib import Path


def score(mode, rows):
    known = {"changed", "caller"}
    if mode == "verify":
        known.add("existing")
    valid = known | {"false", "unclear"}
    if not all(row in valid for row in rows):
        raise ValueError(f"Use only {sorted(valid)} for {mode}")
    hits = len(known.intersection(rows))
    reported = len(rows)
    return dict(reported=reported, true_matches=hits, false_positives=rows.count("false"),
                unclear=rows.count("unclear"), duplicates=reported-len(set(rows) & known)
                - rows.count("false")-rows.count("unclear"),
                precision=hits/reported if reported else None, recall=hits/len(known))


if __name__ == "__main__":
    root = Path(sys.argv[1])
    matches = json.loads((root / "matches.json").read_text())
    for mode in ("discovery", "review", "verify", "ocr"):
        if mode not in matches:
            continue
        result = score(mode, matches[mode])
        if mode != "ocr":
            run = json.loads((root / (mode + ".json")).read_bytes())
            if run["incomplete"]:
                raise ValueError(f"{mode} incomplete")
            count = len(run["receipts"]) if mode == "discovery" else run["counts"]["supported"]
            if len(matches[mode]) != count:
                raise ValueError(f"Expected {count} rows for {mode}")
            result["unverified"] = None if mode == "discovery" else run["counts"]["unverified"]
            result["requests"] = run["usage"]["requests"]
            result["wall_ms"] = run["wall_ms"]
        print(mode, json.dumps(result))
