# codemap

A skill that maintains `CODEMAP.md`: a readable architecture map showing how a project
works, from an incoming request, command or event to its observable result.

The main diagram follows execution and data flow. A module table connects its nodes to
real files and symbols, and short scenario descriptions explain important transitions.
Imports are navigation aids, not a substitute for tracing the code.

## Install

```sh
git clone https://github.com/Zaskars/codemap-skill.git ~/.claude/skills/codemap
```

Or place the skill in `.claude/skills/codemap/` for one project. For Codex, the corresponding
personal skill location is `~/.agents/skills/codemap/`.

The skill uses the agent's code-reading tools. It has no bundled CLI or Python dependency
and is not restricted to Python projects.

## Use

| Request | What it does |
|---|---|
| `/codemap` | Update affected flows; build the map if missing. |
| `/codemap full` | Trace the main scenarios and rebuild the architecture overview. |
| `/codemap explain <question>` | Explain from the map and verify relevant details in code. |
| `/codemap check` | Compare mapped behavior with code, report drift, change nothing. |

Pass a directory to limit scope, for example `/codemap ./backend`.

## What the map contains

- Project purpose and a primary Mermaid diagram from trigger to result.
- Meaningful arrows: request payloads, calls, queue events, storage operations and responses.
- A concise module table with path/symbol evidence.
- One to three main scenarios, including asynchronous boundaries where relevant.
- Explicit unknowns and a short architecture-change log.

Incremental updates consider changes across the scope, including edits by others,
deletions and affected consumers. A function-body change can alter a flow without
changing imports. Existing useful flow diagrams are preserved and updated.

## Verification

A completed map must show a real trigger, processing and an observable result, with code
evidence for its main transitions. Generated file inventories do not satisfy this check.
`/codemap check` reports whether the checked flows match, have drifted, or remain unclear;
it does not certify deployment health or unchecked parts of the project.

The former inventory CLI has been removed. Its `.codemap` artifacts are no longer
required. When refreshing a map created by that version, the agent replaces the import
presentation with traced flows and retains useful verified explanations.

## License

MIT
