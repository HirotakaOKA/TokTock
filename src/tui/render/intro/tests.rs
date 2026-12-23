use super::{HOLD, Phase, TRANSITION};
use std::time::Duration;

#[test]
fn overview_intro_holds_then_moves_once_and_reaches_its_final_layout() {
    assert!(matches!(Phase::at(Duration::ZERO), Phase::Hold));
    assert!(matches!(
        Phase::at(HOLD - Duration::from_millis(1)),
        Phase::Hold
    ));
    assert!(matches!(Phase::at(HOLD), Phase::Transition(t) if t == 0.0));
    assert!(matches!(Phase::at(HOLD + TRANSITION / 2), Phase::Transition(t) if t == 0.5));
    assert!(matches!(Phase::at(HOLD + TRANSITION), Phase::Done));
    assert!(matches!(Phase::at(Duration::from_secs(60)), Phase::Done));
}
