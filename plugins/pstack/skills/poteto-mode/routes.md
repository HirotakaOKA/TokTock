# Choose by the user's requested endpoint

Select one initial playbook. Preserve its order in the plan. A narrower endpoint always wins. Use only the explicitly authorized part of a playbook. If no row fits, use **figure-it-out**.

|Playbook|Use for|Stop before or use a different route for|
|---|---|---|
|[investigation](playbooks/investigation.md)|Explain a subsystem from code|Changing the subsystem|
|[bug-fix](playbooks/bug-fix.md)|Fix and reproduce a specific defect|Diagnosis alone|
|[perf-issue](playbooks/perf-issue.md)|Measure and fix a specific performance regression|Reading an existing capture only|
|[hillclimb](playbooks/hillclimb.md)|Iterate toward a measured threshold|One measurement or explanation|
|[runtime-forensics](playbooks/runtime-forensics.md)|Diagnose a running local process|Editing the product or a saved trace alone|
|[trace-forensics](playbooks/trace-forensics.md)|Explain an existing trace without running the app|A new live capture|
|[feature](playbooks/feature.md)|Deliver new behavior through its real entry|An outline or plan only|
|[refactoring](playbooks/refactoring.md)|Change structure while pinning behavior|An intentional behavior change|
|[prototype](playbooks/prototype.md)|Settle a design fork with comparable small experiments|Shipping a prototype without a delivery request|
|[visual-parity](playbooks/visual-parity.md)|Match a fixed visual baseline exactly|A new design or a changed baseline|
|[authoring-a-skill](playbooks/authoring-a-skill.md)|Create or update one workflow skill|Running an existing skill|
|[eval](playbooks/eval.md)|Compare variants under blinded criteria|A single performance measurement|
|[babysit](playbooks/babysit.md)|Check or drive named PRs to readiness|Merging|
|[shipping](playbooks/shipping.md)|Land an authorized contiguous verified run|A status check or an unverified gap|
|[autonomous-run](playbooks/autonomous-run.md)|Pursue a bounded exit predicate over time|Creating a schedule or expanding scope|
|[autopilot-full](playbooks/autopilot-full.md)|Coordinate an explicitly approved queue through landing|A plan or a withheld merge grant|
|[autopilot-stack](playbooks/autopilot-stack.md)|Deliver verified PRs and hand off without merging|Any merge or a push after handoff|
|[session-pickup](playbooks/session-pickup.md)|Resume from a verified trail|Repeating a write whose outcome is unknown|
|[pause-safely](playbooks/pause-safely.md)|Stop and checkpoint on explicit pause|Continuing the queue|
|[multi-phase-plan](playbooks/multi-phase-plan.md)|Plan milestones, file ownership and acceptance|Implementing without a go|
|[worktree-cleanup](playbooks/worktree-cleanup.md)|Audit worktrees and recover space under a specific grant|Removing unverified or in-use work|
|[opening-a-pr](playbooks/opening-a-pr.md)|Open an explicitly authorized PR|Babysitting or merging|
