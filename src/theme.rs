use gpui::ParentElement;
use gpui::{App, Div, FontWeight, Img, ObjectFit, Styled, StyledImage, div, px, rgb};
use std::borrow::Cow;

pub(crate) fn render_image(data: &[u8]) -> gpui::RenderImage {
    let (width, rest) = data.split_first_chunk::<4>().expect("artwork width");
    let (height, pixels) = rest.split_first_chunk::<4>().expect("artwork height");
    let buffer = image::RgbaImage::from_raw(
        u32::from_le_bytes(*width),
        u32::from_le_bytes(*height),
        pixels.to_vec(),
    )
    .expect("invalid artwork dimensions");
    gpui::RenderImage::new([image::Frame::new(buffer)])
}

macro_rules! artwork {
    ($($part:expr),+) => {{
        static IMAGE: std::sync::LazyLock<std::sync::Arc<gpui::RenderImage>> =
            std::sync::LazyLock::new(|| {
                let data = include_bytes!(concat!(env!("OUT_DIR"), "/", $($part,)+ ".bgra"));
                std::sync::Arc::new($crate::theme::render_image(data))
            });
        gpui::img(IMAGE.clone())
    }}
}
pub(crate) use artwork;

pub fn load_fonts(cx: &App) {
    macro_rules! fonts {
        ($($name:literal),+) => {vec![$(Cow::Borrowed(&include_bytes!(concat!("../assets/fonts/", $name, ".ttf"))[..])),+]};
    }
    if let Err(error) = cx.text_system().add_fonts(fonts!(
        "manrope",
        "saira",
        "fraunces",
        "archivo",
        "archivonarrow",
        "barlowcondensed",
        "michroma",
        "mplus1code"
    )) {
        eprintln!("Could not load Phonaris fonts: {error}");
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Theme {
    #[default]
    Contemporary,
    Vintage,
    Millennium,
}
use Theme::*;

pub struct Style {
    pub surface: u32,
    pub text: u32,
    pub active: u32,
    pub secondary: u32,
    pub title: &'static str,
    pub body: &'static str,
    pub controls: &'static str,
    pub clock: &'static str,
}

impl Theme {
    pub const ALL: [Self; 3] = [Contemporary, Vintage, Millennium];
    pub fn name(self) -> &'static str {
        match self {
            Contemporary => "Contemporary",
            Vintage => "Vintage",
            Millennium => "Millennium",
        }
    }
    pub fn style(self) -> Style {
        match self {
            Contemporary => Style {
                surface: 0x151918,
                text: 0xf5f7f5,
                active: 0x96d9bd,
                secondary: 0xb7c0bd,
                title: "Manrope",
                body: "Manrope",
                controls: "Manrope",
                clock: "Saira",
            },
            Vintage => Style {
                surface: 0xefe9dc,
                text: 0x241f19,
                active: 0xae300f,
                secondary: 0x403931,
                title: "Fraunces",
                body: "Archivo",
                controls: "Archivo Narrow",
                clock: "Barlow Condensed",
            },
            Millennium => Style {
                surface: 0x0b141b,
                text: 0xe1f2fe,
                active: 0xa4dbf9,
                secondary: 0xb5cbd8,
                title: "Michroma",
                body: "Michroma",
                controls: "Michroma",
                clock: "M PLUS 1 Code",
            },
        }
    }
    pub fn label(self, label: &str) -> Div {
        div()
            .font_family(self.style().controls)
            .font_weight(if self == Millennium {
                FontWeight::NORMAL
            } else {
                FontWeight::SEMIBOLD
            })
            .text_size(gpui::px(match self {
                Contemporary => 14.,
                Vintage => 13.,
                Millennium => 12.,
            }))
            .line_height(gpui::px(20.))
            .child(if self == Contemporary {
                label.to_owned()
            } else {
                label.to_uppercase()
            })
    }
    pub fn base(self) -> Div {
        let s = self.style();
        div()
            .bg(rgb(s.surface))
            .text_color(rgb(s.text))
            .font_family(s.body)
    }

    fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|t| t.name() == value.trim())
            .unwrap_or_default()
    }
    pub fn load() -> Self {
        Self::parse(&crate::preferences::read("theme"))
    }
    pub fn save(self) -> std::io::Result<()> {
        crate::preferences::write("theme", self.name())
    }
}

macro_rules! themed_art {
    ($($name:ident),+) => {impl Theme {
        $(pub fn $name(self)->Img {
            match self {
                Contemporary=>artwork!("contemporary-", stringify!($name)),
                Vintage=>artwork!("vintage-", stringify!($name)),
                Millennium=>artwork!("millennium-", stringify!($name)),
            }
        })+
    }}
}
themed_art!(logo, mark, previous, pause, next, play);

#[test]
fn theme_names_round_trip_and_unknown_values_use_contemporary() {
    for theme in Theme::ALL {
        assert_eq!(Theme::parse(theme.name()), theme);
    }
    assert_eq!(Theme::parse(""), Theme::Contemporary);
    assert_eq!(Theme::parse("unknown"), Theme::Contemporary);
}

#[test]
fn prebuilt_artwork_matches_gpui_svg_rendering() {
    use std::sync::Arc;
    let renderer = gpui::SvgRenderer::new(Arc::new(()));
    macro_rules! compare {
        ($name:literal, $color:literal, $alpha:literal) => {{
            let ready = render_image(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/",
                $name,
                ".bgra"
            )));
            let svg = renderer
                .render_single_frame(include_bytes!(concat!("../assets/", $name, ".svg")), 1.)
                .expect("reference SVG");
            assert_eq!(ready.size(0), svg.size(0));
            let actual = ready.as_bytes(0).expect("prebuilt pixels");
            let expected = svg.as_bytes(0).expect("GPUI pixels");
            assert_eq!(actual.len(), expected.len());
            for (i, (&a, &b)) in actual.iter().zip(expected).enumerate() {
                let tolerance = if i % 4 == 3 { $alpha } else { $color };
                assert!(
                    a.abs_diff(b) <= tolerance,
                    "{} byte {i}: expected {b}, got {a}",
                    $name
                );
            }
        }};
    }
    compare!("contemporary-logo", 0, 0);
    compare!("vintage-key", 0, 0);

    // resvg 0.51 and GPUI's 0.49 differ on Gaussian shadows. Bound RGB and alpha separately.
    compare!("dial", 2, 0);
    compare!("millennium-key", 2, 0);
    compare!("vintage-pressed", 8, 1);
}

macro_rules! photo {
    ($name:literal) => {{
        static IMAGE: std::sync::LazyLock<std::sync::Arc<gpui::Image>> =
            std::sync::LazyLock::new(|| {
                std::sync::Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Jpeg,
                    include_bytes!(concat!("../assets/", $name, ".jpg")).to_vec(),
                ))
            });
        gpui::img(IMAGE.clone())
    }};
}
pub(crate) use photo;

impl Theme {
    pub fn liked_indicator(self) -> Img {
        match self {
            Contemporary => artwork!("contemporary-liked"),
            Vintage => artwork!("vintage-liked"),
            Millennium => artwork!("millennium-liked"),
        }
    }

    pub fn liked_songs(self) -> Img {
        match self {
            Contemporary => photo!("contemporary-liked-songs"),
            Vintage => photo!("vintage-liked-songs"),
            Millennium => photo!("millennium-liked-songs"),
        }
        .aspect_ratio(342. / 314.)
    }

    pub fn liked_songs_cover(self, side: f32) -> Img {
        // The shelf artwork includes a record sleeve or jewel case around the square cover.
        let (left, top, cover) = if self == Millennium {
            (50., 22., 580.)
        } else {
            (10., 20., 584.)
        };
        let scale = side / cover;
        self.liked_songs()
            .absolute()
            .left(px(-left * scale))
            .top(px(-top * scale))
            .w(px(684. * scale))
            .h(px(628. * scale))
            .object_fit(ObjectFit::Fill)
    }

    pub fn preview(self) -> Img {
        match self {
            Contemporary => photo!("modern-preview"),
            Vintage => photo!("vintage-preview"),
            Millennium => photo!("millennium-preview"),
        }
    }
    pub fn year(self) -> &'static str {
        match self {
            Contemporary => "2026",
            Vintage => "1976",
            Millennium => "2001",
        }
    }
}

impl Theme {
    pub fn panel(self) -> Img {
        match self {
            Contemporary => photo!("contemporary"),
            Vintage => photo!("vintage"),
            Millennium => photo!("millennium"),
        }
    }
    pub fn welcome(self) -> Img {
        match self {
            Contemporary => photo!("welcome"),
            Vintage => photo!("vintage-welcome"),
            Millennium => photo!("millennium-welcome"),
        }
    }
    pub fn key_icon(self) -> Img {
        match self {
            Contemporary => artwork!("contemporary-key-icon"),
            Vintage => artwork!("vintage-key-icon"),
            Millennium => artwork!("millennium-key-icon"),
        }
    }
    pub fn divider(self) -> u32 {
        match self {
            Contemporary => 0x414946,
            Vintage => 0x9d8f7e,
            Millennium => 0x354854,
        }
    }
    pub fn selection(self) -> u32 {
        match self {
            Contemporary => 0x24352e,
            Vintage => 0xffdc96,
            Millennium => 0x1b3444,
        }
    }
}
