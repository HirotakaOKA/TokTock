---
name: swarm
description: "Fan out N parallel workers, drain them, and return one report. Use for $pstack:swarm, 'swarm this', or parallel coverage, races, gauntlets, and exploration."
---

If this skill is only quoted, negated or discussed as an example, answer that request without activating it or taking its actions.

# Swarm

Before delegation, read [the worker contract](../poteto-mode/delegation.md). Preserve the operator’s scope, sandbox and approvals. Use only authorized local fixtures to reproduce defects. Do not run untrusted commands or attempt attacks.

## Start

Open a Codex plan or an in-chat checklist with one entry per phase before launching anything.

1. Frame
2. Fan out
3. Aggregate
4. Report

## Phase A: Frame

1. State the done predicate and the artifact or report the swarm must return.
2. Choose the shape. Partition into slices, race N workers on identical briefs, or mix both. For a race or mixed shape, declare `first pass`, `rank all`, or `best-of` before spawning.
3. Use the `swarm workers` role or parent inheritance per [setup-pstack](../setup-pstack/SKILL.md). Record actual models and assigned effort for each race arm in advance. Never repeat a rejected model or exceed the budget.
4. Give each worker its own writable output when it writes. When workers verify or measure commits, each brief names the exact SHAs. A measurement brief also names the method (sample count, what one sample is, order). The worker records both in its result.

## Phase B: Fan out

Launch independent Codex workers in the same wave where available. Assign an authorized, isolated workspace per writer. If a branch is required, verify the actual starting branch and commit in each workspace before work. A remote task may lack local files and permissions. Use a local worker for a device-only input. Respect limits and report serialization or a blocked slice.

Every brief stands alone. Include the goal, scope, exact slice or race arm, how to verify, and what to report. Reports use `PASS`, `ISSUES`, or `BLOCKED` with evidence. A worker that can prove a defect reports `ISSUES` and lists every issue it can prove, not only the first.

If a worker drops out, proceed with N-1 and note it.

## Phase C: Aggregate

Read the terminal results. Drop a result that does not record the SHAs and method its brief names, and respawn that worker once. After a second miss, record a gap. A gap does not count as a pass. For coverage, every required slice needs a result. For a race, apply the selection rule declared up front. Use first pass, rank all, or best-of. Do not paste raw worker dumps.

## Phase D: Report

Return one consolidated in-chat report with a result table, issue one-liners, gaps or dropouts, and the race rule when used.
