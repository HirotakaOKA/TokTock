# Canonical template and rendering policy

## Architecture

Normal execution has three isolated layers:

```text
repository source
    -> normalized graph JSON
    -> canonical renderer + protected template
    -> repository workflow map HTML
```

Extraction never emits presentation markup. Rendering never discovers or changes source facts. The browser only presents the already-normalized graph.

## Canonical files

The installed skill must package:

- `assets/workflow-map-template.html` — approved markup, CSS, and browser interactions;
- `scripts/render-workflow-map.mjs` — validates graph JSON, safely injects it, and writes the self-contained HTML;
- `scripts/validate-workflow-map.mjs` — verifies structural invariants and browser behavior;
- reference screenshots or deterministic layout assertions for 1024 px, 736 px, and 390 px.

Resolve all paths relative to the skill directory. In Claude Code plugin installs, use `${CLAUDE_PLUGIN_ROOT}/skills/codebase-workflow-mapper`; do not assume the analyzed repository contains the mapper scripts. Do not look for a previously generated conversation artifact or repository-local copy.

If any canonical file is absent or its version marker/checksum is unexpected, report the skill as incomplete. Do not recreate it from memory, screenshots, or this document.

## Normal mapping mode

In a normal repository-mapping request:

1. Write only normalized graph JSON.
2. Run the packaged renderer with input JSON and output HTML paths.
3. Run the packaged structural and browser validation.
4. Do not edit template, renderer, or CSS.

Repository complexity can change graph content, not renderer implementation.

## Template maintenance mode

Template changes are a separate task and require an explicit request to change the visualization design. In maintenance mode:

1. change the canonical template once;
2. preserve the normalized graph interface or version it deliberately;
3. update layout assertions/reference screenshots;
4. render at least two different repository fixtures;
5. validate 1024 px, the ordinary 736 px conversation surface, and 390 px mobile;
6. increment the template version marker.

Never modify the template merely because one repository has more workflows, longer symbols, or more dependencies. Fix content layout generically and verify it against both fixtures.

## Protected visual invariants

The canonical template preserves the approved Practitioner design:

- dark, compact repository-execution-map shell;
- title and repository snapshot metadata in the header;
- one horizontal subway line per workflow;
- fixed workflow-label column followed by evenly distributed stations;
- neutral connecting track with stable workflow color;
- small ring stations and a larger filled selected station;
- inactive workflow lines remain visually muted rather than removed;
- one open technical tray anchored beneath its selected station with a pointer;
- tray header contains stage execution label and source/system context;
- operations are content-sized cards with system label, strong symbol, and secondary kind;
- operations wrap naturally with no internal horizontal scrollbar, and each arrow stays attached to its preceding operation;
- failure branches appear as restrained destructive chips connected to their originating operation when known;
- dependency lens follows the subway/tray and provides synchronized List and Graph views, typed relationships, counts, groups, and breadcrumbs.

The ordinary 736 px conversation surface must retain a single horizontal station line. Responsive station wrapping or stacking begins only when the complete line cannot remain readable on a narrow mobile surface. Do not use a broad tablet breakpoint that converts six stations into multiple rows.

## Allowed data adaptation

The renderer may calculate station spacing, tray anchor position, tray wrapping, relationship groups and counts, fixed-palette workflow colors, and narrow-mobile reflow.

It must not generate new CSS, inline repository-specific style rules, per-repository layouts, new panels, summary cards, badges, or controls.

## Injection safety

Graph data is untrusted. Serialize it as JSON, escape `<`, `>`, `&`, Unicode line separators, and closing-script sequences, and inject it only at the template's dedicated data marker. Never interpolate repository values into CSS, element attributes, executable JavaScript, or raw HTML.

The renderer must reject duplicate/unresolved IDs, absent edge endpoints, stages referencing absent nodes, unsupported kinds, invalid or absolute source paths, non-positive line numbers, missing coverage metadata, and unresolved template markers.

## Regression criteria

At 1024 px and 736 px, each subway stays on one row, the tray visibly connects to its station, and tray/lens content fits without horizontal scrolling or clipped operation cards. At 390 px, content may stack, but remains readable with no document-level horizontal overflow.

Structural tests assert the template version, required regions, data-marker replacement, one open tray, selected-state synchronization, List/Graph parity, and source-copy behavior. Screenshot comparison detects styling drift rather than exact repository text.

## Test workflow

Run both fixture sizes whenever the template or renderer changes:

```bash
SKILL_ROOT="${CLAUDE_PLUGIN_ROOT}/skills/codebase-workflow-mapper"
node "$SKILL_ROOT/scripts/render-workflow-map.mjs" "$SKILL_ROOT/fixtures/minimal-service.json" "$SKILL_ROOT/fixtures/minimal-service.html"
node "$SKILL_ROOT/scripts/render-workflow-map.mjs" "$SKILL_ROOT/fixtures/papermark.json" "$SKILL_ROOT/fixtures/papermark.html"
node "$SKILL_ROOT/scripts/validate-workflow-map.mjs" "$SKILL_ROOT/fixtures/minimal-service.json" "$SKILL_ROOT/fixtures/minimal-service.html"
node "$SKILL_ROOT/scripts/validate-workflow-map.mjs" "$SKILL_ROOT/fixtures/papermark.json" "$SKILL_ROOT/fixtures/papermark.html"
node "$SKILL_ROOT/scripts/browser-test-workflow-map.mjs" "$SKILL_ROOT/fixtures/minimal-service.html"
node "$SKILL_ROOT/scripts/browser-test-workflow-map.mjs" "$SKILL_ROOT/fixtures/papermark.html"
```

The minimal fixture catches assumptions that only work with large graphs. The Papermark fixture exercises five workflows, long operation names, authorization, data, async, external, test, and gap relationships. Browser tests require Playwright and a Chromium-compatible browser; structural validation remains dependency-free.

For an ordinary mapping run, validate the newly generated repository artifact with the structural validator and browser test. Do not update fixture expectations to make a repository-specific failure pass; fix normalized data or make a generic template-maintenance change.
