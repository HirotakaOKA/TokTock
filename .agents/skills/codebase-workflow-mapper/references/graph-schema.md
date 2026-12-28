# Normalized graph schema

Maintain this logical structure even when the HTML embeds it as JavaScript instead of separate JSON.

```json
{
  "repository": {
    "name": "string",
    "revision": "commit hash or working-tree marker",
    "generatedAt": "ISO-8601 timestamp",
    "sourceRoot": "display-safe path",
    "coverage": {
      "mode": "complete|representative-subset",
      "mappedWorkflowCount": 0,
      "entryPoints": {
        "ui": 0,
        "api": 0,
        "worker": 0,
        "event": 0,
        "scheduled": 0,
        "cli": 0,
        "migration": 0
      },
      "testFileCount": 0,
      "exclusions": ["short factual exclusion"]
    }
  },
  "workflows": [{
    "id": "stable-slug",
    "label": "string",
    "summary": "string",
    "entryNodeIds": ["node-id"],
    "stages": [{
      "id": "stable-slug",
      "label": "string",
      "system": "client|server|database|worker|external|tooling",
      "operationNodeIds": ["node-id"],
      "branchNodeIds": ["node-id"]
    }]
  }],
  "nodes": [{
    "id": "stable-id",
    "label": "symbol or resource name",
    "kind": "workflow|component|hook|function|method|class|route|middleware|event|state|table|query|policy|external-service|test|branch|gap|command",
    "system": "client|server|database|worker|external|tooling",
    "source": { "path": "relative/path", "line": 1 },
    "detail": "short factual description",
    "workflowIds": ["workflow-id"]
  }],
  "edges": [{
    "id": "stable-id",
    "from": "node-id",
    "to": "node-id",
    "type": "CALLS|RENDERS|TRIGGERS|HANDLES_REQUEST|READS|WRITES|SENDS_TO|RECEIVES_FROM|UPDATES_STATE|TESTS|AUTHORIZED_BY",
    "detail": "optional short fact"
  }],
  "gaps": [{
    "id": "stable-id",
    "label": "string",
    "reason": "why static resolution stopped",
    "source": { "path": "relative/path", "line": 1 },
    "workflowIds": ["workflow-id"]
  }],
  "externalContext": [],
  "inventory": {
    "generatedAt": "ISO-8601 timestamp",
    "scope": {
      "filesScanned": 0,
      "symbolsDiscovered": 0,
      "resolvedCallEdges": 0,
      "language": "resolver description"
    },
    "symbols": [{
      "id": "stable source-derived id",
      "name": "symbol name",
      "kind": "function|class",
      "source": {"path":"relative/path","line":1},
      "workflowIds": ["workflow-id"],
      "callerIds": ["symbol-id"],
      "calleeIds": ["symbol-id"]
    }],
    "edges": [{"from":"symbol-id","to":"symbol-id","type":"CALLS"}]
  }
}
```

## Invariants

- IDs are unique and stable within the analyzed revision.
- Every displayed operation resolves to a node and every edge resolves to existing nodes.
- Direction reflects execution/dependency direction, not screen layout.
- Node `workflowIds` enable later shared-dependency discovery without duplicating nodes.
- `externalContext` stays empty unless the user explicitly supplies non-source context, which must remain visibly separate.
- A gap is not an operation and never fills a missing link in a way that implies execution.
- Coverage is explicit. `mappedWorkflowCount` never implies whole-repository completeness unless `mode` is `complete`.
- `inventory` is optional and belongs to Phase 2. Its scope counts describe observed index output, not semantic completeness.
