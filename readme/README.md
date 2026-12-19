# CodeDeer guides

- [Run the demo](demo.md) and inspect a saved review in a temporary Git repository.
- [Configure your model](setup.md) and review changes in your own repository.
- [Import findings](verify.md) and check whether the evidence still matches your code.
- [Understand the limits](limits.md) of each verdict and see what leaves your machine.
- [Run the tests](testing.md) and compare results against the labeled examples.
- [Explore the Rust rewrite](../UPSTREAM.md) and trace design decisions back to OpenCodeReview.

| Command | What you get |
| --- | --- |
| `codedeer init` | A user config with no stored key |
| `codedeer review --base main` | Findings about tracked changes, checked by a separate critic prompt |
| `codedeer verify findings.json` | Evidence for an existing review |
| `codedeer explain receipt.json` | A readable record with numbered snippets |
| `codedeer recheck receipt.json` | A freshness check against the current checkout |


[Back to CodeDeer](../README.md)
