//! Local Spotify Soloist control. Authentication and discovery belong to Soloist.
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
    #[error("Could not run soloist ctl.")]
    Failed,
}

#[derive(Clone, Copy, Debug)]
pub enum Control {
    Previous,
    Play,
    Pause,
    Next,
}

impl Control {
    fn verb(self) -> &'static str {
        match self {
            Self::Previous => "prev",
            Self::Play => "play",
            Self::Pause => "pause",
            Self::Next => "next",
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Playback {
    pub status: String,
    pub title: Option<String>,
}

impl Playback {
    fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let json: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| Error::InvalidResponse)?;
        let status = json["status"].as_str().ok_or(Error::InvalidResponse)?;
        let title = json
            .pointer("/item/decorations/identity/name")
            .and_then(|value| value.as_str())
            .filter(|name| !name.is_empty());
        Ok(Self {
            status: status.into(),
            title: title.map(String::from),
        })
    }
}

pub async fn now() -> Result<Playback, Error> {
    Playback::parse(&ctl(&["now", "--json"]).await?)
}

pub async fn send(control: Control) -> Result<(), Error> {
    ctl(&[control.verb()]).await.map(|_| ())
}

async fn ctl(args: &[&str]) -> Result<Vec<u8>, Error> {
    run(
        Command::new("soloist").arg("ctl").args(args),
        Duration::from_secs(5),
    )
    .await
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
                .title
                .as_deref(),
            Some("Orbit")
        );
    }

    #[test]
    fn idle_may_have_no_item() {
        assert_eq!(
            Playback::parse(br#"{"status":"idle"}"#)
                .expect("idle")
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
