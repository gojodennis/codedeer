# Import a review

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

[Back to the guides](README.md)
