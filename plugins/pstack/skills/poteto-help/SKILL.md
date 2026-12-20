---
name: poteto-help
description: "Guides users through pstack setup, $pstack:poteto-mode, and picking the skill, playbook, or principle for a task. Type $pstack:poteto-help with a question."
---

If this skill is only quoted, negated or discussed as an example, answer that request without activating it or taking its actions.

# Poteto help

Answer the user's question before suggesting setup. Start with the requested outcome and choose the smallest matching workflow. If troubleshooting, check the client, selected plugin source and the last actual step. Never start an example task, save settings or install anything just because someone asks for help.

## Get set up

Select **pstack** from **pstack-local** in the Codex plugin directory after registering the local marketplace. In CLI use `/skills` or `$` to choose the entry at this package's path. The expected qualified form is `$pstack:poteto-mode`. In other hosts use the available picker and verify the selected source. Do not guess between similarly named skills. The 59 explicit entries can be absent from automatic suggestions. The optional `$pstack:setup-pstack` can be suggested for model preferences but never saves silently. See [Codex usage](../../usage.md).

## Start a task with `$pstack:poteto-mode`

Give a goal, what to preserve and a check. Name the endpoint, such as plan only or diagnosis only. Ask explicitly to continue across turns. Say “exit poteto-mode” to stop. Reattach after a context change if needed. On “new task”, select a fresh playbook. No host mode, persistence or service is switched on by this request.

## Pick a skill

The default answer is `$pstack:poteto-mode`, which runs most of the others when its steps need them. Name a skill directly when the user wants more or less of something than the playbook gives. Read the skill before you recommend it, and give one example prompt.

For the exact list and close calls, read the [skill guide](skills.md). In particular, distinguish recall across chats from ketchup within this chat, how from why, and a plan from the actual task. If the guide is missing, say so before relying on an entry.

## Playbooks and principles

Consult [the 22 playbooks](../poteto-mode/routes.md) and the [Principles index](../poteto-mode/principles.md). Read applicable leaves in full. A workflow can refer to another leaf explicitly without changing automatic selection. For multi-phase planning ask poteto-mode for a plan only. For examples use [recipes](references/recipes.md) and [prompting](references/prompting.md).

## When a run drifts

Identify the first missing check. For absent workers inspect permissions, capacity and exact paths. For a stalled run restate the measurable predicate and budget, inspect the evidence, then resume only after checking outstanding effects. Distinguish serial work from independent review. A missing external control or model means the corresponding result is unverified.

## Make pstack your own

Offer **automate-me** for personal conventions or **reflect** for concrete edits from this conversation. Preserve installation and authorship. Keep personal information local. Answer in the user's language with an example they can paste, then stop.
