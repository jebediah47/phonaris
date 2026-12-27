use super::{Marquee, MarqueeLine, MarqueeMotion};
use crate::{Context, Player, Theme};
use gpui::{Div, FontWeight, div, font, prelude::*, px, rgb};
use soloist::Playback;

#[derive(Clone, Copy)]
pub enum MetadataSize {
    Tv(f32),
    Desktop,
    Mini,
}

impl Player {
    pub fn playback_title(
        &self,
        state: &Playback,
        title: &str,
        layout: MetadataSize,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.theme;
        let style = theme.style();
        let (family, size, height, weight, dots) = match (theme, layout) {
            (Theme::Millennium, MetadataSize::Tv(scale)) => {
                let unit = 3.55 * scale;
                (
                    style.title,
                    23. * unit,
                    40. * unit,
                    FontWeight::MEDIUM,
                    Some(unit),
                )
            }
            (Theme::Millennium, MetadataSize::Desktop) => {
                (style.title, 23., 40., FontWeight::MEDIUM, Some(1.))
            }
            (Theme::Vintage, MetadataSize::Tv(scale)) => {
                let size = 135. * scale;
                (style.title, size, size * 1.35, FontWeight::SEMIBOLD, None)
            }
            (_, MetadataSize::Tv(scale)) => {
                let size = 124. * scale;
                (style.title, size, size * 1.35, FontWeight::NORMAL, None)
            }
            (Theme::Vintage, MetadataSize::Desktop) => {
                (style.title, 34., 40., FontWeight::SEMIBOLD, None)
            }
            (_, MetadataSize::Desktop) => (style.title, 32., 40., FontWeight::MEDIUM, None),
            (_, MetadataSize::Mini) => (
                style.body,
                if theme == Theme::Millennium { 17. } else { 16. },
                22.,
                FontWeight::SEMIBOLD,
                None,
            ),
        };
        if self.message.is_some() {
            return div()
                .w_full()
                .min_w_0()
                .h(px(height))
                .font_family(family)
                .font_weight(weight)
                .text_size(px(size))
                .line_height(px(height))
                .truncate()
                .child(title.to_owned());
        }
        let mut face = font(family);
        face.weight = weight;
        let mut line = MarqueeLine::new(
            title,
            face,
            px(size),
            px(height),
            rgb(if dots.is_some() { 0xc1e8ff } else { style.text }).into(),
            self.metadata_motion(),
        );
        line.dot_unit = dots;
        Marquee::view(
            &self.title_scroll,
            line,
            state.track.uri().map(|uri| uri.as_str()),
            cx,
        )
    }

    pub fn playback_subtitle(
        &self,
        state: &Playback,
        layout: MetadataSize,
        cx: &mut Context<Self>,
    ) -> Div {
        let style = self.theme.style();
        let label = match (&state.track.artist, &state.track.album) {
            (Some(artist), Some(album)) => format!("{artist} / {album}"),
            (Some(artist), None) => artist.to_string(),
            (None, Some(album)) => album.to_string(),
            (None, None) if matches!(layout, MetadataSize::Desktop) => {
                state.status.as_str().to_owned()
            }
            (None, None) => String::new(),
        };
        let (size, height) = match layout {
            MetadataSize::Tv(scale) => {
                let size = (if self.theme == Theme::Contemporary {
                    51.
                } else {
                    38.
                } * scale)
                    .max(16.);
                (size, size * 1.35)
            }
            _ => (
                if self.theme == Theme::Millennium {
                    17.
                } else {
                    16.
                },
                24.,
            ),
        };
        let line = MarqueeLine::new(
            &label,
            font(style.body),
            px(size),
            px(height),
            rgb(style.secondary).into(),
            self.metadata_motion(),
        );
        Marquee::view(
            &self.subtitle_scroll,
            line,
            state.track.uri().map(|uri| uri.as_str()),
            cx,
        )
    }

    fn metadata_motion(&self) -> MarqueeMotion {
        if self.theme == Theme::Millennium {
            MarqueeMotion::Characters
        } else {
            MarqueeMotion::Smooth
        }
    }
}
