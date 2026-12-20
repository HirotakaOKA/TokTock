### Pause safely

**You own a clean stop. Leave a checkpoint a cold-start agent can resume from.** This is explicit only. On "keep going", "going to bed, keep going", or "don't stop", do not pause.

1. Stop at a safe boundary. Finish the current atomic step or back out of it. Start nothing new, and cancel any nested subagents.
2. Stop all watchers and ask owners to confirm their terminal or pending state. No push, PR or other external operation to pause.
3. Preserve only your own scoped edits. A local wip commit is optional only if the operator authorized it, the index is safe and there is no hold on writes. Otherwise leave the worktree intact.
4. Record intent, verified progress, exact SHA, pending operations and side effects, affected files, first next step and gotchas in an approved durable location or in the reply on hold. Link existing evidence. Never assume a temporary directory survives.

**Reply:** where you are in the loop, what's on disk versus still in your head (paths, no diff dumps), the commits you made and whether the tree is clean, and the first action on resume. This is a pause, not a final report.
