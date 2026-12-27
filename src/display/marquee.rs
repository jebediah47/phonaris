use super::{display_title, dot_matrix_title, glyph};
use crate::{Context, Duration, Player, Theme, Window};
use gpui::{Div, FontWeight, Pixels, TextRun, div, font, prelude::*, px};
use soloist::{Playback, SpotifyUri};
use std::{borrow::Cow, time::Instant};
use unicode_segmentation::UnicodeSegmentation;

const START_HOLD_MS: u128 = 2_000;
const STEP_MS: u128 = 300;
const END_HOLD_MS: u128 = 3_000;

enum Layout {
    Dots(usize),
    Text { width: Pixels, stops: Vec<Pixels> },
}

pub struct TitleScroll {
    pub visible: bool,
    title: String,
    track: Option<SpotifyUri>,
    available: f32,
    unit: f32,
    layout: Layout,
    started: Instant,
    task: Option<gpui::Task<()>>,
}

impl TitleScroll {
    fn new(
        title: &str,
        track: Option<&SpotifyUri>,
        available: f32,
        unit: f32,
        window: &Window,
    ) -> Self {
        let layout = if title.is_ascii() && title.chars().all(|ch| glyph(ch).is_some()) {
            Layout::Dots(((available / (24. * unit)) as usize).max(1))
        } else {
            let mut font = font(Theme::Millennium.style().title);
            font.weight = FontWeight::MEDIUM;
            let line = window.text_system().shape_line(
                title.to_owned().into(),
                px(23. * unit),
                &[TextRun {
                    len: title.len(),
                    font,
                    ..Default::default()
                }],
                None,
            );
            let glyphs = line
                .runs
                .iter()
                .flat_map(|run| run.glyphs.iter())
                .map(|glyph| (glyph.index, glyph.position.x));
            let stops = text_stops(title, glyphs, line.width() - px(available));
            Layout::Text {
                width: line.width(),
                stops,
            }
        };
        Self {
            visible: false,
            title: title.to_owned(),
            track: track.cloned(),
            available,
            unit,
            layout,
            started: Instant::now(),
            task: None,
        }
    }

    fn final_step(&self) -> usize {
        match &self.layout {
            Layout::Dots(cells) => self.title.len().saturating_sub(*cells),
            Layout::Text { stops, .. } => stops.len() - 1,
        }
    }

    fn view(&self, step: usize) -> Div {
        let unit = self.unit;
        div()
            .relative()
            .w(px(self.available))
            .h(px(40. * unit))
            .overflow_hidden()
            .child(match &self.layout {
                Layout::Dots(cells) => dot_matrix_title(
                    &self.title[step..(step + cells).min(self.title.len())],
                    unit,
                ),
                Layout::Text { width, stops } => div()
                    .absolute()
                    .left(-stops[step])
                    .top_0()
                    .w(*width)
                    .whitespace_nowrap()
                    .font_family(Theme::Millennium.style().title)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(23. * unit))
                    .line_height(px(40. * unit))
                    .child(self.title.clone()),
            })
    }
}

fn text_stops(
    title: &str,
    glyphs: impl Iterator<Item = (usize, Pixels)>,
    overflow: Pixels,
) -> Vec<Pixels> {
    let mut stops = vec![px(0.)];
    if overflow <= px(0.) {
        return stops;
    }
    let boundaries: Vec<_> = title
        .grapheme_indices(true)
        .map(|(index, _)| index)
        .collect();
    let mut positions = vec![None; boundaries.len()];
    for (index, x) in glyphs {
        let grapheme = boundaries.partition_point(|start| *start <= index);
        if let Some(position) = grapheme.checked_sub(1).and_then(|i| positions.get_mut(i)) {
            *position = Some(position.map_or(x, |previous: Pixels| previous.min(x)));
        }
    }
    stops.extend(positions.into_iter().flatten().filter(|x| *x > px(0.)));
    stops.sort_unstable_by(|a, b| f32::from(*a).total_cmp(&f32::from(*b)));
    stops.dedup();
    if let Some(end) = stops.iter().position(|x| *x >= overflow) {
        stops.truncate(end + 1);
    } else {
        stops.push(overflow);
    }
    stops
}

fn frame(elapsed: Duration, final_step: usize) -> (usize, Option<Duration>) {
    if final_step == 0 {
        return (0, None);
    }
    let end = START_HOLD_MS + STEP_MS * (final_step - 1) as u128;
    let cycle = end + END_HOLD_MS;
    let now = elapsed.as_millis() % cycle;
    let (step, next) = if now < START_HOLD_MS {
        (0, START_HOLD_MS)
    } else if now >= end {
        (final_step, cycle)
    } else {
        let offset = (now - START_HOLD_MS) / STEP_MS + 1;
        (offset as usize, START_HOLD_MS + offset * STEP_MS)
    };
    (step, Some(Duration::from_millis((next - now) as u64)))
}

impl Player {
    pub fn playback_title(
        &self,
        playback: &Playback,
        title: &str,
        available: f32,
        unit: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if self.theme != Theme::Millennium || self.message.is_some() || self.queue_focus.is_some() {
            return display_title(self.theme, title, available, unit);
        }
        let available = available.max(1.);
        let track = playback.track.uri();
        let title = if title.contains(['\n', '\r']) {
            Cow::Owned(title.replace(['\n', '\r'], " "))
        } else {
            Cow::Borrowed(title)
        };
        let mut scroll = self.title_scroll.borrow_mut();
        if scroll.as_ref().is_some_and(|scroll| {
            scroll.title != title
                || scroll.track.as_ref() != track
                || scroll.available != available
                || scroll.unit != unit
        }) {
            *scroll = None;
        }
        let scroll =
            scroll.get_or_insert_with(|| TitleScroll::new(&title, track, available, unit, window));
        scroll.visible = self.window_visible;
        let (step, wait) = frame(scroll.started.elapsed(), scroll.final_step());
        if scroll.visible
            && scroll.task.is_none()
            && let Some(wait) = wait
        {
            scroll.task = Some(cx.spawn(async move |owner, cx| {
                cx.background_executor().timer(wait).await;
                let _ = owner.update(cx, |p, cx| {
                    if let Some(scroll) = p.title_scroll.get_mut() {
                        scroll.task = None;
                        if p.window_visible {
                            cx.notify();
                        }
                    }
                });
            }));
        }
        scroll.view(step)
    }
}

#[test]
fn the_title_steps_through_holds_and_restarts() {
    for (millis, expected) in [
        (0, 0),
        (1999, 0),
        (2000, 1),
        (2299, 1),
        (2300, 2),
        (2600, 3),
        (5599, 3),
        (5600, 0),
    ] {
        assert_eq!(frame(Duration::from_millis(millis), 3).0, expected);
    }
    assert_eq!(frame(Duration::from_secs(8), 0), (0, None));
}

#[test]
fn shaped_titles_step_at_visual_grapheme_boundaries() {
    let glyphs = [(4, px(0.)), (2, px(11.)), (0, px(21.))];
    assert_eq!(
        text_stops("אבג", glyphs.into_iter(), px(18.)),
        [px(0.), px(11.), px(21.)]
    );
    let glyphs = [(0, px(0.)), (1, px(6.)), (3, px(12.)), (4, px(24.))];
    assert_eq!(
        text_stops("a\u{301}bc", glyphs.into_iter(), px(14.)),
        [px(0.), px(12.), px(24.)]
    );
}
