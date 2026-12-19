# ![CodeDeer](readme/assets/codedeer.png)

**CodeDeer is a Rust CLI that checks AI review comments against your Git working tree.**

A reviewer says a function can divide by zero. Can zero actually reach that line? CodeDeer looks for the failing path and any guard that blocks it. It saves the quoted lines, assumptions, and verdict in a receipt you can recheck after an edit.

## Try it without an API key

You'll need Git, stable Rust with Cargo (edition 2024), and Python 3.10+ for the demo.

```sh
git clone https://github.com/gojodennis/codedeer.git
cd codedeer
cargo build --locked
python fixtures/demo.py
```

Use `python3` if needed. The demo runs a scripted review in a temporary repository. Look for two supported findings, two contradicted, and one unverified in the `review` row.

## What I rebuilt in Rust

I started with [Alibaba's OpenCodeReview](https://github.com/alibaba/open-code-review) and rebuilt the review workflow as a standalone CLI.

- I wrote a Git diff reader that keeps line numbers aligned across staged and unstaged changes.
- I separated finding bugs from checking them. A second model pass can read source and search for counterexamples. Rust checks each citation against the captured code.
- I added JSON receipts so you can inspect the evidence offline and see when an edit makes it stale.

**[Open the CodeDeer guides →](readme/)** to configure your model, review your own repo, or verify an existing report.

Built by [@gojodennis](https://github.com/gojodennis) · [Engineering notes](UPSTREAM.md) · [Apache 2.0](LICENSE)
