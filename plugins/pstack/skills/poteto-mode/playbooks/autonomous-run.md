### Autonomous run

**You own the exit condition. Define done, then drive to it without stopping.**

1. State the exit condition as a checkable predicate before the first iteration (tests green, repro fixed, all N PRs merged, pixel-diff zero).
2. Prefer a supported native goal and a bounded event wait for CI, a merge or a ref change. Use a permitted watcher with a time-based fallback where available. Otherwise choose a useful interval inside the current run, capped by the agreed deadline and budget. Record the next check. Without an active wait, provide the resume point. Do not schedule anything implicitly. Stop immediately on cancellation, changed authority or an uncertain write.
3. Each iteration makes the smallest change the evidence justifies, verifies it against the predicate, commits if it advanced, discards changes that didn't help. Belt-and-suspenders that "might help" gets reverted, not left to ride.
   Sequence the work via the **[principle-sequence-verifiable-units](../../principle-sequence-verifiable-units/SKILL.md)** principle skill, verifying each unit before the next instead of batching checks at the end.
4. Address reversible blockers within the goal. Keep unrelated follow-ups separate. Surface irreversible decisions, missing authorization, product choices or a real dead end. Return to the predicate after each side fix.
5. Checkpoint every iteration via the **show-me-your-work** skill, a row for what changed and whether the predicate moved.
6. Stop when the predicate is met. A plateau is not a stop, so keep going and pivot your approach to push past it. Surface a genuine dead end rather than spinning, and never relax the predicate to declare victory.

**Reply:** the exit condition, iterations run, what landed, what was discarded, final predicate state.
