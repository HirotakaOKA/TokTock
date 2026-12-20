### Worktree and simulator cleanup

1. Record available disk space on this host. From the poteto-mode directory use `node scripts/worktree-audit.mjs -b <pr-base-ref> <repo-path>`. On Linux `scripts/worktree-audit.sh` also works. Compare the base with the actual PR target. Only local Git state is inspected. No implicit fetch or transcript access.
2. The bucket is advice, not permission. Resolve the main worktree, active and pinned chats, PR status, every owner, pending tasks and sibling worktrees from authorized information. Hold anything unknown, stale or in use.
3. Check usage for every proposed path with the owner, including workers the sidebar may omit. Never search unrelated conversations. A detached head, locks or missing branch cannot prove disposability.
4. Pause on potential loss. Report tracked changes, ignored files, untracked files, unsent commits, missing refs and uncertainty. Never label scratch data disposable by extension.
5. Only with a path-specific grant and fresh evidence for every gate, remove the confirmed clean worktree by its exact Git path using normal Git protection. Never force removal, recursively delete leftovers or delete a branch. Re-list and compare disk usage. If Git refuses, keep the path.
6. Simulators, caches and application data are separate assets. Identify the platform, ownership, recoverability and explicit scope first. Do not extrapolate a worktree grant to them.

**Reply:** space before and after if measured, what was removed, and a reason for each retained path.


See [audit input and output](../scripts/worktree-audit.md) for optional local evidence and exit status.
