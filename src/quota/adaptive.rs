//! Time-of-week scenarios and a budget for a continuous work block.
use super::{Arrival, Forecast, forecast::Sample};
use serde::Serialize;

pub(super) const HISTORY_SECONDS: i64 = 28 * 86400;
const HOUR: i64 = 3600;
const WEEK: i64 = 168;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Slot {
    observed: i64,
    active: i64,
    spent: u32,
    last_hour: Option<i64>,
    dates: u8,
}

fn slot(hour: i64) -> usize {
    hour.rem_euclid(WEEK) as usize
}

pub(super) fn record(profile: &mut [Slot], older: Sample, newer: Sample, max_gap: i64) {
    let (Some(a), Some(b)) = (older.window, newer.window) else {
        return;
    };
    let (Some(old), Some(new), Some(reset), Some(duration)) = (
        a.used_percent,
        b.used_percent,
        b.resets_at,
        b.window_duration_mins,
    ) else {
        return;
    };
    let start = older.last;
    let end = newer.first;
    let elapsed = end - start;
    let hour = start.div_euclid(HOUR);
    if !(1..=max_gap).contains(&elapsed)
        || (end - 1).div_euclid(HOUR) != hour
        || a.resets_at != Some(reset)
        || start < reset.saturating_sub(duration * 60)
        || end >= reset
        || new < old
        || old == 100
    {
        return;
    }
    let bucket = &mut profile[slot(hour)];
    bucket.observed += elapsed;
    if new > old {
        bucket.active += elapsed;
        bucket.spent += u32::from(new - old);
    }
    if bucket.last_hour != Some(hour) {
        bucket.last_hour = Some(hour);
        bucket.dates = bucket.dates.saturating_add(1);
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Scenario {
    pub used_percent: f64,
    pub remaining_percent: f64,
    pub cap_arrival: Arrival,
    pub service_arrival: Arrival,
}

#[derive(Clone, Debug, Serialize)]
pub struct Block {
    pub start_unix: i64,
    pub end_unix: i64,
    pub expected_pp: f64,
    pub allowed_pp: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    pub assessed_seconds: i64,
    pub spans_reset: bool,
    pub observed_cap_already_exceeded: bool,
    pub forecast_pp: f64,
    pub budget_pp: f64,
    pub average_allowed_pp_per_hour: f64,
    pub reduction_percent: f64,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Adaptive {
    pub low: Scenario,
    pub typical: Scenario,
    pub high: Scenario,
    pub plan: Option<Plan>,
}

fn arrival(used: f64, limit: f64, new: f64, start: i64, end: i64, reset: i64) -> Arrival {
    if used >= limit {
        Arrival::Reached
    } else if new >= limit {
        let seconds = (limit - used) / (new - used) * (end - start) as f64;
        if seconds < (reset - start) as f64 {
            Arrival::BeforeReset((start + seconds.ceil() as i64).min(reset - 1))
        } else {
            Arrival::NotBeforeReset
        }
    } else {
        Arrival::NotBeforeReset
    }
}

pub(super) fn project(
    profile: &[Slot],
    baseline: Forecast,
    now: i64,
    captured: i64,
    reset: i64,
    minutes: u16,
) -> Option<Adaptive> {
    if profile.is_empty() || reset <= now || reset - captured > 7 * 86400 {
        return None;
    }
    let live = baseline.medium.or(baseline.short)?.pp_per_hour;
    let short = baseline.short.map_or(live, |p| p.pp_per_hour);
    let used = f64::from(baseline.used_percent?);
    let cap = f64::from(baseline.cap_percent);
    let until = (now + i64::from(minutes) * 60).min(reset);
    let mut totals = [used; 3];
    let initial = |target| {
        if used >= target {
            Arrival::Reached
        } else {
            Arrival::NotBeforeReset
        }
    };
    let mut caps = [initial(cap); 3];
    let mut services = [initial(100.0); 3];
    let mut blocks = Vec::new();
    let mut planned = 0.0;
    let mut preplan = 0.0;
    let mut at = captured;
    while at < reset {
        let hour = at.div_euclid(HOUR);
        let end = ((hour + 1) * HOUR).min(reset);
        let observed = profile[slot(hour)];
        if observed.dates < 3 || observed.observed < HOUR {
            return None;
        }
        let mean = f64::from(observed.spent) * HOUR as f64 / observed.observed as f64;
        let active = if observed.active == 0 {
            0.0
        } else {
            f64::from(observed.spent) * HOUR as f64 / observed.active as f64
        };
        let tau = if reset - captured > 5 * HOUR {
            6.0
        } else {
            1.0
        };
        let blend = 0.75 * (-(at - captured) as f64 / (HOUR as f64 * tau)).exp();
        let historic = [mean * 0.5, mean, active];
        let recent = [live.min(short), live, live.max(short)];
        for i in 0..3 {
            let rate = blend * recent[i] + (1.0 - blend) * historic[i];
            let next = totals[i] + rate * (end - at) as f64 / HOUR as f64;
            for (limit, target) in [(cap, &mut caps[i]), (100.0, &mut services[i])] {
                if *target == Arrival::NotBeforeReset {
                    *target = arrival(totals[i], limit, next, at, end, reset);
                }
            }
            totals[i] = next;
            if i == 1 && minutes > 0 {
                preplan += rate * (end.min(now) - at).max(0) as f64 / HOUR as f64;
                let from = at.max(now);
                let to = end.min(until);
                if to > from {
                    let expected_pp = rate * (to - from) as f64 / HOUR as f64;
                    planned += expected_pp;
                    blocks.push(Block {
                        start_unix: from,
                        end_unix: to,
                        expected_pp,
                        allowed_pp: 0.0,
                    });
                }
            }
        }
        at = end;
    }
    let plan = if minutes > 0 {
        let budget = (cap - used - preplan).max(0.0);
        let assessed = until - now;
        for block in &mut blocks {
            block.allowed_pp = budget
                * if planned > 0.0 {
                    block.expected_pp / planned
                } else {
                    (block.end_unix - block.start_unix) as f64 / assessed as f64
                };
        }
        Some(Plan {
            assessed_seconds: assessed,
            spans_reset: until < now + i64::from(minutes) * 60,
            observed_cap_already_exceeded: used > cap,
            forecast_pp: planned,
            budget_pp: budget,
            average_allowed_pp_per_hour: budget * HOUR as f64 / assessed as f64,
            reduction_percent: if planned > 0.0 {
                (1.0 - budget / planned).max(0.0) * 100.0
            } else {
                0.0
            },
            blocks,
        })
    } else {
        None
    };
    let scenario = |i: usize| {
        let used = totals[i].min(100.0);
        Scenario {
            used_percent: used,
            remaining_percent: 100.0 - used,
            cap_arrival: caps[i],
            service_arrival: services[i],
        }
    };
    Some(Adaptive {
        low: scenario(0),
        typical: scenario(1),
        high: scenario(2),
        plan,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Quota;
    use crate::quota::{View, Window};

    #[test]
    fn observed_profiles_require_coverage_and_plan_stops_at_reset() {
        let mut view = View::default();
        let now = 1_800_000_000_i64.div_euclid(HOUR) * HOUR;
        let reset = now + 3600;
        let window = |v, reset| Window {
            used_percent: Some(v),
            window_duration_mins: Some(300),
            resets_at: Some(reset),
        };
        let sample = |at, w| Sample {
            first: at,
            last: at,
            window: Some(w),
        };
        view.captured_at = Some(now);
        view.short_term = Some(window(60, reset));
        view.history[1] = vec![
            sample(now, window(60, reset)),
            sample(now - 600, window(57, reset)),
            sample(now - 1200, window(54, reset)),
        ];
        let cfg = Quota {
            five_hour_cap_percent: 70,
            ..Quota::default()
        };
        let baseline = view.forecast(cfg, now, false);
        let mut profile = vec![Slot::default(); 168];
        assert!(project(&profile, baseline, now, now, reset, 120).is_none());
        for weeks in [3, 2, 1] {
            let then = now - weeks * WEEK * HOUR;
            for j in 0..6 {
                let at = then + j * 600;
                let old = (j * 2) as u8;
                let end = then + 4000;
                record(
                    &mut profile,
                    sample(at, window(old, end)),
                    sample(at + 600, window(old + 2, end)),
                    900,
                );
            }
        }
        let scenarios = project(&profile, baseline, now, now, reset, 120).unwrap();
        assert!(scenarios.low.used_percent <= scenarios.typical.used_percent);
        assert!(scenarios.typical.used_percent <= scenarios.high.used_percent);
        assert!(matches!(
            scenarios.typical.cap_arrival,
            Arrival::BeforeReset(_)
        ));
        let plan = scenarios.plan.unwrap();
        assert!(plan.spans_reset);
        assert_eq!(plan.assessed_seconds, 3600);
        assert_eq!(plan.blocks.last().unwrap().end_unix, reset);
        assert_eq!(plan.budget_pp, 10.0);
        assert!(plan.reduction_percent > 0.0);
        assert_eq!(
            plan.blocks.iter().map(|b| b.allowed_pp).sum::<f64>(),
            plan.budget_pp
        );
    }
}
