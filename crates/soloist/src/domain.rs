use nutype::nutype;
use serde::{Deserialize, Serialize};

#[nutype(
    validate(less_or_equal = 100),
    derive(Clone, Copy, Debug, Display, PartialEq, Serialize, Deserialize)
)]
pub struct Volume(u8);

#[nutype(
    validate(greater = 0),
    derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)
)]
pub struct DurationMs(u64);

#[nutype(derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize))]
pub struct PositionMs(u64);

#[nutype(derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize))]
pub(crate) struct TimestampMs(u64);

#[nutype(
    const_fn,
    validate(finite, greater_or_equal = 0.0),
    derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)
)]
pub(crate) struct PlaybackSpeed(f64);

impl PlaybackSpeed {
    pub(crate) const STOPPED: Self = Self::constant(0.);
    pub(crate) const NORMAL: Self = Self::constant(1.);

    const fn constant(value: f64) -> Self {
        match Self::try_new(value) {
            Ok(speed) => speed,
            Err(_) => panic!("invalid playback speed constant"),
        }
    }
}

impl PositionMs {
    pub(crate) fn advance(self, elapsed_ms: f64, speed: PlaybackSpeed) -> Self {
        let delta = (elapsed_ms * speed.into_inner()) as u64;
        Self::new(self.into_inner().saturating_add(delta))
    }
}

#[nutype(
    sanitize(trim),
    validate(not_empty),
    derive(Clone, Debug, Display, Deref, PartialEq, Serialize, Deserialize)
)]
pub struct TrackTitle(String);

#[nutype(
    sanitize(trim),
    validate(not_empty),
    derive(Clone, Debug, Display, Deref, PartialEq, Serialize, Deserialize)
)]
pub struct ArtistName(String);

#[nutype(
    sanitize(trim),
    validate(not_empty),
    derive(Clone, Debug, Display, Deref, PartialEq, Serialize, Deserialize)
)]
pub struct AlbumName(String);

fn is_spotify_uri(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("spotify:") else {
        return false;
    };
    let Some((kind, id)) = rest.split_once(':') else {
        return false;
    };
    !kind.is_empty()
        && kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        && !id.is_empty()
        && !id.contains([':', '/', '?', '#'])
        && !id.contains(char::is_whitespace)
        && !id.contains(char::is_control)
}

#[nutype(
    validate(predicate = is_spotify_uri),
    derive(Clone, Debug, PartialEq, Deserialize, Serialize, Deref)
)]
pub struct SpotifyUri(String);

// Keys travel only from the clipboard to the setup process's stdin.
#[nutype(
    sanitize(trim),
    validate(not_empty, predicate = |s: &str| !s.contains(char::is_whitespace) && !s.contains(char::is_control)),
    derive(Deref)
)]
pub struct ApiKey(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStatus {
    Idle,
    Playing,
    Paused,
    Buffering,
}

impl PlaybackStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Buffering => "buffering",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Low,
    Normal,
    High,
    VeryHigh,
    Lossless,
    #[default]
    #[serde(other)]
    Unknown,
}

#[nutype(
    validate(greater = 0),
    derive(Clone, Copy, Debug, Display, PartialEq, Deserialize)
)]
pub struct SourceBitDepth(u8);

fn is_spotify_cover(url: &str) -> bool {
    let id = url
        .strip_prefix("https://i.scdn.co/image/")
        .or_else(|| url.strip_prefix("https://image-cdn-ak.spotifycdn.com/image/"))
        .or_else(|| url.strip_prefix("https://image-cdn-fa.spotifycdn.com/image/"))
        .or_else(|| url.strip_prefix("https://mosaic.scdn.co/640/"))
        .or_else(|| url.strip_prefix("https://mosaic.scdn.co/300/"));
    id.is_some_and(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric()))
}

#[nutype(validate(predicate = is_spotify_cover), derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Deref))]
pub struct CoverUrl(String);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_str, to_string};

    #[test]
    fn wire_values_are_transparent_and_checked() {
        assert!(from_str::<DurationMs>("0").is_err());
        assert!(from_str::<Volume>("101").is_err());
        assert!(from_str::<AlbumName>(r#""   ""#).is_err());
        assert!(from_str::<ArtistName>(r#""""#).is_err());
        let title: TrackTitle = from_str(r#"" Orbit ""#).expect("title");
        assert_eq!(to_string(&title).expect("json"), r#""Orbit""#);
        assert_eq!(to_string(&PositionMs::new(0)).expect("json"), "0");
        for speed in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.] {
            assert!(PlaybackSpeed::try_new(speed).is_err());
        }
    }

    #[test]
    fn rejects_malformed_spotify_uris() {
        for uri in [
            "https://example.org",
            "spotify:",
            "spotify:track",
            "spotify::id",
            "spotify:track:",
            "spotify:track:a b",
            "spotify:track:a:b",
        ] {
            assert!(SpotifyUri::try_new(uri).is_err());
        }
        let uri = SpotifyUri::try_new("spotify:episode:demo").expect("episode");
        assert_eq!(to_string(&uri).expect("json"), r#""spotify:episode:demo""#);
    }

    #[test]
    fn positions_scale_with_speed_and_saturate() {
        let speed = PlaybackSpeed::try_new(1.5).expect("speed");
        let position = PositionMs::new(100);
        assert_eq!(position.advance(200., speed), PositionMs::new(400));
        assert_eq!(position.advance(200., PlaybackSpeed::STOPPED), position);
        assert_eq!(position.advance(f64::MAX, speed), PositionMs::new(u64::MAX));
    }
}
