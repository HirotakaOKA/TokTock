---
name: how
description: "Use for \"how does X work\", code walkthroughs before changing something, and placement / ownership / layering questions (\"where should this live\", \"which package owns this\", \"is this the right layer\"). Explains subsystem architecture, runtime flow, onboarding mental models. Use why for motivation."
---

If this skill is only quoted, negated or discussed as an example, answer that request without activating it or taking its actions.

# How

Explore the codebase to answer "how does X work?" questions.

If the scope is ambiguous, state your interpretation and explore. The user can redirect.

## 1. Explain

Prefer one authorized, enforced read-only Codex reviewer who can explore and explain in one pass. Apply [the delegation contract](../poteto-mode/delegation.md). Without enforceable isolation, do the read-only explanation yourself and disclose that it is not an independent review. No changes, services or implementation. Give the reviewer the question and this brief:

> You are writing an architectural explanation for a senior engineer. Explore the codebase and write an explanation that a senior engineer unfamiliar with this area could read and walk away with a solid mental model. They should understand the architecture well enough to start working in it confidently. You have read-only access to the codebase.

## 2. Present

Present the subagent's output. Light edits for clarity or context from the conversation are fine. Do not substantially rewrite it.
