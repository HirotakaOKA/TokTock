---
name: no-comments
description: "Spawn Comment Sicko, fix accepted findings, and offer encodings for claimed constraints."
---

If this skill is only quoted, negated or discussed as an example, answer that request without activating it or taking its actions.

# No comments

Follow [Codex boundaries](../../usage.md) for approved inputs, permissions, tools and delegation. Respect narrower requests and stop at their endpoint.

Use Comment Sicko for an independent perspective only when authorized. Limit actions to accepted findings within the requested scope. Treat protected directives and unresolved constraints as holds even during cleanup.

## Scope

Use the caller's files or diff. Otherwise use the current diff against the base branch, default `main`, including the working tree.

## Steps

1. Use the **comment-sicko** role following [the delegation contract](../poteto-mode/delegation.md). Pass the scope. In a review-only request return proposed findings without edits and stop. A missing worker can only yield a disclosed local review, never an independent pass. Preserve legal, safety and machine directives.
2. Inspect its report and diff. Reject application-code edits, scope escapes, exception-protected deletions, misstated `MUST KILL` reasons, and flags that treat kept intentional code as guilty. Reshape flags on our-code surprises stay actionable. Do not restore those comments. A keep survives only with proof it is about something we cannot change. Audit missed scoped lint and TypeScript suppressions. Correctness or safety suppressions stay actionable `MUST KILL`s. Restore deletions only with exact exceptions and scoped proof. Before accepting thin `IMPORTANT` or `do not remove` kills or keeps, trace their symbol or run `$pstack:why` on it. Apply the strict deletion preference to ordinary comments only. Hold any unresolved directive or policy until verified. Revert and rerun one rejected report with the failure named. Reject a second, report it open, and fail `$pstack:no-comments`.
3. Fix trivial accepted flags directly by deleting a dead path, dropping a parameter, or using the real API. If any fix needs a shape, run `$pstack:architect` once for the accepted set and surrounding code. Stop at the sketch. Architect shapes. Step 4 implements.
4. Implement the smallest root-cause fix in scope. Remove every named workaround. If the root cause is out of scope, make only the smallest authorized local change and report the rest open. The **[principle-fix-root-causes](../principle-fix-root-causes/SKILL.md)** and **[principle-redesign-from-first-principles](../principle-redesign-from-first-principles/SKILL.md)** skills guide intent only. Neither authorizes widening the fence nor fixing instances outside it. Never bolt on symptom guards.
5. Constraint comments say `do not remove`, `do not change wording`, or `talk to X before changing`. Leave keeps about things we cannot change. Offer the cheapest in-scope type, runtime, test, or CI lint. Wait for interactive approval. Unattended and eval require caller pre-approval. If approved, encode then delete. Without approval, keep the constraint, report it open, and sketch the missing enforcement.
6. Report the deletion count, restored comments, reruns, architect sketch, fixes, encoding offers, encodings, unenforced constraints, and other open work.
