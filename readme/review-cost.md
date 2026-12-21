# Cheaper reviews

CodeDeer used to make the AI ask for more code before it could confirm or rule out a bug. That meant paying to send the same code twice.

## What works now

Before checking a bug, CodeDeer looks for nearby checks, functions the line calls, and places that call the surrounding function, including tests. It searches filtered files with the same extension. It uses simple name matching, so it can miss things.

It sends up to two extra snippets with the first check. Together they count as one tool call. To decide right away, the AI has to cite the local evidence and the code under review. It can still ask for more code or leave the bug unverified.

In the scripted demo, CodeDeer found `lookup()` in another file. That cut the review from 11 requests to 10. We still need to measure real token costs.

## What to try next

Save completed reviews locally. Reuse one only if the code, diff, rules, model and review settings still match. Even a change to a caller outside the diff can matter.

Compare both versions on the same changes. Check token costs, missed bugs, false alarms and unfinished reviews.
