use super::*;
use gpui::{Div, PathBuilder, StyleRefinement, canvas, point};
use soloist::{DurationMs, PositionMs};
use std::{cell::Cell, rc::Rc, time::Instant};

const FRAME: Duration = Duration::from_nanos(1_000_000_000_u64.div_ceil(15));

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Layout {
    Ring,
    #[default]
    Ruler,
    Strip,
}

#[derive(Default)]
pub struct Progress {
    pub visible: bool,
    pub center: Rc<Cell<gpui::Point<gpui::Pixels>>>,
    layout: Layout,
    theme: Theme,
    width: f32,
    duration: Option<u64>,
    fraction: Option<f32>,
    last: Option<Instant>,
    scheduled: bool,
    position_changed: bool,
}

impl Player {
    pub fn refresh_progress(&self, cx: &mut Context<Self>) {
        if self.window_visible
            && let Screen::Player(state) = &self.screen
        {
            let owner = cx.weak_entity();
            self.bar.update(cx, |bar, cx| {
                if bar.visible {
                    bar.sample(state, owner, cx);
                }
            });
        }
    }

    pub fn progress_view(
        &self,
        state: &Playback,
        layout: Layout,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let owner = cx.weak_entity();
        let theme = self.theme;
        self.bar.update(cx, |bar, cx| {
            bar.visible = true;
            if (bar.layout, bar.theme, bar.width) != (layout, theme, width) {
                bar.layout = layout;
                bar.theme = theme;
                bar.width = width;
                cx.notify();
            }
            if self.window_visible {
                bar.sample(state, owner, cx);
            }
        });
        let height = match layout {
            Layout::Ring => width,
            Layout::Ruler if theme == Theme::Vintage => 86.,
            Layout::Strip if theme == Theme::Vintage => 52.,
            _ => 40.,
        };
        div().w_full().h(px(height)).child(
            self.bar
                .clone()
                .cached(StyleRefinement::default().size_full()),
        )
    }
}

fn remaining(last: Option<Instant>, now: Instant) -> Duration {
    last.map_or(Duration::ZERO, |start| {
        FRAME.saturating_sub(now.duration_since(start))
    })
}

impl Progress {
    fn sample(
        &mut self,
        state: &Playback,
        owner: gpui::WeakEntity<Player>,
        cx: &mut Context<Self>,
    ) {
        if self.scheduled {
            return;
        }
        let now = Instant::now();
        let mut wait = remaining(self.last, now);
        if wait.is_zero() {
            let duration = state.track.duration_ms.map(DurationMs::into_inner);
            let fraction = state
                .elapsed_ms()
                .map(PositionMs::into_inner)
                .zip(duration)
                .map(|(a, b)| a as f32 / b as f32);
            if (duration, fraction) != (self.duration, self.fraction) {
                self.duration = duration;
                self.fraction = fraction;
                self.position_changed = true;
                self.last = Some(now);
                cx.notify();
            }
            if state.status != PlaybackStatus::Playing || fraction.is_none_or(|p| p >= 1.) {
                return;
            }
            wait = FRAME;
        }
        // Coalesce broadcasts, seeks and ordinary playback into a single pending frame.
        self.scheduled = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = owner.update(cx, |p, cx| {
                let _ = this.update(cx, |bar, _| bar.scheduled = false);
                p.refresh_progress(cx);
            });
        })
        .detach();
    }
}

impl Render for Progress {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Layout and pointer repaints must not push the next position change back.
        if std::mem::take(&mut self.position_changed) {
            self.last = Some(Instant::now());
        }
        match self.layout {
            Layout::Ring => self.ring(),
            Layout::Ruler => display::scale(self.theme, self.width, self.duration, self.fraction),
            Layout::Strip => self.strip(),
        }
    }
}

impl Progress {
    fn ring(&self) -> Div {
        let side = self.width;
        let progress = self.fraction.unwrap_or_default();
        let painted = self.center.clone();
        let ring = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let center = bounds.center();
                painted.set(center);
                for (start, end, color) in [
                    (0, progress * 120.0, 0x96d9bd),
                    ((progress * 120.).floor() as i32 + 1, 120., 0x65716e),
                ] {
                    let mut path = PathBuilder::stroke(px(1.3));
                    for i in start..=end as i32 {
                        let angle = (120. + i as f32 * 2.5).to_radians();
                        let at = |r: f32| {
                            center + point(px(angle.cos() * r * side), px(angle.sin() * r * side))
                        };
                        path.move_to(at(0.49));
                        path.line_to(at(if i % 10 == 0 { 0.46 } else { 0.48 }));
                    }
                    if let Ok(p) = path.build() {
                        window.paint_path(p, rgb(color))
                    }
                }
                let a = (120. + 300. * progress).to_radians();
                let mut path = PathBuilder::stroke(px(3.));
                path.move_to(center + point(px(a.cos() * side * 0.43), px(a.sin() * side * 0.43)));
                path.line_to(
                    center + point(px(a.cos() * side * 0.495), px(a.sin() * side * 0.495)),
                );
                if let Ok(p) = path.build() {
                    window.paint_path(p, rgb(0x96d9bd))
                }
            },
        )
        .size_full()
        .absolute();

        div().size_full().relative().child(ring)
    }

    fn strip(&self) -> Div {
        let vintage = self.theme == Theme::Vintage;
        let digital = self.theme == Theme::Millennium;
        let count = (self.width / 6.).clamp(10., 90.) as usize;
        let step = self.width / count as f32;
        let center = self.center.clone();
        let mut strip = div().size_full().relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, _, _| center.set(bounds.center()),
            )
            .absolute()
            .size_full(),
        );
        if vintage {
            strip = strip.child(
                theme::artwork!("dial")
                    .absolute()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Fill),
            );
        }
        for i in 0..count {
            let on = self.fraction.is_some_and(|p| (i as f32) < p * count as f32);
            let h = if digital {
                10.
            } else if i % 10 == 0 {
                22.
            } else if i % 5 == 0 {
                14.
            } else {
                7.
            };
            let color = if vintage {
                0x523319
            } else if on {
                self.theme.style().active
            } else {
                0x485a60
            };
            strip = strip.child(
                div()
                    .absolute()
                    .left(px(step * i as f32))
                    .top(px(if vintage { 44. - h } else { 20. - h / 2. }))
                    .w(px(if digital { step - 1.5 } else { 1.5 }))
                    .h(px(h))
                    .bg(rgb(color)),
            );
        }
        if !digital && let Some(part) = self.fraction {
            strip = strip.child(
                div()
                    .absolute()
                    .left(px(part * self.width))
                    .top(px(4.))
                    .h(px(if vintage { 42. } else { 32. }))
                    .w(px(2.))
                    .bg(rgb(self.theme.style().active)),
            );
        }
        strip
    }
}

#[test]
fn rapid_updates_share_a_single_frame_deadline() {
    let start = Instant::now();
    assert!(15 * FRAME >= Duration::from_secs(1));
    for elapsed in [
        Duration::ZERO,
        Duration::from_millis(12),
        Duration::from_millis(66),
    ] {
        assert_eq!(elapsed + remaining(Some(start), start + elapsed), FRAME);
    }
    assert!(remaining(Some(start), start + FRAME).is_zero());
    assert!(remaining(None, start).is_zero());

    let mut last = None;
    let mut frames = 0;
    for ms in 0..1000 {
        let now = start + Duration::from_millis(ms);
        if remaining(last, now).is_zero() {
            frames += 1;
            last = Some(now);
        }
    }
    assert_eq!(frames, 15);
}
