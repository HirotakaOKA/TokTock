//! Keep ordinary paints in Ratatui. Between them the animator owns just the logo.
use super::wordmark::Mark;
use crate::tui::state::{App, Page};
use ratatui::{
    Frame, Terminal,
    backend::Backend,
    buffer::{Buffer, CellDiffOption},
    layout::Rect,
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(in crate::tui) struct Motion {
    page: Option<Page>,
    pending: bool,
    active: Option<Run>,
}

struct Run {
    screen: Rect,
    mark: Mark,
    start: Instant,
    next: Instant,
    interval: Duration,
    repeat: bool,
    rest: Buffer,
    front: Buffer,
    back: Buffer,
}

impl Motion {
    pub fn deadline(&self) -> Option<Instant> {
        self.active.as_ref().map(|run| run.next)
    }

    pub fn sync(&mut self, frame: &mut Frame, app: &App, mark: Option<Mark>, now: Instant) {
        let options = app.cfg.ui.logo_animation;
        let entered = self.page != Some(app.page);
        if entered {
            self.pending = self.page.is_some() || options.on_start;
            self.page = Some(app.page);
        }
        let screen = frame.area();
        let mark = mark.filter(|_| app.focused);
        if let Some(run) = &self.active {
            if !entered && run.screen == screen && mark.is_some_and(|m| m.area == run.mark.area) {
                // A scan or quota tick can arrive mid-pulse. Leave this patch to its owner.
                for pos in run.mark.area.positions() {
                    frame.buffer_mut()[pos].set_diff_option(CellDiffOption::Skip);
                }
                return;
            }
            // An interruption can leave the physical screen ahead of the last full
            // Ratatui buffer. Repair even cells whose static values would compare equal.
            for pos in run.mark.area.intersection(screen).positions() {
                frame.buffer_mut()[pos].set_diff_option(CellDiffOption::AlwaysUpdate);
            }
            self.active = None;
        }
        let Some(mark) = mark else { return };
        if !self.pending {
            return;
        }
        // Only an opted-in loop may restart after focus or layout restoration.
        self.pending = options.r#loop;
        let mut rest = Buffer::empty(mark.area);
        for pos in mark.area.positions() {
            rest[pos].clone_from(&frame.buffer_mut()[pos]);
            rest[pos].set_diff_option(CellDiffOption::None);
        }
        let interval = Duration::from_nanos(1_000_000_000 / u64::from(options.fps));
        self.active = Some(Run {
            screen,
            mark,
            start: now,
            next: now + interval,
            interval,
            repeat: options.r#loop,
            front: rest.clone(),
            back: rest.clone(),
            rest,
        });
    }

    /// True requests layout after an unreported resize. This path never polls data.
    pub fn tick<B: Backend>(
        &mut self,
        terminal: &mut Terminal<B>,
        now: Instant,
    ) -> Result<bool, B::Error> {
        let Some(run) = self.active.as_mut().filter(|r| now >= r.next) else {
            return Ok(false);
        };
        if terminal.size()? != run.screen.as_size() {
            return Ok(true);
        }
        let elapsed = now.duration_since(run.start);
        let length = run.mark.length();
        let done = !run.repeat && elapsed >= length;
        run.back.clone_from(&run.rest);
        if !done {
            let phase = Duration::from_nanos((elapsed.as_nanos() % length.as_nanos()) as u64);
            run.mark.paint(&mut run.back, phase);
        }
        let mut changes = run.front.diff_iter(&run.back).peekable();
        if changes.peek().is_some() {
            let backend = terminal.backend_mut();
            backend.draw(changes)?;
            backend.flush()?;
        }
        if done {
            self.active = None;
        } else {
            std::mem::swap(&mut run.front, &mut run.back);
            // Absolute deadlines drop late frames instead of queuing catch-up work.
            let partial = elapsed.as_nanos() % run.interval.as_nanos();
            run.next = now + run.interval - Duration::from_nanos(partial as u64);
            if !run.repeat {
                run.next = run.next.min(run.start + length);
            }
        }
        Ok(false)
    }
}
