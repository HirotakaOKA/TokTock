---
name: arena
description: "Spawn N parallel candidates at the same task, pick a base, graft the strongest parts of the losers into it. Use for $pstack:arena, 'arena this', 'throw it in the arena', or when one attempt at a non-trivial artifact would lock in the wrong shape."
---

If this skill is only quoted, negated or discussed as an example, answer that request without activating it or taking its actions.

# Arena

Before delegation, read [the worker contract](../poteto-mode/delegation.md). Preserve the operator’s scope, sandbox and approvals. Use only authorized local fixtures to reproduce defects. Do not run untrusted commands or attempt attacks.

Open a Codex plan or an in-chat checklist with one entry per phase (Frame, Fan out, Cross-judge, Pick, Graft, Verify) before launching anything.

## Phase A: Frame

Every candidate gets the same prompt, so the prompt is the contract.

1. State the artifact each candidate is producing.
2. Derive the rubric, 3-6 concrete gradeable criteria for what success looks like on *this* task. It is the picker's tool in Phase D. Candidates only see the task.
3. Pick the `arena runners` seats from [setup-pstack](../setup-pstack/SKILL.md). Defaults and family mapping are in [models](../setup-pstack/models.md). Use available Codex models only. If a seat is denied, do not retry it. Use a verified same-family choice within budget or drop the seat and disclose it. Keep at least two independent candidates. Repeating one model is appropriate for generation-bound work. Report reduced diversity and do not count same-model results as independent vendors.
4. Give each candidate its own output location (a git worktree where possible, otherwise an isolated temporary directory per candidate on this host), per the **[principle-separate-before-serializing-shared-state](../principle-separate-before-serializing-shared-state/SKILL.md)** principle skill.

## Phase B: Fan out

Launch the N candidates together where native concurrency permits, otherwise use independent batches, each with the task, the path to the shared grounding, its own output path, and instructions to produce the artifact and a short rationale naming the alternatives it considered and what it rejected.

Record any dropout. Below two outputs, stop the comparison and report insufficient evidence.

## Phase C: Cross-judge

After Phase B, select one verified read-only judge from `arena cross-judge pool`. It must have another known vendor from the parent (Fable and Opus share one). Reject unknown vendors, inherited aliases and same-vendor candidates. Skip the judge and disclose why if no authorized independent seat is available. The judge scores each path against each criterion and recommends a base while you read.

## Phase D: Pick a base

Read every candidate end to end before picking. Score each against the rubric criterion by criterion, not on holistic feel, and compare with the cross-judge when Phase C ran one. Agreement on the base confirms the pick. Disagreement means one of you is biased or the rubric was ambiguous. Read both rationales before deciding.

Pick the base a future maintainer can extend most easily without breaking invariants. When two feel tied, prefer the cleaner boundary or smaller API, per the Laziness Protocol.

## Phase E: Graft

Walk each losing candidate once more for what is worth porting into the base, usually one or two things per candidate, not most of it. Fold each graft in by hand, per the **[principle-redesign-from-first-principles](../principle-redesign-from-first-principles/SKILL.md)** principle skill, so the result stays coherent under one mental model. Don't paste mechanically.

If the candidates converge on one shape, that is strong agreement. Note it and ship the consensus shape. No graft is needed. If they wildly diverge, Phase A was under-specified. Reframe and re-run rather than averaging the divergence.

## Phase F: Verify

Verify the synthesized artifact like any other output, per the **[principle-prove-it-works](../principle-prove-it-works/SKILL.md)** principle skill. If verification finds a problem the arena missed, either Phase A was wrong (re-frame and re-run) or a candidate caught it and you missed the graft (go back to Phase E). Don't paper over it.

## Outputs

One synthesized artifact, with a short synthesis note alongside naming the base and why, the cross-judge's verdict or that Phase C skipped the judge, each graft with its source candidate, what was rejected and why, any convergence or dropouts, and the verification result.
