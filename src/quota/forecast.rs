//! Conditional projections from official quota observations within one cycle.
use super::{View, Window};
use crate::config::Quota;
use serde::Serialize;

pub(super) const MAX_HISTORY_SECONDS: i64 = 24 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sample {
    pub first: i64,
    pub last: i64,
    pub window: Option<Window>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Pace {
    pub pp_per_hour: f64,
    pub observed_from: i64,
    pub observed_to: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(tag = "status", content = "at_unix", rename_all = "snake_case")]
pub enum Arrival {
    Unknown,
    Reached,
    BeforeReset(i64),
    NotBeforeReset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    Missing,
    Stale,
    ResetUnknown,
    ResetDue,
    InsufficientHistory,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Forecast {
    pub evidence: Evidence,
    pub cap_percent: u8,
    pub used_percent: Option<u8>,
    pub remaining_percent: Option<u8>,
    pub elapsed_seconds: Option<i64>,
    pub short: Option<Pace>,
    pub medium: Option<Pace>,
    pub projected_used_percent: Option<f64>,
    pub projected_remaining_percent: Option<f64>,
    pub cap_arrival: Arrival,
    pub service_arrival: Arrival,
    pub budget_pp: Option<u8>,
    pub safe_pp_per_hour: Option<f64>,
    pub demand_index: Option<f64>,
    pub reduction_percent: Option<f64>,
    pub sustained_over_pace: bool,
    pub recent_acceleration: bool,
    pub cap_reached: bool,
}

// A coalesced row gives two confirmed endpoints. Missing readings, clock
// reversals, wide gaps, reset changes and corrections end the usable run.
fn paces(
    history: &[Sample],
    window: Window,
    captured: i64,
    max_gap: i64,
    lookbacks: [i64; 2],
) -> [Option<Pace>; 2] {
    let (Some(used), Some(reset), Some(duration)) = (
        window.used_percent,
        window.resets_at,
        window.window_duration_mins,
    ) else {
        return [None; 2];
    };
    let mut rates = [None; 2];
    let cycle_start = reset.saturating_sub(duration * 60);
    let mut newer_at = captured;
    let mut newer_used = used;
    for sample in history {
        let Some(w) = sample.window else { break };
        let Some(value) = w.used_percent else { break };
        if w.resets_at != Some(reset)
            || sample.first > sample.last
            || sample.last > newer_at
            || newer_at - sample.last > max_gap
            || value > newer_used
            || (sample.last == newer_at && value != newer_used)
        {
            break;
        }
        // An older coalesced row may hide outages between its two endpoints.
        let linked = sample.last - sample.first <= max_gap;
        let endpoints = [Some(sample.last), linked.then_some(sample.first)];
        for (rate, lookback) in rates.iter_mut().zip(lookbacks) {
            for at in endpoints.into_iter().flatten() {
                let span = captured - at;
                if at >= cycle_start && (lookback / 3..=lookback).contains(&span) {
                    *rate = Some(Pace {
                        pp_per_hour: f64::from(used - value) * 3600.0 / span as f64,
                        observed_from: at,
                        observed_to: captured,
                    });
                }
            }
        }
        if !linked {
            break;
        }
        newer_at = sample.first;
        newer_used = value;
    }
    rates
}

pub(super) fn evaluate(view: &View, cfg: Quota, now: i64, weekly: bool) -> Forecast {
    let (window, history, cap, lookbacks) = if weekly {
        (
            view.weekly,
            &view.history[0],
            cfg.weekly_cap_percent,
            [6 * 3600, MAX_HISTORY_SECONDS],
        )
    } else {
        (
            view.short_term,
            &view.history[1],
            cfg.five_hour_cap_percent,
            [1800, 3 * 3600],
        )
    };
    let used = window.and_then(|w| w.used_percent);
    let mut out = Forecast {
        evidence: Evidence::Missing,
        cap_percent: cap,
        used_percent: used,
        remaining_percent: used.map(|v| 100 - v),
        elapsed_seconds: None,
        short: None,
        medium: None,
        projected_used_percent: None,
        projected_remaining_percent: None,
        cap_arrival: Arrival::Unknown,
        service_arrival: Arrival::Unknown,
        budget_pp: None,
        safe_pp_per_hour: None,
        demand_index: None,
        reduction_percent: None,
        sustained_over_pace: false,
        recent_acceleration: false,
        cap_reached: false,
    };
    let (Some(captured), Some(window), Some(used)) = (view.captured_at, window, used) else {
        return out;
    };
    let max_age = 3 * cfg.refresh_interval_seconds as i64;
    if view.issue.is_some() || captured > now || now - captured >= max_age {
        out.evidence = Evidence::Stale;
        return out;
    }
    out.cap_reached = used >= cap;
    if out.cap_reached {
        out.cap_arrival = Arrival::Reached;
    }
    if used == 100 {
        out.service_arrival = Arrival::Reached;
    }
    let Some(reset) = window.resets_at else {
        out.evidence = Evidence::ResetUnknown;
        return out;
    };
    let length = window.window_duration_mins.unwrap_or(0) * 60;
    let start = reset.saturating_sub(length);
    if length <= 0 || start > captured {
        out.evidence = Evidence::ResetUnknown;
        return out;
    }
    if now >= reset {
        out.evidence = Evidence::ResetDue;
        out.cap_reached = false;
        out.cap_arrival = Arrival::Unknown;
        out.service_arrival = Arrival::Unknown;
        return out;
    }
    out.elapsed_seconds = Some(now - start);
    let budget = cap.saturating_sub(used);
    out.budget_pp = Some(budget);
    let safe = f64::from(budget) * 3600.0 / (reset - now) as f64;
    out.safe_pp_per_hour = Some(safe);
    [out.short, out.medium] = paces(history, window, captured, max_age, lookbacks);
    let Some(rate) = out.medium.or(out.short).map(|p| p.pp_per_hour) else {
        out.evidence = Evidence::InsufficientHistory;
        return out;
    };
    out.evidence = Evidence::Ready;
    // Anchor at the last official reading. Never silently drop demand since that reading.
    let projected = (f64::from(used) + rate * (reset - captured) as f64 / 3600.0).min(100.0);
    out.projected_used_percent = Some(projected);
    out.projected_remaining_percent = Some(100.0 - projected);
    let arrival = |limit| {
        if used >= limit {
            Arrival::Reached
        } else if rate > 0.0 {
            let seconds = f64::from(limit - used) * 3600.0 / rate;
            if seconds < (reset - captured) as f64 {
                Arrival::BeforeReset((captured + seconds.ceil() as i64).min(reset - 1))
            } else {
                Arrival::NotBeforeReset
            }
        } else {
            Arrival::NotBeforeReset
        }
    };
    out.cap_arrival = arrival(cap);
    out.service_arrival = arrival(100);
    // Reserve estimated demand since the reading when comparing against today's budget.
    let comparison_safe = f64::from(budget) * 3600.0 / (reset - captured) as f64;
    out.demand_index = (comparison_safe > 0.0).then(|| 100.0 * rate / comparison_safe);
    out.reduction_percent = (rate > 0.0).then(|| 100.0 * (1.0 - comparison_safe / rate).max(0.0));
    out.sustained_over_pace = out.short.zip(out.medium).is_some_and(|(s, m)| {
        s.observed_from > m.observed_from
            && s.pp_per_hour > comparison_safe
            && m.pp_per_hour > comparison_safe
    });
    out.recent_acceleration = out.short.zip(out.medium).is_some_and(|(s, m)| {
        s.observed_from > m.observed_from
            && s.pp_per_hour >= 2.0 * m.pp_per_hour
            && s.pp_per_hour - m.pp_per_hour >= 1.0
    });
    out
}
