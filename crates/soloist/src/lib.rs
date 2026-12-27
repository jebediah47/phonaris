//! Local Spotify Soloist control. Authentication and discovery belong to Soloist.
mod domain;
mod setup;
mod socket;
use domain::PlaybackSpeed;
pub use domain::{
    AlbumName, ApiKey, ArtistName, CoverUrl, DurationMs, PlaybackStatus, PositionMs, Quality,
    SourceBitDepth, SpotifyUri, TrackTitle, Volume,
};
use serde::Deserialize;
pub use setup::Session;
use std::{io, process::Stdio, time::Duration};

use async_io::Timer;
use async_process::Command;
use futures_lite::future;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Install soloist and add it to PATH.")]
    Missing,
    #[error("Start Soloist with --ws and try again.")]
    Offline,
    #[error("Check your Spotify Connect session and try again.")]
    Rejected,
    #[error("Soloist declined the command.")]
    CommandFailed,
    #[error("Soloist took too long to respond.")]
    Timeout,
    #[error("Unexpected response from Soloist.")]
    InvalidResponse,
    #[error("Download failed. Check your connection, curl and tar, then retry.")]
    Install,
    #[error("This Soloist build expired. Download the latest version.")]
    Expired,
    #[error("Soloist could not start. Check your key and audio device.")]
    Startup,
    #[error("Stop the running Soloist receiver before changing its key.")]
    Running,
    #[error("Copy a single Soloist API key and paste it again.")]
    InvalidKey,
    #[error("Soloist could not save the key. Check your installation.")]
    Save,
    #[error("Could not run soloist ctl.")]
    Failed,
}

#[derive(Clone, Debug)]
pub enum Control {
    Previous,
    Play,
    Pause,
    Next,
    Seek(PositionMs),
    SetVolume(Volume),
    QueueItem(SpotifyUri),
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(try_from = "serde_json::Value")]
pub struct Track {
    pub title: Option<TrackTitle>,
    pub artist: Option<ArtistName>,
    pub album: Option<AlbumName>,
    pub album_uri: Option<SpotifyUri>,
    pub duration_ms: Option<DurationMs>,
    pub cover: Option<CoverUrl>,
    thumbnail: Option<CoverUrl>,
    uri: Option<SpotifyUri>,
}

impl CoverUrl {
    fn ranked(images: &serde_json::Value) -> impl Iterator<Item = (u8, Self)> + Clone + '_ {
        images.as_array().into_iter().flatten().filter_map(|image| {
            let url = Self::deserialize(&image["url"]).ok()?;
            let rank = match image["size"].as_str() {
                Some("xlarge") => 4,
                Some("large") => 3,
                Some("default") => 2,
                Some("small") => 1,
                _ => 0,
            };
            Some((rank, url))
        })
    }

    pub async fn download(&self) -> Result<Vec<u8>, Error> {
        run(
            Command::new("curl").args(["-q", "--max-filesize", "4194304", "-fsS", self.as_str()]),
            Duration::from_secs(8),
        )
        .await
    }
}

impl Track {
    pub fn uri(&self) -> Option<&SpotifyUri> {
        self.uri.as_ref()
    }

    pub fn playlist(uri: SpotifyUri, title: TrackTitle, cover: Option<CoverUrl>) -> Option<Self> {
        let item = Self {
            uri: Some(uri),
            title: Some(title),
            cover,
            ..Self::default()
        };
        item.is_playlist().then_some(item)
    }

    pub fn same_item(&self, other: &Self) -> bool {
        self.uri.is_some() && self.uri == other.uri
    }

    pub fn thumbnail(&self) -> Option<&CoverUrl> {
        self.thumbnail.as_ref().or(self.cover.as_ref())
    }

    fn is_playlist(&self) -> bool {
        self.uri
            .as_ref()
            .is_some_and(|uri| uri.starts_with("spotify:playlist:"))
    }

    pub fn play(&self) -> Option<Control> {
        self.uri.clone().map(Control::QueueItem)
    }
}

impl TryFrom<serde_json::Value> for Track {
    type Error = &'static str;

    fn try_from(item: serde_json::Value) -> Result<Self, Self::Error> {
        if !item.is_object() {
            return Err("expected a Soloist entity");
        }
        // A missing or invalid decoration affects only that field.

        let data = &item["decorations"];
        let covers = [
            &data["parent"]["entity"]["decorations"]["visual_identity"]["cover"],
            &data["visual_identity"]["cover"],
        ]
        .into_iter()
        .flat_map(CoverUrl::ranked);
        let artists = data["creators"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|creator| {
                ArtistName::deserialize(&creator["entity"]["decorations"]["identity"]["name"]).ok()
            })
            .map(ArtistName::into_inner)
            .collect::<Vec<_>>();
        Ok(Self {
            cover: covers
                .clone()
                .max_by_key(|(rank, _)| *rank)
                .map(|(_, url)| url),
            thumbnail: covers
                .filter(|(rank, _)| *rank == 1)
                .map(|(_, url)| url)
                .last(),
            title: TrackTitle::deserialize(&data["identity"]["name"]).ok(),
            artist: ArtistName::try_new(artists.join(", ")).ok(),
            album_uri: SpotifyUri::deserialize(&data["parent"]["entity"]["uri"])
                .ok()
                .filter(|uri| uri.starts_with("spotify:album:")),
            album: AlbumName::deserialize(
                &data["parent"]["entity"]["decorations"]["identity"]["name"],
            )
            .ok(),
            duration_ms: DurationMs::deserialize(&data["playback"]["duration_ms"]).ok(),
            uri: SpotifyUri::deserialize(&item["uri"]).ok(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playback {
    pub active_device: Option<String>,
    pub status: PlaybackStatus,
    pub track: Track,
    pub playlist: Option<Track>,
    pub album_context: Option<SpotifyUri>,
    pub quality: Quality,
    pub source_bit_depth: Option<SourceBitDepth>,
    pub position_ms: Option<PositionMs>,
    position_at: std::time::Instant,
    speed: PlaybackSpeed,
    pub volume: Option<Volume>,
    pub queue: Vec<Track>,
    pub index: usize,
}

impl Playback {
    pub fn elapsed_ms(&self) -> Option<PositionMs> {
        let position = self
            .position_ms?
            .advance(self.position_at.elapsed().as_secs_f64() * 1000., self.speed);
        Some(match self.track.duration_ms {
            Some(duration) => PositionMs::new(position.into_inner().min(duration.into_inner())),
            None => position,
        })
    }

    pub fn tracks(&self) -> impl Iterator<Item = &Track> {
        let (before, after) = self.queue.split_at(self.index);
        before.iter().chain([&self.track]).chain(after)
    }
}

async fn run(command: &mut Command, timeout: Duration) -> Result<Vec<u8>, Error> {
    let output = command
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    future::or(
        async {
            let result = output.await.map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => Error::Missing,
                _ => Error::Failed,
            })?;
            match result.status.code() {
                Some(0) => Ok(result.stdout),
                Some(2) => Err(Error::Offline),
                Some(3) => Err(Error::Rejected),
                _ => Err(Error::Failed),
            }
        },
        async {
            Timer::after(timeout).await;
            Err(Error::Timeout)
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;

    fn parse_snapshot(bytes: &[u8]) -> Result<Playback, Error> {
        serde_json::from_slice::<socket::Snapshot>(bytes)
            .map(socket::Snapshot::playback)
            .map_err(|_| Error::InvalidResponse)
    }

    #[test]
    fn reads_item_instead_of_context() {
        let snapshot =
            br#"{"status":"playing","item":{"decorations":{"identity":{"name":"Orbit"}}},
            "context":{"decorations":{"identity":{"name":"Playlist"}}}}"#;
        assert_eq!(
            parse_snapshot(snapshot)
                .expect("snapshot")
                .track
                .title
                .as_ref()
                .map(|name| name.as_str()),
            Some("Orbit")
        );
    }

    #[test]
    fn reads_metadata_and_orders_queue_around_current_item() {
        let mut state = parse_snapshot(
            br#"{"status":"paused","volume":65,"position":{"position_ms":1200},
            "item":{"decorations":{"identity":{"name":"Orbit"},"playback":{"duration_ms":9000},
            "parent":{"entity":{"decorations":{"identity":{"name":"Sky"}}}},
            "creators":[{"entity":{"decorations":{"identity":{"name":"A"}}}}]}}}"#,
        )
        .expect("now");
        let queue: socket::Queue = serde_json::from_slice(
            br#"{"previous":[{"item":{"decorations":{"identity":{"name":"B"}}}},{"item":{}}],
            "upcoming":[{"item":{"decorations":{"identity":{"name":"C"}}}}]}"#,
        )
        .expect("queue");
        queue.apply(&mut state);
        assert_eq!(state.index, 2);
        assert_eq!(
            state
                .tracks()
                .map(|t| t.title.as_ref().map(|name| name.as_str()))
                .collect::<Vec<_>>(),
            [None, Some("B"), Some("Orbit"), Some("C")]
        );
        assert_eq!(
            state.track.album.as_ref().map(|name| name.as_str()),
            Some("Sky")
        );
        assert_eq!(
            state.track.artist.as_ref().map(|name| name.as_str()),
            Some("A")
        );
        assert_eq!(
            (
                state.position_ms.map(PositionMs::into_inner),
                state.track.duration_ms.map(DurationMs::into_inner),
                state.volume.map(Volume::into_inner)
            ),
            (Some(1200), Some(9000), Some(65))
        );
    }

    #[test]
    fn idle_may_have_no_item() {
        assert_eq!(
            parse_snapshot(br#"{"status":"idle"}"#)
                .expect("idle")
                .track
                .title,
            None
        );
    }

    #[test]
    fn rejects_missing_status_and_malformed_output() {
        for input in ["{}", "not JSON"] {
            assert!(matches!(
                parse_snapshot(input.as_bytes()),
                Err(Error::InvalidResponse)
            ));
        }
    }

    #[test]
    fn handles_process_failures() {
        let invoke = |cmd: &mut Command| block_on(run(cmd, Duration::from_secs(2)));
        assert!(matches!(
            invoke(&mut Command::new("/nonexistent/soloist")),
            Err(Error::Missing)
        ));
        assert!(matches!(
            invoke(Command::new("sh").args(["-c", "exit 2"])),
            Err(Error::Offline)
        ));
        assert!(matches!(
            invoke(Command::new("sh").args(["-c", "exit 3"])),
            Err(Error::Rejected)
        ));
    }

    #[test]
    fn stops_waiting_for_a_stalled_process() {
        let result = block_on(run(
            Command::new("sleep").arg("10"),
            Duration::from_millis(50),
        ));
        assert!(matches!(result, Err(Error::Timeout)));
    }
}
