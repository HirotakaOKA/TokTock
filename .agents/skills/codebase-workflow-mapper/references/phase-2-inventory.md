# Phase 2 reverse dependency inventory

Phase 2 complements forward workflow tracing with a repository-wide symbol index:

```text
forward:  entry point -> workflow operations -> dependencies
reverse:  symbol <- direct callers <- workflows
```

## Build

Run the indexer after the Phase 1 workflow graph exists:

```bash
SKILL_ROOT="${CLAUDE_PLUGIN_ROOT}/skills/codebase-workflow-mapper"
node "$SKILL_ROOT/scripts/build-symbol-index.mjs" <repository-root> <workflow-graph.json> <inventory.json>
node "$SKILL_ROOT/scripts/render-workflow-map.mjs" <workflow-graph.json> <output.html> <inventory.json>
```

The current indexer is a dependency-free JavaScript/TypeScript lexical implementation. It inventories named function declarations, named arrow functions, and classes. It resolves calls within a file and through relative named imports, then propagates mapped workflow IDs from Phase 1 entry operations through resolved call edges.

Do not present its output as a compiler-complete call graph. Package aliases, method dispatch, callbacks passed as values, generated framework registration, reflection, dependency injection, and runtime dispatch can remain unresolved. Display `filesScanned`, `symbolsDiscovered`, and `resolvedCallEdges` as inventory facts, not completeness percentages.

## Reverse-impact semantics

For a selected symbol show separately:

- direct callers: resolved symbols with an edge to the selected symbol;
- calling workflows: distinct Phase 1 workflows propagated to the symbol;
- direct dependencies: resolved symbols called by the selected symbol;
- exact source path and line.

Do not equate direct callers with workflows. Multiple callers may belong to one workflow, and one caller may be reachable from multiple workflows.

## Reconciliation

Use Phase 1 and Phase 2 together to identify:

- mapped workflow nodes with no matching repository symbol;
- reachable symbols omitted from detailed workflow trays;
- shared symbols used by multiple workflows;
- unresolved calls caused by language or framework behavior;
- data, external, authorization, and test boundaries that appear in only one pass.

The current UI exposes the reverse inventory in a separate Dependencies page so the quick-review workflow map remains uncluttered.
