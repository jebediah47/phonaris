use super::*;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Control(usize),
    Queue(usize),
    Track(usize),
}

#[derive(Default)]
pub struct Motion {
    focus: Option<Focus>,
    previous: Option<Focus>,
    changed: Option<Instant>,
    progress: f32,
    pressed: Option<(usize, Instant)>,
    depth: f32,
}

impl Motion {
    pub fn press(&mut self, id: usize) {
        self.pressed = Some((id, Instant::now()));
    }

    pub fn update(&mut self, focus: Option<Focus>, window: &Window, cx: &App) {
        let now = Instant::now();
        if self.focus != focus {
            self.previous = self.focus;
            self.focus = focus;
            self.changed = Some(now);
        }
        let animate = window.is_visible() && !cx.reduce_motion();
        self.progress = self.changed.filter(|_| animate).map_or(1., |start| {
            (now.duration_since(start).as_secs_f32() / 0.14).min(1.)
        });
        if let Some((_, start)) = self.pressed {
            let time = now.duration_since(start).as_secs_f32() / 0.1;
            if animate && time < 1. {
                self.depth = gpui::bounce(gpui::ease_in_out)(time);
            } else {
                self.pressed = None;
            }
        }
        if self.progress < 1. || self.pressed.is_some() {
            window.request_animation_frame();
        }
    }

    pub fn depth(&self, id: usize) -> f32 {
        if self.pressed.is_some_and(|(key, _)| key == id) {
            self.depth
        } else {
            0.
        }
    }

    pub fn highlight(&self, item: Focus) -> f32 {
        // Keep the new target readable even during rapid remote repeats.
        let fade = 0.4 * (1. - self.progress).powi(2);
        if self.focus == Some(item) {
            1. - fade
        } else if self.previous == Some(item) {
            fade
        } else {
            0.
        }
    }
}

#[test]
fn focus_is_immediate_and_releases_the_old_target() {
    let mut motion = Motion {
        focus: Some(Focus::Track(2)),
        previous: Some(Focus::Track(1)),
        ..Default::default()
    };
    assert!(motion.highlight(Focus::Track(2)) > motion.highlight(Focus::Track(1)));
    assert_eq!(motion.highlight(Focus::Control(2)), 0.);
    motion.progress = 1.;
    assert_eq!(motion.highlight(Focus::Track(1)), 0.);
    assert_eq!(motion.highlight(Focus::Track(2)), 1.);
}
