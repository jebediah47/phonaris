//! Local Spotify Soloist control. Authentication and discovery belong to Soloist.
mod setup;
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

#[derive(Clone, Copy, Debug)]
pub enum Control {
    Previous,
    Play,
    Pause,
    Next,
    Seek(u64),
    QueueItem(usize),
}

#[derive(Debug, PartialEq)]
pub struct Track {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    uri: Option<String>,
}

impl Track {
    pub fn can_play(&self) -> bool {
        self.uri.is_some()
    }

    fn parse(item: &serde_json::Value) -> Self {
        let data = &item["decorations"];
        let name = |entity: &serde_json::Value| {
            entity
                .pointer("/decorations/identity/name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from)
        };
        let artists = data["creators"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|creator| name(&creator["entity"]))
            .collect::<Vec<_>>();
        Self {
            title: name(item),
            artist: (!artists.is_empty()).then(|| artists.join(", ")),
            album: name(&data["parent"]["entity"]),
            duration_ms: data["playback"]["duration_ms"].as_u64().filter(|v| *v > 0),
            uri: item["uri"]
                .as_str()
                .filter(|uri| uri.starts_with("spotify:"))
                .map(String::from),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Playback {
    pub status: String,
    pub track: Track,
    pub position_ms: Option<u64>,
    pub volume: Option<u64>,
    pub queue: Vec<Track>,
    pub index: usize,
}

impl Playback {
    fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let json: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| Error::InvalidResponse)?;
        let status = json["status"].as_str().ok_or(Error::InvalidResponse)?;
        Ok(Self {
            status: status.into(),
            track: Track::parse(&json["item"]),
            position_ms: json["position"]["position_ms"].as_u64(),
            volume: json["volume"].as_u64(),
            queue: Vec::new(),
            index: 0,
        })
    }

    fn set_queue(&mut self, bytes: &[u8]) {
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            return;
        };
        let entries = |key: &str| {
            json[key]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| Track::parse(&entry["item"]))
        };
        self.queue = entries("previous").rev().collect();
        self.index = self.queue.len();
        self.queue.extend(entries("upcoming"));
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

    #[test]
    fn reads_item_instead_of_context() {
        let snapshot =
            br#"{"status":"playing","item":{"decorations":{"identity":{"name":"Orbit"}}},
            "context":{"decorations":{"identity":{"name":"Playlist"}}}}"#;
        assert_eq!(
            Playback::parse(snapshot)
                .expect("snapshot")
                .track
                .title
                .as_deref(),
            Some("Orbit")
        );
    }

    #[test]
    fn reads_metadata_and_orders_queue_around_current_item() {
        let mut state = Playback::parse(
            br#"{"status":"paused","volume":65,"position":{"position_ms":1200},
            "item":{"decorations":{"identity":{"name":"Orbit"},"playback":{"duration_ms":9000},
            "parent":{"entity":{"decorations":{"identity":{"name":"Sky"}}}},
            "creators":[{"entity":{"decorations":{"identity":{"name":"A"}}}}]}}}"#,
        )
        .expect("now");
        state.set_queue(
            br#"{"previous":[{"item":{"decorations":{"identity":{"name":"B"}}}},{"item":{}}],
            "upcoming":[{"item":{"decorations":{"identity":{"name":"C"}}}}]}"#,
        );
        assert_eq!(state.index, 2);
        assert_eq!(
            state
                .tracks()
                .map(|t| t.title.as_deref())
                .collect::<Vec<_>>(),
            [None, Some("B"), Some("Orbit"), Some("C")]
        );
        assert_eq!(state.track.album.as_deref(), Some("Sky"));
        assert_eq!(state.track.artist.as_deref(), Some("A"));
        assert_eq!(
            (state.position_ms, state.track.duration_ms, state.volume),
            (Some(1200), Some(9000), Some(65))
        );
    }

    #[test]
    fn idle_may_have_no_item() {
        assert_eq!(
            Playback::parse(br#"{"status":"idle"}"#)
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
                Playback::parse(input.as_bytes()),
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
