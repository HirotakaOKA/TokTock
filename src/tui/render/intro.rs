use std::time::Duration;

pub(in crate::tui) const HOLD: Duration = Duration::from_secs(3);
pub(in crate::tui) const TRANSITION: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::tui) enum Phase {
    Hold,
    Transition(f32),
    Done,
}

impl Phase {
    pub(in crate::tui) fn at(elapsed: Duration) -> Self {
        if elapsed < HOLD {
            Self::Hold
        } else if elapsed < HOLD + TRANSITION {
            Self::Transition((elapsed - HOLD).div_duration_f32(TRANSITION))
        } else {
            Self::Done
        }
    }
}

#[cfg(test)]
mod tests;
