//! Official Codex quota windows. These are independent of local token accounting.
mod account;
mod adaptive;
mod client;
mod forecast;
mod protocol;
mod store;
mod worker;

use crate::config::Quota;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use account::AccountView;
pub use adaptive::Adaptive;
pub use forecast::{Arrival, ChartPoint, DemandChart, Evidence, Forecast};
pub use worker::{Monitor, Verifier, query};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Issue {
    Disabled,
    Missing,
    Start,
    Init,
    SignedOut,
    Provider,
    Identity,
    Changed,
    Unsupported,
    Incompatible,
    Protocol,
    Unavailable,
    Network,
    Timeout,
    Closed,
    Busy,
    Storage,
}

type Result<T> = std::result::Result<T, Issue>;

impl Issue {
    fn message(self) -> &'static str {
        match self {
            Self::Disabled => "Off. Enable Codex limits in Settings to connect.",
            Self::Missing => "Install Codex CLI and add it to PATH.",
            Self::Start => "Cannot start Codex CLI. Check the installation.",
            Self::Init => "Cannot initialize Codex App Server. Check the CLI version.",
            Self::SignedOut => "Sign in with codex login, then refresh.",
            Self::Provider => "Limits require the built-in OpenAI provider and a ChatGPT login.",
            Self::Identity => "Cannot verify the active Codex user and workspace.",
            Self::Changed => "Codex sign-in changed. Checking again.",
            Self::Unsupported => {
                "Put a current official Codex CLI with workspace support first on PATH."
            }
            Self::Incompatible => {
                "Update the official Codex app or put a CLI with workspace support first on PATH."
            }
            Self::Protocol => "Unexpected reply from Codex. Check the CLI version.",
            Self::Unavailable => "Codex did not provide limits for this account.",
            Self::Network => "Cannot read Codex limits. Check the connection.",
            Self::Timeout => "Codex timed out. Check the connection.",
            Self::Closed => "Codex App Server stopped. Check the installation.",
            Self::Busy => "Another quota read is in progress.",
            Self::Storage => "Cannot access the local quota database. Check the data folder.",
        }
    }

    fn is_error(self) -> bool {
        matches!(
            self,
            Self::Start
                | Self::Init
                | Self::Protocol
                | Self::Network
                | Self::Timeout
                | Self::Closed
                | Self::Storage
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub used_percent: Option<u8>,
    pub window_duration_mins: Option<i64>,
    pub resets_at: Option<i64>,
}

impl Window {
    fn kind(&self) -> &'static str {
        match self.window_duration_mins {
            Some(10080) => "weekly",
            Some(300) => "short_term",
            _ => "unknown",
        }
    }

    pub fn remaining_seconds(self, now: i64) -> Option<i64> {
        self.resets_at.map(|reset| reset.saturating_sub(now).max(0))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Available,
    Stale,
    Unavailable,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub weekly: Option<Window>,
    pub short_term: Option<Window>,
    pub captured_at: Option<i64>,
    pub ordinary_allowed: Option<bool>,
    pub reached: Option<&'static str>,
    pub fetching: bool,
    pub account: AccountView,
    issue: Option<Issue>,
    history: [Vec<forecast::Sample>; 2],
    profiles: [Vec<adaptive::Slot>; 2],
}

impl View {
    #[cfg(test)]
    pub(crate) fn network_error() -> Self {
        Self::missing(Issue::Network)
    }

    fn missing(issue: Issue) -> Self {
        Self {
            issue: Some(issue),
            account: AccountView::missing(issue),
            ..Self::default()
        }
    }

    pub fn message(&self) -> Option<&'static str> {
        self.issue.map(Issue::message)
    }

    pub fn status(&self, settings: Quota, now: i64) -> Status {
        let mut windows = [self.weekly, self.short_term].into_iter().flatten();
        if !windows.clone().any(|w| w.used_percent.is_some()) {
            return if self.issue.is_some_and(Issue::is_error) {
                Status::Error
            } else {
                Status::Unavailable
            };
        }
        let max_age = 3 * settings.refresh_interval_seconds as i64;
        if self.issue.is_some()
            || self
                .captured_at
                .is_none_or(|t| t > now || now.saturating_sub(t) >= max_age)
            || windows.any(|w| w.resets_at.is_some_and(|reset| reset <= now))
        {
            Status::Stale
        } else {
            Status::Available
        }
    }

    pub fn forecast(&self, settings: Quota, now: i64, weekly: bool) -> Forecast {
        forecast::evaluate(self, settings, now, weekly)
    }

    pub fn demand_chart(
        &self,
        settings: Quota,
        now: i64,
        weekly: bool,
        lookback: i64,
        horizon: i64,
    ) -> DemandChart {
        forecast::chart(self, settings, now, weekly, lookback, horizon, None)
    }

    pub(crate) fn cycle_chart(
        &self,
        cfg: Quota,
        now: i64,
        weekly: bool,
    ) -> (DemandChart, Option<(i64, i64)>) {
        let window = if weekly { self.weekly } else { self.short_term };
        let duration = if weekly { 7 * 86400 } else { 5 * 3600 };
        let cycle = window.and_then(|w| {
            let end = w.resets_at?;
            let start = end.checked_sub(duration)?;
            (w.window_duration_mins == Some(duration / 60)
                && start <= self.captured_at?
                && now < end
                && jiff::Timestamp::from_second(start).is_ok()
                && jiff::Timestamp::from_second(end).is_ok())
            .then_some((start, end))
        });
        let chart = forecast::chart(
            self,
            cfg,
            now,
            weekly,
            i64::from(cfg.demand_lookback_minutes) * 60,
            duration, // The full cycle always covers the remaining time to reset.
            cycle.map(|c| c.0),
        );
        (chart, cycle)
    }

    pub fn adaptive(&self, settings: Quota, now: i64, weekly: bool) -> Option<Adaptive> {
        if !settings.adaptive_forecast {
            return None;
        }
        let i = usize::from(!weekly);
        let window = if weekly { self.weekly } else { self.short_term }?;
        adaptive::project(
            &self.profiles[i],
            self.forecast(settings, now, weekly),
            now,
            self.captured_at?,
            window.resets_at?,
            settings.plan_minutes,
        )
    }

    pub fn json(&self, settings: Quota, now: Timestamp) -> Value {
        let utc = |v: Option<i64>| v.and_then(|s| Timestamp::from_second(s).ok());
        let window = |w: Option<Window>| {
            let w = w.unwrap_or_default();
            json!({
                "used_percent": w.used_percent,
                "remaining_percent": w.used_percent.map(|v| 100 - v),
                "resets_at": utc(w.resets_at),
                "remaining_seconds": w.remaining_seconds(now.as_second()),
            })
        };
        let status = self.status(settings, now.as_second());
        json!({
            "status": status, "captured_at": utc(self.captured_at),
            "as_of_utc": now, "weekly": window(self.weekly), "short_term": window(self.short_term),
            "ordinary_usage_allowed": self.ordinary_allowed, "rate_limit_reached_type": self.reached,
            "forecast": {
                "source": "codex_app_server",
                "adaptive_enabled": settings.adaptive_forecast,
                "adaptive_weekly": self.adaptive(settings, now.as_second(), true),
                "adaptive_short_term": self.adaptive(settings, now.as_second(), false),
                "weekly": self.forecast(settings, now.as_second(), true),
                "short_term": self.forecast(settings, now.as_second(), false),
            },
            "message": self.message(), "stale":status == Status::Stale,
        })
    }
}

#[cfg(test)]
mod tests;
