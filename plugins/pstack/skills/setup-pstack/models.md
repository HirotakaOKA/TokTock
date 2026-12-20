# Role table

Run `node "<absolute skill directory>/models.mjs" input.json` or use `-` for a UTF-8 JSON request on stdin. The command only prints a preview. Exit 0 means every seat has a detected ID or an explicit alias. Exit 1 lists `needed` choices. Exit 2 means invalid input or a read failure. Save only `table` after consent.

- `budget` is large, medium or small. `available` is an array of confirmed records with `id`, `family`, `vendor` and `effort` (low, medium, high, xhigh). Use canonical provider identities. For a native model with separate reasoning controls use one ID and an `efforts` array of its actual levels in place of `effort`. Do not pass both. An optional `denied` array excludes IDs for this run. Do not retry those values. Never invent compound model names. `parentVendor` is optional.
- Supply `current` with an earlier table or `legacy` with only the authorized text of a model rule. `choose` overrides individual rows with nonempty arrays of confirmed IDs or aliases. A direct choice takes precedence over an old default. The same request can be previewed repeatedly.
- In the absence of an exact default, the preview uses a confirmed member of the same family at the highest effort at or below the target. Explicit unknown choices need correction. An empty catalog can use the following `choose` table. This keeps the seats but cannot provide model diversity. Confirm each use of a repeated model for judgment. A judge must be verified as a different vendor. The pool can legitimately yield no judge.

```json
{
  "budget": "large",
  "available": [],
  "choose": {
    "feature, refactoring": ["inherit-parent"],
    "bug-fix": ["inherit-parent"],
    "perf-issue": ["inherit-parent"],
    "hillclimb": ["inherit-parent"],
    "judgment and prose": ["inherit-parent"],
    "arena runners": ["auto", "auto", "auto"],
    "arena cross-judge pool": ["auto", "auto"],
    "swarm workers": ["inherit-parent"],
    "interrogate reviewers": ["auto", "auto", "auto"]
  }
}
```

The reference large defaults use Opus 5.5 xhigh fast for the five solo rows, Opus high fast for workers, and Fable 5.2 high, Opus high fast and Gemini 4 Neon xhigh for the two panels. The judge pool starts with Opus high fast and Gemini xhigh. These identify upstream intent, not a Codex entitlement. A budget step reduces the target by one level down to low. Fable and Opus share a vendor. Do not turn a budget into a permission to exceed the agreed cost. A denied identifier is retired for the run. Never retry it under a different spelling.


### Reading the preview

`targets` gives a preference per solo role or a list for a panel. The panel budget starts at high except for the Gemini 4 Neon seat at xhigh. In `table`, each `roles` array is paired with an equally sized `efforts` array. Null effort means inheritance or an unresolved seat. Use confirmed model and effort controls only when the host supports them. If an individual setting cannot be honored, report the actual level or leave it unverified. `ready` means all requested names are available or inherited. It cannot guarantee delegation, price, independence or a successful launch. `judge: null` means no independent judge.

For example, given the confirmed catalog record `{"id":"local-demo","family":"demo","vendor":"example","efforts":["low","medium","high"]}` and `"bug-fix":["local-demo"]` under `choose`, the medium budget previews the same ID at high. The names in this example are synthetic. Do not add them to a real configuration.

A saved table is a preference. Reconfirm availability and budget before each use. Legacy family matching strips an initial `cursor-` and chooses the longest of `claude-fable-`, `claude-` and `gemini-`, otherwise the prefix before the first hyphen. Never equate family diversity with vendor independence. Confirm aliases against actual metadata.
