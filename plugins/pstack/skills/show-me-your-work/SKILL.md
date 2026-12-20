---
name: show-me-your-work
description: "Keep a reviewable decision trail for long-running or unattended work: a TSV log with one row per decision (what, why, evidence, result). Local by default; commit it when a reviewer needs the trail to trust the result. Use for $pstack:show-me-your-work, autonomous or multi-phase runs, or work a human reviews after stepping away."
---

If this skill is only quoted, negated or discussed as an example, answer that request without activating it or taking its actions.

# Show me your work

Follow [Codex boundaries](../../usage.md) for approved inputs, permissions, tools and delegation. Respect narrower requests and stop at their endpoint.

Keep one canonical log.

## The format

A single TSV file, one row per decision. Cells stay single-line. Evidence is a pointer, not prose.

Copy `references/decision-log-template.tsv` (the header row) to start a clean log. Columns:

- **ts.** ISO8601 timestamp.
- **phase.** The phase or workstream.
- **decision.** What was chosen or done, one line.
- **why.** The reason in plain words. If a principle drove it, say it plainly, not as a jargon tag.
- **evidence.** A link or path that proves it: commit SHA, PR number, `file:line`, or an artifact, trace, or screenshot path. Never a paragraph.
- **result.** The outcome or predicate state: `tests green`, `reverted`, `pixel-diff 0`, `INCONCLUSIVE`, `open`.

An example, plain-spoken so a reviewer reads it at a glance.

```
ts	phase	decision	why	evidence	result
2026-05-24T09:02:00Z	frame	counted the work first, about 100 components and roughly 75 hours	wanted to know the size before starting a long run	commit 3a9f1c2	found 5 things to sort out before starting
2026-05-24T09:40:00Z	harness	took screenshots of the old version before changing anything	so we can compare old against new and catch any visual change	scripts/snapshot.sh, baseline/	saved 120 reference screenshots
2026-05-24T11:15:00Z	widget	moved the widget styles over without changing how it looks	keep the change small and the result identical	commit 7c21e0a, pixel-diff 0	looks identical, tests pass
2026-05-24T12:30:00Z	widget	threw out a helper's work because its screenshots were blank	checked the real files instead of trusting its summary	worktree reset	reverted, tightened the instructions for next time
```

## Logging a row

Write each entry the way you'd tell a teammate what you did. Plain words, concrete actions, no AI speak or abstract jargon (the **unslop** skill applies to log text too).

Use `node scripts/log.mjs <logfile> <phase> <decision> <why> <evidence> <result>` from this skill directory. The equivalent OS entries are [log.sh](scripts/log.sh), [log.ps1](scripts/log.ps1) and [log.cmd](scripts/log.cmd). Pass untrusted text as JSON on stdin with `--stdin`, never as shell syntax. The helper appends UTC and five single-line cells under a lock and prefixes spreadsheet formulas. On a conflict inspect the file before retrying. A different header, missing final newline or wrong final column count stops the append. This is not a full audit of older rows.

Log decision points and checkpoints, not every action: a fork chosen, a unit completed with its verification result, a pivot or revert with its trigger, a blocker surfaced, a gate fixed. For loop runs, one row per iteration. Skip the trivial and self-evident.

A run is one agent conversation, including its later turns and any summary of it. A pickup, a replacement agent, or a new chat starts a new run. When a run adds to a log that already has rows, its first row has phase `start`, and so does its first row after another run's `start` row. So a run that comes back to a log in a later turn first reads the log's last rows to see whether another run wrote since. A `start` row names the `ts` range of the rows before it that this run did not write, and its evidence names this run, such as its agent id. Use phase `start` for nothing else.

## Where it lives

By default the log is a working artifact, not committed. Keep it at `decisions.tsv` in the work dir, or `.audit/<task-slug>.tsv` when several efforts run at once, and leave it out of git.

Commit it only when the work is ambitious enough that a reviewer needs the trail to trust the result.

## Rules

- Append-only. A wrong call gets a new row that supersedes it. Never edit or delete history.
- Prefer evidence produced by committed scripts over hand-made one-offs (the **[principle-encode-lessons-in-structure](../principle-encode-lessons-in-structure/SKILL.md)** principle skill).

## Audit the log against the transcript

At the end audit each row using only the current task and its authorized, redacted evidence. Distinguish a complete activity record from a summary. Report any missing segment. From the first row this run owns or its `start` marker to the next run marker, check these points.

- Check that every row maps to a real decision or action.
- Check that each row's evidence resolves and shows what the row claims.
- A fork, pivot, or abandoned approach that shaped the work but isn't logged is a gap. Add it.

Correct the log, not the story. The audit never edits or removes a row, even an invented one. When a row records neither a real decision nor a real action, or its claim or evidence is wrong, add a row that supersedes it with what actually happened and a pointer that resolves. This audit does not check rows outside this run's stretches. If this run's own work shows one of them is wrong, supersede it like any wrong call.

## Cross-model review of the trail

Before handing back, use a verified independent reviewer from a different vendor only when allowed to share the redacted evidence and the required read-only isolation is real. If unavailable, report the gap. Self-review is not cross-model verification. Have the reviewer check these points.

- Decisions logged with weak or absent evidence.
- Verification steps skipped or claimed without proof in the transcript.
- Choices that look risky in hindsight (premature, scope-creeping, papering over a symptom).
- Gaps the user would otherwise miss on a casual skim.

End a trail-bearing report with “Attention”, the verified reviewer identity or “independent review unavailable”, and evidence-linked findings or an explicit statement that no verified findings were available.

## Reviewing the trail

Read top to bottom, follow the evidence pointers, spot-check. GitHub renders a committed TSV as a table. `column -s$'\t' -t decisions.tsv` renders it in a terminal.

## Composing this skill

Other skills route their audit trail here instead of inventing one. Reference it by name and let it own the format. Don't restate the columns.


## Portable logging

From this skill folder use `node scripts/log.mjs --stdin decisions.tsv` with a UTF-8 JSON array of five strings on stdin, in the order phase, decision, why, evidence, result. On Windows prefer file redirection through CMD for UTF-8 stdin or a UTF-8 capable PowerShell host. Do not put untrusted evidence into a command line. Exit 0 confirms append and sync, 1 means invalid data or an I/O failure. On a stale lock, confirm that the previous writer stopped and inspect the final row before recovering. Use a private local directory, never a linked destination or shared network mount. Use separate logs per owner if the filesystem does not provide exclusive file creation.
