# P06 Codex quota forecasting

Base main and plan index reviewed at `f22226d769bc127a3a4c8457b38430bc47fd86ee`. Work branch `feature/quota-demand-forecast`. Owner: Codex.

| Item | Acceptance | State |
| --- | --- | --- |
| P06/W01 | Independent 7d and 5h readings, configurable caps, history segmentation and conditional forecast | Verified with offline fixtures |
| P06/W02 | Demand alerts, adaptive scenarios, budgets, local activity and visible Trend scope | Verified with CLI, MCP, and a Linux PTY |
| P06/W03 | Integration and PR verification | Local checks verified. Hosted checks shown on the PR. |

The baseline uses elapsed-time averages with separate lookbacks from verified snapshots within the same cycle. A bounded history query filters by the verified account and Codex bucket without creating or converting token-accounting data. The adaptive path is opt-in. It measures observed and active duration separately for UTC weekday/hour slots and requires three dates per future slot. Conditional scenarios do not imply probabilities. The planning tool allocates the remaining voluntary budget over a continuous block, with a separate pre-reset cutoff per window. Activity combines provider, model and project filters. Project selection uses the existing pseudonymous keys and shows days with no matching records as missing.

## Verification

- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`.
- `cargo build --locked --bin toktock --example quota_fixture` then `python scripts/demand_check.py target/debug/toktock target/debug/examples/quota_fixture`. Covers forecasting and a 30-minute plan from stored synthetic history, held-out synthetic usage, fallback, read-only MCP, live Demand warnings and actual terminal input.
- Baseline [Windows run 50822364636](https://github.com/HirotakaOKA/TokTock/actions/runs/50822364636) for `f22226d` failed in three existing `tui::worker` watcher tests. The private portable release workflow stays unchanged. The new pull-request workflow tests Ubuntu and Windows separately.
- Open validation includes authenticated Codex calibration, forecasts on real account patterns, and Windows terminal interaction with real data.
