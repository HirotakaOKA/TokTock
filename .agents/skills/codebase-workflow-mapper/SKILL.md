---
name: codebase-workflow-mapper
description: Inspect an unfamiliar software repository, normalize source-backed workflows and dependencies, and render them through the skill's canonical interactive HTML map. Use for consistent codebase orientation and architecture mapping; do not redesign the interface or claim deployment state from source alone.
---

# Codebase Workflow Mapper

Produce a quick-review map that lets an engineer move from an end-to-end workflow to its exact implementation without reading the repository first.

## Scope

Phase 1 maps selected workflows in the current checked-out source tree. It does not score code quality, infer business intent, compare Git commits, or assert what is deployed. When the user requests reverse usage, shared dependencies, callers, or change impact, use the Phase 2 inventory described in [references/phase-2-inventory.md](references/phase-2-inventory.md).

## Required workflow

1. Establish the repository root, primary languages, application entry points, package/workspace boundaries, and generated/vendor directories to exclude.
2. Read [references/extraction-contract.md](references/extraction-contract.md), then inspect the repository using search and language-aware tooling when available.
3. Identify implemented user, API, worker, CLI, scheduled, event-driven, and migration workflows. Prefer concrete entry points over feature names from documentation.
4. Trace each selected workflow through operations, typed relationships, data access, external boundaries, branches, async transitions, authorization checks, and tests.
5. Write the extracted facts as normalized graph data matching [references/graph-schema.md](references/graph-schema.md). Do not invent missing nodes merely to make a path complete.
6. Read [references/template-rendering.md](references/template-rendering.md) and [references/html-contract.md](references/html-contract.md). Render the graph through the canonical template; do not write a new renderer or reinterpret the approved design.
7. Validate the graph and generated file with `scripts/validate-workflow-map.mjs`, then run `scripts/browser-test-workflow-map.mjs` at the reference widths when Playwright is available. Report coverage limits separately from the artifact.

## Packaged tool paths

Resolve every bundled script, reference, fixture, and asset from the directory containing this `SKILL.md`, never from the repository being analyzed. In a Claude Code plugin installation, the skill root is:

```text
${CLAUDE_PLUGIN_ROOT}/skills/codebase-workflow-mapper
```

For standalone skill installations, determine the installed skill directory and use the equivalent absolute path. Keep graph JSON and generated HTML in the analyzed repository's chosen artifact directory; do not write extracted project data into the plugin cache.

## Evidence rules

- Treat source code, manifests, schemas, migrations, configuration, and tests as source facts.
- Treat README and comments as supporting descriptions, not proof that execution exists.
- Label unresolved dynamic dispatch, generated code, framework magic, or ambiguous table/API resolution as a gap.
- Separate source facts from external state. Source can show configuration and deployment code; it cannot prove which commit, migration, secret, service, or database is currently active.
- Use exact repository-relative paths and 1-based line numbers for navigable source facts.
- Do not use a generic “planned” badge. If implementation is absent, omit it from the execution path and record the absence as a gap.
- Do not assign code-quality, complexity, risk, or confidence scores in Phase 1.

## Output

Default filename: `<repository-name>-workflow-map.html` in the user-selected output directory or, when unspecified, a non-source artifact directory such as `outputs/`.

The HTML must be produced by the canonical renderer and work locally without a server, dependency installation, network request, build step, or external CDN. Keep repository files read-only unless the user asks for changes.

If the canonical template or renderer is missing, incompatible, or fails validation, stop and report that packaging defect. Never compensate by inventing replacement HTML or CSS during an ordinary mapping run.

Before finishing, state:

- artifact path;
- workflows mapped;
- important exclusions or unresolved gaps;
- whether any claims use user-supplied context rather than source evidence.

## Phase 2

Do not silently run Phase 2 during an ordinary workflow-only request. When requested, build the repository symbol index after Phase 1, render it as the separate Dependencies page, and state the resolver's limitations. Phase 2 currently supports function/class inventory, direct callers, direct callees, and workflows using a symbol. Recursive transitive expansion and commit comparison remain future work.
