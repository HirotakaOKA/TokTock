//! Keep ordinary paints in Ratatui. Between them the animator owns just the logo.
use super::{intro::Phase, wordmark::Mark};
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
    intro_seen: bool,
    intro_start: Option<Instant>,
    intro_next: Option<Instant>,
}

struct Run {
    screen: Rect,
    mark: Mark,
    start: Instant,
    next: Instant,
    interval: Duration,
    length: Duration,
    period: Option<Duration>,
    jitter: f64,
    next_start: Option<Instant>,
    strength: f32,
    rest: Buffer,
    front: Buffer,
    back: Buffer,
}

impl Run {
    fn start_cycle(&mut self, start: Instant) {
        self.start = start;
        self.strength = if self.jitter == 0.0 {
            1.0
        } else {
            (1.0 - self.jitter * fastrand::f64()) as f32
        };
        self.next_start = self.period.map(|period| {
            let wait = period - self.length;
            let wait = if wait.is_zero() || self.jitter == 0.0 {
                wait
            } else {
                wait.mul_f64(1.0 + self.jitter * (2.0 * fastrand::f64() - 1.0))
            };
            start + self.length + wait
        });
    }
}

impl Motion {
    #[cfg(windows)]
    pub fn reset(&mut self) {
        *self = Self {
            intro_seen: self.intro_seen,
            ..Self::default()
        };
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.active
            .as_ref()
            .map(|run| run.next)
            .into_iter()
            .chain(self.intro_next)
            .min()
    }

    pub fn intro_phase(&mut self, app: &App, now: Instant) -> Phase {
        let options = app.cfg.ui.logo_animation;
        if !self.intro_seen && app.data.is_some() && app.page == Page::Summary {
            self.intro_seen = true;
            if app.cfg.ui.animate_logo
                && options.enabled
                && options.on_start
                && !options.reduced_motion
                && (app.focused || options.animate_unfocused)
                && crate::tui::palette::Palette::with_native_color(&app.cfg.ui, app.desktop_colors)
                    .can_animate()
            {
                self.intro_start = Some(now);
            }
        }
        if app.page != Page::Summary || (!app.focused && !options.animate_unfocused) {
            self.intro_start = None;
        }
        let Some(start) = self.intro_start else {
            self.intro_next = None;
            return Phase::Done;
        };
        let phase = Phase::at(now.saturating_duration_since(start));
        self.intro_next = match phase {
            Phase::Hold => Some(start + super::intro::HOLD),
            Phase::Transition(_) => Some(
                (now + Duration::from_nanos(1_000_000_000 / u64::from(options.fps)))
                    .min(start + super::intro::HOLD + super::intro::TRANSITION),
            ),
            Phase::Done => {
                self.intro_start = None;
                None
            }
        };
        phase
    }

    pub fn sync(&mut self, frame: &mut Frame, app: &App, mark: Option<Mark>, now: Instant) {
        let options = app.cfg.ui.logo_animation;
        let entered = self.page != Some(app.page);
        if entered {
            self.pending = self.page.is_some() || options.on_start;
            self.page = Some(app.page);
        }
        let screen = frame.area();
        let mark = mark.filter(|_| app.focused || options.animate_unfocused);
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
        let length = options
            .duration_ms
            .map_or(mark.length(), |ms| Duration::from_millis(ms.into()));
        let mut run = Run {
            screen,
            mark,
            start: now,
            next: now + interval.min(length),
            interval,
            length,
            period: options.r#loop.then(|| {
                options
                    .period_ms
                    .map_or(length, |ms| Duration::from_millis(ms.into()))
            }),
            jitter: f64::from(options.jitter_percent) / 100.0,
            next_start: None,
            strength: 1.0,
            front: rest.clone(),
            back: rest.clone(),
            rest,
        };
        run.start_cycle(now);
        self.active = Some(run);
    }

    /// True requests layout after an unreported resize. This path never polls data.
    pub fn tick<B: Backend>(
        &mut self,
        terminal: &mut Terminal<B>,
        now: Instant,
    ) -> Result<bool, B::Error> {
        if self.intro_next.is_some_and(|due| now >= due) {
            return Ok(true);
        }
        let Some(run) = self.active.as_mut().filter(|r| now >= r.next) else {
            return Ok(false);
        };
        if terminal.size()? != run.screen.as_size() {
            return Ok(true);
        }
        if let Some(start) = run.next_start.filter(|&start| now >= start) {
            let late = now - start;
            let period = run.period.unwrap();
            let start = if run.jitter == 0.0 || period == run.length {
                now - Duration::from_nanos((late.as_nanos() % period.as_nanos()) as u64)
            } else if late >= run.length {
                // After a stall, sample the cycle we can display without replaying missed draws.
                now
            } else {
                start
            };
            run.start_cycle(start);
        }
        let elapsed = now - run.start;
        let playing = elapsed < run.length;
        run.back.clone_from(&run.rest);
        if playing {
            let phase = if run.length == run.mark.length() {
                elapsed
            } else {
                let nanos = elapsed.as_nanos() * run.mark.length().as_nanos();
                Duration::from_nanos((nanos / run.length.as_nanos()) as u64)
            };
            run.mark.paint(&mut run.back, phase, run.strength);
        }
        let mut changes = run.front.diff_iter(&run.back).peekable();
        if changes.peek().is_some() {
            let backend = terminal.backend_mut();
            backend.draw(changes)?;
            backend.flush()?;
        }
        std::mem::swap(&mut run.front, &mut run.back);
        if playing {
            // Absolute deadlines drop late frames instead of queuing catch-up work.
            let partial = elapsed.as_nanos() % run.interval.as_nanos();
            let frame = now + run.interval - Duration::from_nanos(partial as u64);
            run.next = frame.min(run.start + run.length);
        } else if let Some(start) = run.next_start {
            run.next = start;
        } else {
            self.active = None;
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, tui::palette::Palette};
    use ratatui::backend::TestBackend;

    #[test]
    fn configured_cycles_keep_one_strength_and_skip_frames_between_pulses() {
        let mut cfg = Config::default();
        cfg.ui.color = "truecolor".into();
        let options = &mut cfg.ui.logo_animation;
        options.r#loop = true;
        options.duration_ms = Some(1500);
        options.period_ms = Some(5000);
        options.jitter_percent = 20;
        let palette = Palette::new(&cfg.ui);
        if !palette.can_animate() {
            return;
        }
        let mut app = App::new(cfg, false);
        let start = Instant::now();
        let length = Duration::from_millis(1500);
        let screen = Rect::new(0, 0, 84, 26);
        let mut rng = fastrand::Rng::with_seed(47);
        fastrand::seed(47);
        for compact in [true, false] {
            let mut terminal = Terminal::new(TestBackend::new(84, 26)).unwrap();
            let mut motion = Motion::default();
            let mark = Mark::new(
                Rect::new(2, 1, 80, 5),
                compact,
                palette,
                app.cfg.ui.logo_animation,
            );
            terminal
                .draw(|frame| motion.sync(frame, &app, mark, start))
                .unwrap();
            let strength = (1.0 - 0.2 * rng.f64()) as f32;
            let wait = Duration::from_millis(3500).mul_f64(1.0 + 0.2 * (2.0 * rng.f64() - 1.0));
            let next_start = start + length + wait;
            assert_eq!(motion.active.as_ref().unwrap().next_start, Some(next_start));
            for ms in [90, 340, 810, 1490, 1500] {
                motion
                    .tick(&mut terminal, start + Duration::from_millis(ms))
                    .unwrap();
                assert_eq!(motion.active.as_ref().unwrap().strength, strength);
            }
            assert_eq!(motion.deadline(), Some(next_start));
            assert_eq!(terminal.backend().buffer(), &Buffer::empty(screen));
            motion.tick(&mut terminal, next_start).unwrap();
            let run = motion.active.as_ref().unwrap();
            assert_eq!(run.start, next_start);
            assert_eq!(run.strength, (1.0 - 0.2 * rng.f64()) as f32);
            let _ = rng.f64();
        }

        app.cfg.ui.logo_animation.period_ms = None;
        for repeat in [true, false] {
            app.cfg.ui.logo_animation.r#loop = repeat;
            let mut terminal = Terminal::new(TestBackend::new(84, 26)).unwrap();
            let mut motion = Motion::default();
            let mark = Mark::new(screen, false, palette, app.cfg.ui.logo_animation).unwrap();
            terminal
                .draw(|frame| motion.sync(frame, &app, Some(mark), start))
                .unwrap();
            let run = motion.active.as_ref().unwrap();
            let strength = (1.0 - 0.2 * rng.f64()) as f32;
            assert_eq!(run.strength, strength);
            assert_eq!(run.next_start, repeat.then_some(start + length));

            let mut half_pulse = Buffer::empty(screen);
            mark.paint(&mut half_pulse, mark.length() / 2, strength);
            motion.tick(&mut terminal, start + length / 2).unwrap();
            assert_eq!(terminal.backend().buffer(), &half_pulse);
        }
    }
}
