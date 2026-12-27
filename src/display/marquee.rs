use super::{display_dots, glyph};
use gpui::{
    App, Bounds, Context, Div, Entity, Font, Hsla, Pixels, ShapedLine, SharedString,
    StyleRefinement, TextAlign, TextRun, Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;

const START_HOLD_MS: u128 = 2_000;
const STEP_MS: u128 = 150;
const END_HOLD_MS: u128 = 3_000;

#[derive(Clone, Copy, PartialEq)]
pub enum MarqueeMotion {
    Smooth,
    Characters,
}

#[derive(Clone, PartialEq)]
pub struct MarqueeLine {
    text: SharedString,
    font: Font,
    size: Pixels,
    height: Pixels,
    color: Hsla,
    motion: MarqueeMotion,
    pub dot_unit: Option<f32>,
}

impl MarqueeLine {
    pub fn new(
        text: &str,
        font: Font,
        size: Pixels,
        height: Pixels,
        color: Hsla,
        motion: MarqueeMotion,
    ) -> Self {
        Self {
            text: if text.contains(['\n', '\r']) {
                text.replace(['\n', '\r'], " ").into()
            } else {
                text.to_owned().into()
            },
            font,
            size,
            height,
            color,
            motion,
            dot_unit: None,
        }
    }
}

enum Glyphs {
    Dots {
        unit: f32,
        columns: Vec<[u8; 5]>,
        visible: usize,
    },
    Text(Box<ShapedLine>),
}

enum Travel {
    Still,
    Smooth {
        distance: Pixels,
        pixels_per_second: f32,
    },
    Steps(Vec<Pixels>),
}

struct Layout {
    width: Pixels,
    glyphs: Glyphs,
    travel: Travel,
    started: Instant,
    timer: Option<gpui::Task<()>>,
}

impl Layout {
    fn new(line: &MarqueeLine, width: Pixels, window: &Window) -> Self {
        let (glyphs, travel) = if let Some(unit) = line.dot_unit
            && line.text.is_ascii()
            && let Some(columns) = line.text.chars().map(glyph).collect::<Option<Vec<_>>>()
        {
            let cell = px(24. * unit);
            let visible = ((width / cell) as usize).max(1);
            let steps = columns.len().saturating_sub(visible);
            (
                Glyphs::Dots {
                    unit,
                    columns,
                    visible,
                },
                if steps > 0 && line.motion == MarqueeMotion::Characters {
                    Travel::Steps((0..=steps).map(|step| cell * step as f32).collect())
                } else {
                    Travel::new(line, cell * steps as f32)
                },
            )
        } else {
            let shaped = window.text_system().shape_line(
                line.text.clone(),
                line.size,
                &[TextRun {
                    len: line.text.len(),
                    font: line.font.clone(),
                    color: line.color,
                    ..Default::default()
                }],
                None,
            );
            let overflow = shaped.width() - width;
            let travel = if overflow > px(0.) && line.motion == MarqueeMotion::Characters {
                let glyphs = shaped
                    .runs
                    .iter()
                    .flat_map(|run| run.glyphs.iter())
                    .map(|glyph| (glyph.index, glyph.position.x));
                Travel::Steps(text_stops(&line.text, glyphs, shaped.width(), overflow))
            } else {
                Travel::new(line, overflow)
            };
            (Glyphs::Text(Box::new(shaped)), travel)
        };
        Self {
            width,
            glyphs,
            travel,
            started: Instant::now(),
            timer: None,
        }
    }
}

impl Travel {
    fn new(line: &MarqueeLine, overflow: Pixels) -> Self {
        if line.motion == MarqueeMotion::Smooth && overflow > px(0.) {
            Self::Smooth {
                distance: overflow,
                pixels_per_second: (f32::from(line.size) * 2.).max(1.),
            }
        } else {
            Self::Still
        }
    }

    fn frame(&self, elapsed: Duration) -> (Pixels, Option<Duration>) {
        match self {
            Self::Still => (px(0.), None),
            Self::Steps(stops) => {
                let (step, wait) = step_frame(elapsed, stops.len() - 1);
                (stops[step], wait)
            }
            Self::Smooth {
                distance,
                pixels_per_second,
            } => {
                let opening = START_HOLD_MS as f64 / 1000.;
                let ending = END_HOLD_MS as f64 / 1000.;
                let travel = f64::from(f32::from(*distance) / *pixels_per_second);
                let end = opening + travel;
                let back = end + ending;
                let cycle = back + travel;
                let time = elapsed.as_secs_f64() % cycle;
                if time < opening {
                    (px(0.), Some(Duration::from_secs_f64(opening - time)))
                } else if time < end {
                    (
                        px((time - opening) as f32 * *pixels_per_second),
                        Some(Duration::ZERO),
                    )
                } else if time < back {
                    (*distance, Some(Duration::from_secs_f64(back - time)))
                } else {
                    (
                        px((cycle - time) as f32 * *pixels_per_second),
                        Some(Duration::ZERO),
                    )
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Marquee {
    pub mounted: bool,
    line: Option<(MarqueeLine, Option<SharedString>)>,
    layout: Rc<RefCell<Option<Layout>>>,
}

impl Marquee {
    /// Render this line in the available width. A changed identity restarts the scroll.
    pub fn view(
        owner: &Entity<Self>,
        line: MarqueeLine,
        identity: Option<&str>,
        cx: &mut App,
    ) -> Div {
        let height = line.height;
        owner.update(cx, |marquee, cx| marquee.show(line, identity, cx));
        div()
            .w_full()
            .min_w_0()
            .h(height)
            .flex_none()
            .child(owner.clone().cached(StyleRefinement::default().size_full()))
    }

    fn show(&mut self, line: MarqueeLine, identity: Option<&str>, cx: &mut Context<Self>) {
        self.mounted = true;
        if self
            .line
            .as_ref()
            .is_some_and(|(previous, key)| previous == &line && key.as_deref() == identity)
        {
            return;
        }
        self.line = Some((line, identity.map(|id| id.to_owned().into())));
        self.layout.borrow_mut().take();
        cx.notify();
    }

    pub fn hide(&mut self) {
        self.layout.borrow_mut().take();
    }
}

impl Render for Marquee {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((line, _)) = self.line.clone() else {
            return div();
        };
        let height = line.height;
        let owner = cx.weak_entity();
        let state = self.layout.clone();
        let drawn = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                if bounds.size.width <= px(0.) {
                    return;
                }
                let mut state = state.borrow_mut();
                if state
                    .as_ref()
                    .is_some_and(|layout| layout.width != bounds.size.width)
                {
                    *state = None;
                }
                let layout =
                    state.get_or_insert_with(|| Layout::new(&line, bounds.size.width, window));
                let (offset, wait) = if window.is_visible() && !cx.reduce_motion() {
                    layout.travel.frame(layout.started.elapsed())
                } else {
                    (px(0.), None)
                };
                let origin = bounds.origin - point(offset, px(0.));
                match &layout.glyphs {
                    Glyphs::Dots {
                        unit,
                        columns,
                        visible,
                    } => {
                        let unit = *unit;
                        let cell = 24. * unit;
                        let progress = f32::from(offset) / cell;
                        let first = if line.motion == MarqueeMotion::Smooth {
                            progress.floor()
                        } else {
                            progress.round()
                        } as usize;
                        let count = if line.motion == MarqueeMotion::Smooth {
                            visible + 2
                        } else {
                            *visible
                        };
                        let dot = px(3.6 * unit);
                        for (i, glyph) in columns.iter().enumerate().skip(first).take(count) {
                            let cell_origin = origin + point(px(i as f32 * cell), px(0.));
                            for position in display_dots(*glyph, unit) {
                                window.paint_quad(fill(
                                    Bounds::new(cell_origin + position, size(dot, dot)),
                                    line.color,
                                ));
                            }
                        }
                    }
                    Glyphs::Text(shaped) => {
                        let _ =
                            shaped.paint(origin, line.height, TextAlign::Left, None, window, cx);
                    }
                }
                if let Some(wait) = wait {
                    if wait.is_zero() {
                        window.request_animation_frame();
                    } else if layout.timer.is_none() {
                        layout.timer = Some(cx.spawn(async move |cx| {
                            cx.background_executor().timer(wait).await;
                            let _ = owner.update(cx, |marquee, cx| {
                                if let Some(layout) = marquee.layout.borrow_mut().as_mut() {
                                    layout.timer = None;
                                    cx.notify();
                                }
                            });
                        }));
                    }
                }
            },
        )
        .size_full();
        div()
            .w_full()
            .min_w_0()
            .h(height)
            .flex_none()
            .overflow_hidden()
            .child(drawn)
    }
}

fn text_stops(
    title: &str,
    glyphs: impl Iterator<Item = (usize, Pixels)>,
    width: Pixels,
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
    let mut clusters = positions
        .into_iter()
        .enumerate()
        .filter_map(|(index, x)| x.map(|x| (index, x)))
        .peekable();
    let mut visual = Vec::new();
    while let Some((start, x)) = clusters.next() {
        let end = clusters
            .peek()
            .map_or(boundaries.len(), |&(index, _)| index);
        visual.push((x, end - start));
    }
    visual.sort_unstable_by(|(a, _), (b, _)| f32::from(*a).total_cmp(&f32::from(*b)));
    for (index, &(x, count)) in visual.iter().enumerate() {
        let next = visual.get(index + 1).map_or(width, |&(x, _)| x);
        // Keep one step per grapheme when shaping combines several into one glyph.
        for step in 0..count {
            let position = x + (next - x) * (step as f32 / count as f32);
            if stops.last().is_some_and(|last| position > *last) {
                stops.push(position);
                if position >= overflow {
                    return stops;
                }
            }
        }
    }
    stops.push(overflow);
    stops
}

fn step_frame(elapsed: Duration, final_step: usize) -> (usize, Option<Duration>) {
    if final_step == 0 {
        return (0, None);
    }
    let travel = STEP_MS * (final_step - 1) as u128;
    let end = START_HOLD_MS + travel;
    let back = end + END_HOLD_MS;
    let cycle = back + travel;
    let now = elapsed.as_millis() % cycle;
    let (step, next) = if now < START_HOLD_MS {
        (0, START_HOLD_MS)
    } else if now < end {
        let offset = (now - START_HOLD_MS) / STEP_MS + 1;
        (offset as usize, START_HOLD_MS + offset * STEP_MS)
    } else if now < back {
        (final_step, back)
    } else {
        let offset = (now - back) / STEP_MS + 1;
        (final_step - offset as usize, back + offset * STEP_MS)
    };
    (step, Some(Duration::from_millis((next - now) as u64)))
}

#[test]
fn the_title_steps_in_both_directions_and_holds_at_each_end() {
    for (millis, expected) in [
        (0, 0),
        (1999, 0),
        (2000, 1),
        (2149, 1),
        (2150, 2),
        (2300, 3),
        (5299, 3),
        (5300, 2),
        (5449, 2),
        (5450, 1),
        (5599, 1),
        (5600, 0),
        (7599, 0),
        (7600, 1),
    ] {
        assert_eq!(step_frame(Duration::from_millis(millis), 3).0, expected);
    }
    assert_eq!(step_frame(Duration::from_secs(8), 0), (0, None));
}

#[test]
fn smooth_motion_interpolates_in_both_directions() {
    let scroll = Travel::Smooth {
        distance: px(100.),
        pixels_per_second: 50.,
    };
    assert_eq!(scroll.frame(Duration::from_millis(1000)).0, px(0.));
    assert_eq!(
        scroll.frame(Duration::from_millis(2010)),
        (px(0.5), Some(Duration::ZERO))
    );
    assert_eq!(scroll.frame(Duration::from_millis(2500)).0, px(25.));
    assert_eq!(scroll.frame(Duration::from_millis(6000)).0, px(100.));
    assert_eq!(
        scroll.frame(Duration::from_millis(7000)),
        (px(100.), Some(Duration::ZERO))
    );
    assert_eq!(scroll.frame(Duration::from_millis(7500)).0, px(75.));
    assert_eq!(scroll.frame(Duration::from_millis(8990)).0, px(0.5));
    assert_eq!(scroll.frame(Duration::from_millis(9000)).0, px(0.));
}

#[test]
fn shaped_titles_step_at_visual_grapheme_boundaries() {
    let glyphs = [(4, px(0.)), (2, px(11.)), (0, px(21.))];
    assert_eq!(
        text_stops("אבג", glyphs.into_iter(), px(30.), px(18.)),
        [px(0.), px(11.), px(21.)]
    );
    let glyphs = [(0, px(0.)), (1, px(6.)), (3, px(12.)), (4, px(24.))];
    assert_eq!(
        text_stops("a\u{301}bc", glyphs.into_iter(), px(32.), px(14.)),
        [px(0.), px(12.), px(24.)]
    );
}

#[test]
fn shaped_ligatures_reserve_a_step_for_each_grapheme() {
    let glyphs = [(6, px(0.)), (2, px(10.)), (0, px(30.))];
    assert_eq!(
        text_stops("سلام", glyphs.into_iter(), px(40.), px(25.)),
        [px(0.), px(10.), px(20.), px(30.)]
    );
}
