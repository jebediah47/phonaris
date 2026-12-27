use crate::theme::{
    Theme::{self, *},
    artwork,
};
use gpui::{
    Div, FontWeight, ObjectFit, Pixels, Point, StyledImage, div, point, prelude::*, px, rgb,
};

mod marquee;
mod metadata;
pub use marquee::{Marquee, MarqueeLine, MarqueeMotion};
pub use metadata::MetadataSize;

pub fn time(ms: Option<u64>) -> String {
    ms.map(|n| format!("{:02}:{:02}", n / 60000, n / 1000 % 60))
        .unwrap_or_else(|| "--:--".into())
}

pub fn scale(theme: Theme, width: f32, duration: Option<u64>, progress: Option<f32>) -> Div {
    let vintage = theme == Vintage;
    let digital = theme == Millennium;
    let mut ruler = div()
        .relative()
        .h(px(if vintage { 86. } else { 40. }))
        .w_full();
    if vintage {
        ruler = ruler.child(
            artwork!("dial")
                .absolute()
                .size_full()
                .object_fit(ObjectFit::Fill),
        );
    }
    let offset = if vintage { 28. } else { 0. };
    let minutes = duration.unwrap_or(360000) as f32 / 60000.;
    let interval = (minutes / (width / 52.).floor()).ceil().max(1.);
    let ticks = if vintage {
        (minutes * 20. / interval).ceil() as usize
    } else if digital {
        60
    } else {
        90
    };
    let step = if vintage {
        width * interval / (minutes * 20.)
    } else {
        width / ticks as f32
    };
    for i in 0..=ticks {
        let x = i as f32 * step;
        if x > width || (digital && i == ticks) {
            break;
        }
        let major = i % if vintage { 20 } else { 15 } == 0;
        let h = if digital {
            11.
        } else if major {
            25.
        } else if i % 5 == 0 {
            15.
        } else {
            8.
        };
        let color = if vintage {
            0x553018
        } else if digital {
            if progress.is_some_and(|p| x < width * p) {
                0xa4dbf9
            } else {
                0x304550
            }
        } else if progress.is_some_and(|p| x <= width * p) {
            0xe8edeb
        } else {
            0x707774
        };
        ruler = ruler.child(
            div()
                .absolute()
                .left(px(offset + x))
                .top(px(if vintage { 73. - h } else { 20. - h / 2. }))
                .h(px(h))
                .w(px(if digital {
                    step - 2.
                } else if major {
                    2.
                } else {
                    1.2
                }))
                .bg(rgb(color)),
        );
        if vintage && major {
            let minute = interval * i as f32 / 20.;
            ruler = ruler.child(
                div()
                    .absolute()
                    .left(px(offset + x - 23.))
                    .top(px(10.))
                    .w(px(46.))
                    .text_center()
                    .font_family("Barlow Condensed")
                    .text_size(px(14.))
                    .text_color(rgb(0x482913))
                    .child(time(duration.map(|_| (minute * 60000.).round() as u64))),
            );
        }
    }
    if let Some(p) = progress.filter(|_| !digital) {
        ruler = ruler.child(
            div()
                .absolute()
                .top(px(if vintage { 33. } else { 0. }))
                .left(px(offset + width * p - 1.5))
                .w(px(3.))
                .h(px(40.))
                .bg(rgb(theme.style().active))
                .when(vintage, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(-3.))
                            .size(px(9.))
                            .rounded_full()
                            .bg(rgb(0xae300f)),
                    )
                }),
        );
    }
    ruler
}

pub fn clock(value: &str, unit: f32) -> Div {
    if value.len() != 5 {
        return div()
            .font_family("M PLUS 1 Code")
            .text_2xl()
            .child(value.to_owned());
    }
    div()
        .flex()
        .gap(px(12. * unit))
        .mt_2()
        .children(value.chars().map(|ch| {
            if ch == ':' {
                return div()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(16. * unit))
                    .children((0..2).map(|_| div().size(px(7. * unit)).bg(rgb(0xa4dbf9))));
            }
            let mask = ch
                .to_digit(10)
                .map(|n| [63, 6, 91, 79, 102, 109, 125, 7, 127, 111][n as usize])
                .unwrap_or(64);
            div()
                .relative()
                .w(px(35. * unit))
                .h(px(58. * unit))
                .children(
                    [
                        (4., 0.),
                        (30., 4.),
                        (30., 31.),
                        (4., 54.),
                        (0., 31.),
                        (0., 4.),
                        (4., 27.),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (x, y))| {
                        let horizontal = matches!(i, 0 | 3 | 6);
                        div()
                            .absolute()
                            .left(px(x * unit))
                            .top(px(y * unit))
                            .w(px(if horizontal { 26. } else { 5. } * unit))
                            .h(px(if horizontal { 5. } else { 23. } * unit))
                            .rounded_sm()
                            .bg(rgb(if mask & (1 << i) > 0 {
                                0xa4dbf9
                            } else {
                                0x192a34
                            }))
                    }),
                )
        }))
}

// Each byte represents one column of the 5 × 7 title display, with the least significant bit at the top.
fn glyph(ch: char) -> Option<[u8; 5]> {
    if ch == '…' {
        return Some([64, 0, 64, 0, 64]);
    }
    let index = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 -.".find(ch.to_ascii_uppercase())?;
    Some(
        [
            [126, 9, 9, 9, 126],
            [127, 73, 73, 73, 54],
            [62, 65, 65, 65, 34],
            [127, 65, 65, 65, 62],
            [127, 73, 73, 73, 65],
            [127, 9, 9, 9, 1],
            [62, 65, 73, 73, 122],
            [127, 8, 8, 8, 127],
            [65, 65, 127, 65, 65],
            [32, 64, 64, 64, 63],
            [127, 8, 20, 34, 65],
            [127, 64, 64, 64, 64],
            [127, 2, 12, 2, 127],
            [127, 4, 8, 16, 127],
            [62, 65, 65, 65, 62],
            [127, 9, 9, 9, 6],
            [62, 65, 81, 33, 94],
            [127, 9, 25, 41, 70],
            [70, 73, 73, 73, 49],
            [1, 1, 127, 1, 1],
            [63, 64, 64, 64, 63],
            [31, 32, 64, 32, 31],
            [127, 32, 24, 32, 127],
            [99, 20, 8, 20, 99],
            [3, 4, 120, 4, 3],
            [97, 81, 73, 69, 67],
            [62, 81, 73, 69, 62],
            [0, 66, 127, 64, 0],
            [98, 81, 73, 73, 70],
            [34, 65, 73, 73, 54],
            [24, 20, 18, 127, 16],
            [39, 69, 69, 69, 57],
            [62, 73, 73, 73, 50],
            [1, 113, 9, 5, 3],
            [54, 73, 73, 73, 54],
            [38, 73, 73, 73, 62],
            [0; 5],
            [8; 5],
            [0, 0, 64, 0, 0],
        ][index],
    )
}
pub fn display_title(theme: Theme, title: &str, available: f32, unit: f32) -> Div {
    let base = div()
        .font_family(theme.style().title)
        .truncate()
        .line_height(px(40. * unit));
    if theme == Millennium && title.is_ascii() && title.chars().all(|c| glyph(c).is_some()) {
        let limit = (available / (24. * unit)) as usize;
        let mut text = title.to_ascii_uppercase();
        if text.len() > limit {
            text.truncate(limit.saturating_sub(1));
            text.push('…');
        }
        return dot_matrix_title(&text, unit);
    }
    base.text_size(px(match theme {
        Contemporary => 32.,
        Vintage => 34.,
        Millennium => 23. * unit,
    }))
    .font_weight(if theme == Vintage {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::MEDIUM
    })
    .child(title.to_owned())
}

fn dot_matrix_title(title: &str, unit: f32) -> Div {
    div().relative().h(px(40. * unit)).children(
        title
            .chars()
            .filter_map(glyph)
            .enumerate()
            .flat_map(|(i, cols)| {
                display_dots(cols, unit).map(move |dot| {
                    div()
                        .absolute()
                        .left(px(i as f32 * 24. * unit) + dot.x)
                        .top(dot.y)
                        .size(px(3.6 * unit))
                        .bg(rgb(0xc1e8ff))
                })
            }),
    )
}

fn display_dots(columns: [u8; 5], unit: f32) -> impl Iterator<Item = Point<Pixels>> {
    columns
        .into_iter()
        .enumerate()
        .flat_map(move |(column, bits)| {
            (0..7)
                .filter(move |row| bits & (1 << row) != 0)
                .map(move |row| {
                    point(
                        px(column as f32 * 4. * unit),
                        px((6. + row as f32 * 4.) * unit),
                    )
                })
        })
}
