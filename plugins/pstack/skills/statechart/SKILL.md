---
name: statechart
description: "Check a TLA+ model with TLC or a Lean 4 proof and draw it as Mermaid. Report shortest bug paths for TLA+, and plain-English lemma graphs, proof trees, gaps, failing steps, native code, and custom axioms for Lean 4. Use for $pstack:statechart."
---

If this skill is only quoted, negated or discussed as an example, answer that request without activating it or taking its actions.

# Statechart

Follow [Codex boundaries](../../usage.md) for approved inputs, permissions, tools and delegation. Respect narrower requests and stop at their endpoint.

Draw how a TLA+ system moves between states or how a Lean 4 proof works, in the operator's words.

## Run

Use `node scripts/main.mjs`, `scripts/statechart` on Linux or `scripts\statechart.ps1` / `scripts\statechart.cmd` on Windows. Node 22.18+ on 22.x or 23.6+ with type stripping is required. Check all input code and external tools first. Pass each option once. Use regular local files for the model, config, Lean input and view. Use a separate output directory with no concurrent writers. Use a trusted scratch copy, no production data or secrets. No dependencies are installed. View files execute JavaScript and require `--trust-view` after review. A Lake package can run code and requires `--allow-lake` and a separate authorization for any access it needs.

### TLA+ models

Work in a scratch folder outside the repo, write a TLA+ spec and its config, and run:

```sh
<skill dir>/scripts/statechart SPEC.tla [--config FILE] [--view FILE --trust-view] [--out DIR]
```

Set `TLA2TOOLS` to an approved absolute local tla2tools.jar path (upstream 1.7.4) and optionally `JAVA` to the absolute Java binary. No automatic download. `--tactics` applies only to `.lean` files and exits 2 on `.tla` inputs.

### Lean 4 proofs

Run against a `.lean` file pinned to Lean `v4.34.1`, or a standalone `.lean` file with no `lean-toolchain`:

```sh
<skill dir>/scripts/statechart FILE.lean THEOREM [--allow-lake] [--view FILE --trust-view] [--tactics] [--out DIR]
```

- `THEOREM` takes a full declaration name or a unique dotted suffix in `FILE.lean`. Unsafe declarations and non-theorem definitions exit 2.
- Point `--out` at a scratch folder outside the repo so charts stay out of your checkout. Without `--out`, output goes to `<short-theorem>-proof` beside `FILE.lean`.
- `--view FILE` applies a plain-English view module to `lemmas.mmd` and `proof.mmd`.
- `--tactics` shows raw Lean tactic lines inside `proof.mmd` boxes.
- `--config` applies only to TLA+ specs and exits 2 on `.lean` inputs.
- Set `LEAN_SYSROOT` to the absolute path of the approved local Lean v4.34.1 toolchain. Use a real installation, not a downloading shim. Missing or mismatched versions exit 2.
- Runs on a Lake package call `lake setup-file` in place. `lake setup-file` writes the gitignored `.lake/` folder and may create `lake-manifest.json` when the package has none. Copy the Lake package into a temporary folder first so `.lake/` stays out of your checkout.

## Choose a workflow

Before writing or checking a model, read the complete [TLA+ workflow](tla.md). For a proof read the complete [Lean workflow](lean.md). Stop if the relevant file is inaccessible. These contain the labeling rules, audit boundaries and report instructions. Require trusted inputs and a verified local toolchain. Use an isolated copy with no sensitive data or external access.

Process exit 0 is a clean check, 1 is a counterexample or audit finding, 2 is a tool or input error. On interruption or an incomplete write, inspect the actual directory before resuming. Do not report a partial chart as a verified result. Prefer a new directory on Windows. An existing empty directory receives files individually with the report last, and an interrupted copy can be partial. A forced close can leave temporary files or workers on any host.

## Show the chart

Show `chart.mmd` for TLA+, or `lemmas.mmd` first with `proof.mmd` as an optional drill-down for Lean 4, as `mermaid` code blocks.

For TLA+, the chart budget is 500 states counted by TLC on the config as written. Above 500 states, the command draws only bug paths and writes no `chart.mmd` when no rule breaks. It still checks each rule, and `report.md` gives the state count and each bug path. Shrink the model to draw the whole graph.

When approved and already installed, render charts with Pele per `references/render.md` when the operator asks for an image or a chart is too large to read as text. Do not use another renderer unless the operator asks for it.

## Hand off

Give the operator each chart, its Mermaid text, and the command to regenerate the files into a new `--out` folder.

- For TLA+, add one line per bug with the rule, the operator's sentence for that rule, and the numbered path from `report.md`. State what the model leaves out and any steps hidden by `--view`.
- For Lean 4, lead with the plain-English lemma chart `lemmas.mmd` and include `proof.mmd` as an optional drill-down. List each unproven path and the exit verdict from `report.md`, and note any supporting lemmas hidden by `--view`.

When a TLA+ model describes code, use an authorized, isolated test with harmless inputs to check each path against the real implementation, one step per action. Report unsafe or unavailable checks as unverified. If a bug does not occur, treat the model as wrong until you prove otherwise.
