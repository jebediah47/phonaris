use super::{Marquee, MarqueeLine, MarqueeMotion};
use crate::{Context, Player, Theme};
use gpui::{Div, FontWeight, div, font, prelude::*, px, rgb};
use soloist::Playback;

impl Player {
    pub fn playback_title(
        &self,
        state: &Playback,
        title: &str,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.theme;
        let style = theme.style();
        let (size, height, weight, dots) = match theme {
            Theme::Millennium => {
                let unit = 3.55 * scale;
                (23. * unit, 40. * unit, FontWeight::MEDIUM, Some(unit))
            }
            Theme::Vintage => {
                let size = 135. * scale;
                (size, size * 1.35, FontWeight::SEMIBOLD, None)
            }
            Theme::Contemporary => {
                let size = 124. * scale;
                (size, size * 1.35, FontWeight::NORMAL, None)
            }
        };
        if self.message.is_some() {
            return div()
                .w_full()
                .min_w_0()
                .h(px(height))
                .font_family(style.title)
                .font_weight(weight)
                .text_size(px(size))
                .line_height(px(height))
                .truncate()
                .child(title.to_owned());
        }
        let mut face = font(style.title);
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

    pub fn playback_subtitle(&self, state: &Playback, scale: f32, cx: &mut Context<Self>) -> Div {
        let style = self.theme.style();
        let label = match (&state.track.artist, &state.track.album) {
            (Some(artist), Some(album)) => format!("{artist} / {album}"),
            (Some(artist), None) => artist.to_string(),
            (None, Some(album)) => album.to_string(),
            (None, None) => String::new(),
        };
        let size = (if self.theme == Theme::Contemporary {
            51.
        } else {
            38.
        } * scale)
            .max(16.);
        let line = MarqueeLine::new(
            &label,
            font(style.body),
            px(size),
            px(size * 1.35),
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
