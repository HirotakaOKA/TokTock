---
name: codemap
description: Build and incrementally update CODEMAP.md with a readable architecture diagram, main execution and data flows, module responsibilities and open questions. Use to explain how a project works, refresh its architecture map or check map drift; read an existing map before exploring an unfamiliar project.
---

# Code map

Maintain one file at the requested project root: `CODEMAP.md`. Its purpose is to show
**how the project works**: what starts a scenario, what processes it, what data moves,
where it is stored and what result reaches the user or caller.

A directory tree or import graph is not a completed code map. Imports help locate code;
they are not the main diagram. Do not require a CLI, Python runtime, graph database,
review queue or `.codemap` artifacts. Apply this workflow to the project's own language.
Write the map in English unless the user requests another language.

## Modes

| Request | Action |
|---|---|
| `/codemap [path]` | Incrementally update; no map means a full build. |
| `/codemap full [path]` | Reconsider the architecture and rebuild the map from code. Preserve useful verified notes. |
| `/codemap explain <question>` | Use the map as a guide; verify relevant stale or missing details in code before answering. Do not rewrite the map unless asked. |
| `/codemap check [path]` | Read-only comparison of map claims and relevant code. Report drift, evidence and unchecked areas. |

A supplied directory defines the scope. Show dependencies outside that directory as
outside scope when their use is confirmed. Do not imply that their internals were reviewed.

## Full build

1. Read the existing map and repository instructions. Inspect tracked and nonignored
   untracked file paths with Git, or use `rg --files` without Git. Skip dependencies,
   generated/build output, caches and bulky datasets. Read manifests and deployment
   commands to locate real entry points. Migration counts do not define core subsystems.
2. Identify 1–3 representative scenarios: for example API request, file upload and
   background report generation. Start at the route, command, event consumer or UI action.
3. Trace each scenario in code: dispatch → calls/validation → transformations → storage
   or external service → returned response, emitted event or produced file. Follow route
   registration, queue producers AND consumers, and response/error branches where relevant.
   Inspect function bodies and configuration; do not infer execution from imports alone.
4. Group the participating code into meaningful responsibilities. Read additional code
   only to resolve missing links or verify significant branches. Aim for 5–12 subsystems
   and at most 25 nodes in the overview; smaller projects need fewer. Put secondary
   scenarios in small separate diagrams when one diagram would become unreadable.
5. Write the map using the format below. Put the purpose and flow diagram first. Include
   external databases, queues and APIs when their use is proved. Distinguish a deployed
   path from an alternative/legacy path whose entry point was not found.
6. Apply the completion check before reporting success. Usually budget around 30–40 tool
   calls for a full map, but narrow the stated coverage rather than filling gaps with guesses.

## Incremental update

1. Read the map and inspect changes across the entire requested scope, including changes
   by others: Git status, working-tree diff against the map's commit, and untracked files.
   A HEAD hash alone does not describe staged/unstaged contents. Inspect deleted and renamed
   paths and their callers too. If the baseline is missing/unavailable, recheck mapped
   entry points and scenarios; do not assume your own edits are the complete delta.
2. Relate changes to existing scenarios. Read diffs and relevant code ranges, expanding
   to callers/consumers when interfaces, routes, state transitions or payloads changed.
   A function-body edit can change a flow even if its imports stay identical.
3. Update affected arrows, labels, steps and module rows. Preserve useful unrelated map
   content. Regroup or redraw when the old structure would become misleading. Do not
   replace a working flow diagram with an automatically generated dependency diagram.
4. Add an architecture-change entry only when the architecture or mapped behavior changed;
   keep the latest 15. If nothing relevant changed, leave the diagram and log alone.
5. Update the verification header only for what you checked. When coverage is partial,
   name the checked scenarios and leave the remainder explicitly unverified. Report the
   concrete changes and outstanding questions in 2–4 lines.

## CODEMAP.md format

````markdown
# Code map — <project>

_Checked: YYYY-MM-DD · HEAD: `abc1234` · working tree: clean/dirty · coverage: <verified scenarios and limits>_

## What this project is
2–3 sentences about its purpose, users and stack. Link to useful README documentation.

## How it works

```mermaid
flowchart TD
    Request["Client<br/>POST /orders"] -->|"OrderDTO"| API["Order endpoint<br/>validate request"]
    API -->|"validated order"| Pricing["Pricing service<br/>calculate total"]
    Pricing -->|"priced order"| Save["Order repository<br/>persist order"]
    Save -->|"INSERT order"| DB[("PostgreSQL<br/>external store")]
    Save -->|"order ID and total"| Response["HTTP 201<br/>created order"]
```

## Modules

| Node / area | Files and evidence | Responsibility / entry point |
|---|---|---|
| Order endpoint | `api/orders.py:create_order` | `POST /orders`; validates input and calls pricing |

## Main flows

1. **Create order:** explain the verified execution sequence, payload transformations,
   storage effect and response. Reference the symbols proving significant transitions.
2. Add another scenario only when it explains a distinct important path.

## Open questions / coverage

- Name unverified behavior, missing entry points and material deviations between code
  and documentation. Distinguish observed facts from inferred roles.

## Agent change log

| Date | Architecture change | Affected flow |
|---|---|---|
| YYYY-MM-DD | Established the initial map from entry points and calls | Create order |
````

This is a structural example, not an architecture to impose on every project. Use queue
consumption/publication for event systems, file inputs/outputs for CLI tools, and actual
UI/API transitions for frontend applications. A background task is a separate execution
boundary, not an ordinary synchronous call.

## Evidence and readability

- Every code node maps to real paths/symbols in the module table. Architectural group names
  may summarize multiple files. External system nodes must have configuration/call evidence.
- Label arrows with the actual payload, event, operation or result. Generic `import`/`uses`
  arrows do not explain behavior. A flow is not proved just because two modules import.
- Quote Mermaid node labels. Keep labels short; put file paths and detail in the table.
  Include the final response/event/file, not only the database write.
- Describe observed behavior, not intended behavior in docstrings. For example, if code
  calculates a validation score but never branches on rejection, do not draw a rejection
  gate. If an intermediate response is accumulated and sent later, do not show it as immediate.
- Do not execute the application, connect to production or load secrets to draw the map.
  Static source inspection establishes code paths, not the health of deployed services.
- Read code ranges or full files when needed for evidence. Keep exploration proportional
  to the mapped flows; do not require semantic approval for every asset or migration.
- When an earlier map is mostly generated inventory, replace that presentation with a
  traced flow map, preserving useful verified explanations. Old `.codemap` files are not
  authoritative for this skill and need not be updated; do not delete them without authorization.

## Completion check

Before calling build/update complete, verify:

- The primary diagram starts from a real trigger and reaches an observable result.
- It shows execution/data flow with meaningful edge labels, not directory dependencies.
- Major transitions have code evidence in the table or flow description.
- Active entry points, asynchronous boundaries and alternative paths are distinguished.
- Unknowns are explicit; placeholders and inventory-only diagrams are not delivered as a finished map.

For `check`, report `matches checked flows`, `drift found`, or `inconclusive` with scope and
path/symbol evidence. Do not claim universal freshness from timestamps, hashes or imports.
