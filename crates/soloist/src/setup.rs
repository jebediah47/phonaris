use super::{ApiKey, Control, Error, Playback, Volume, run, socket::Connection};
use async_io::Timer;
use async_process::{Child, Command};
use futures_lite::{AsyncWriteExt, future};
use std::{
    env, fs, io, os::unix::fs::PermissionsExt, path::PathBuf, process::Stdio, time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Session {
    child: Option<Child>,
    connection: Option<Connection>,
    device_name: Option<String>,
    initial_volume: Option<Volume>,
}

fn managed_path() -> Option<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.join(".local/share/phonaris/bin/soloist"))
}

fn cli() -> Command {
    let path =
        managed_path().filter(|path| path.is_file() && env::var_os("PHONARIS_DEMO").is_none());
    Command::new(path.unwrap_or_else(|| "soloist".into()))
}

async fn ctl(args: &[&str]) -> Result<Vec<u8>, Error> {
    run(cli().arg("ctl").args(args), TIMEOUT).await
}

impl Session {
    pub fn with_device_name(device_name: Option<String>) -> Self {
        Self {
            device_name,
            ..Self::default()
        }
    }

    /// Set the startup volume for the next receiver this session launches.
    pub fn set_initial_volume(&mut self, volume: Option<Volume>) {
        self.initial_volume = volume;
    }

    pub async fn playback(&mut self, control: Option<Control>) -> Result<Playback, Error> {
        self.check_child()?;
        let result = future::or(
            async {
                let fresh = self.connection.is_none();
                if fresh {
                    self.connection = Some(Connection::connect().await?);
                }
                self.connection
                    .as_mut()
                    .ok_or(Error::Offline)?
                    .refresh(control, fresh)
                    .await
            },
            async {
                Timer::after(TIMEOUT).await;
                Err(Error::Timeout)
            },
        )
        .await;
        if !matches!(result, Ok(_) | Err(Error::Rejected | Error::CommandFailed)) {
            self.connection = None;
        }
        result
    }

    /// Includes broadcasts received while waiting for a command result.
    pub fn latest(&self) -> Option<&Playback> {
        self.connection.as_ref()?.latest()
    }

    pub async fn next_update(&mut self) -> Result<Playback, Error> {
        let Some(connection) = &mut self.connection else {
            return std::future::pending().await;
        };
        match connection.next_update().await {
            Ok(Some(state)) => Ok(state),
            Ok(None) => self.playback(None).await,
            Err(error) => {
                if !matches!(error, Error::Rejected | Error::CommandFailed) {
                    self.connection = None;
                    self.check_child()?;
                }
                Err(error)
            }
        }
    }

    fn check_child(&mut self) -> Result<(), Error> {
        if let Some(child) = &mut self.child
            && let Some(status) = child.try_status().map_err(|_| Error::Startup)?
        {
            self.child = None;
            return Err(if status.code() == Some(10) {
                Error::Expired
            } else {
                Error::Startup
            });
        }
        Ok(())
    }

    pub async fn install(&mut self) -> Result<(), Error> {
        if self.child.is_some() || env::var_os("PHONARIS_DEMO").is_some() {
            return Err(Error::Install);
        }
        let build = match (env::consts::OS, env::consts::ARCH) {
            ("macos", "aarch64") => "osx_arm64",
            ("linux", "x86_64") => "x86_64",
            _ => return Err(Error::Install),
        };
        let url = format!("https://soloist-builds.spotifycdn.com/soloist_release_{build}.tar.gz");
        let path = managed_path().ok_or(Error::Install)?;
        let dir = path.parent().ok_or(Error::Install)?;
        fs::create_dir_all(dir).map_err(|_| Error::Install)?;
        let temp = tempfile::tempdir_in(dir).map_err(|_| Error::Install)?;
        let archive = temp.path().join("release.tar.gz");
        run(
            Command::new("curl")
                .args(["-q", "--proto", "=https", "-fsSL", "-o"])
                .arg(&archive)
                .arg(url),
            Duration::from_secs(90),
        )
        .await
        .map_err(|_| Error::Install)?;
        extract(&archive, &path).await.map_err(|_| Error::Install)
    }

    pub async fn start(&mut self, key: Option<ApiKey>) -> Result<Playback, Error> {
        // status checks for a process even when its WebSocket is disabled.
        match ctl(&["status"]).await {
            Err(Error::Offline) => (),
            Ok(_) if key.is_some() => return Err(Error::Running),
            Ok(_) => {
                return self.playback(None).await.map_err(|err| match err {
                    Error::Offline => Error::Running,
                    other => other,
                });
            }
            Err(error) => return Err(error),
        }
        if self.child.is_some() {
            return Err(Error::Running);
        }
        if let Some(key) = key {
            save_key(cli().arg("setup-api-key"), &key).await?;
        }
        let mut command = cli();
        command.args([
            "--device-name",
            self.device_name.as_deref().unwrap_or("Phonaris"),
            "--ws",
            "127.0.0.1:0",
        ]);
        if let Some(volume) = self.initial_volume {
            command.arg("--initial-volume").arg(volume.to_string());
        }
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Error::Startup)?;
        self.child = Some(child);
        for _ in 0..24 {
            Timer::after(Duration::from_millis(250)).await;
            match self.playback(None).await {
                Err(Error::Offline) => continue,
                result => return result,
            }
        }
        Err(Error::Timeout)
    }

    pub async fn stop_owned(&mut self) -> Result<(), Error> {
        self.connection = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            child.status().await.map_err(|_| Error::Failed)?;
        }
        Ok(())
    }

    pub async fn rename(&mut self, name: String) -> Result<Playback, Error> {
        if !self.owns_receiver() {
            return Err(Error::Running);
        }
        self.device_name = Some(name);
        self.stop_owned().await?;
        self.start(None).await
    }

    pub fn owns_receiver(&self) -> bool {
        self.child.is_some()
    }
}

// Extract only the executable into a private file, then replace it atomically.
async fn extract(archive: &std::path::Path, path: &std::path::Path) -> io::Result<()> {
    let temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let mut tar = Command::new("tar");
    tar.arg("-xOzf")
        .arg(archive)
        .arg("soloist")
        .stdin(Stdio::null())
        .stdout(temp.reopen()?)
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let status = future::or(tar.status(), async {
        Timer::after(Duration::from_secs(30)).await;
        Err(io::ErrorKind::TimedOut.into())
    })
    .await?;
    if !status.success() || temp.as_file().metadata()?.len() == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o700))?;
    temp.persist(path)?;
    Ok(())
}

async fn save_key(command: &mut Command, key: &ApiKey) -> Result<(), Error> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| Error::Save)?;
    future::or(
        async {
            let mut input = child.stdin.take().ok_or(Error::Save)?;
            input
                .write_all(key.as_bytes())
                .await
                .map_err(|_| Error::Save)?;
            input.write_all(b"\n").await.map_err(|_| Error::Save)?;
            drop(input);
            if child.status().await.is_ok_and(|status| status.success()) {
                Ok(())
            } else {
                Err(Error::Save)
            }
        },
        async {
            Timer::after(TIMEOUT).await;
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
    fn setup_receives_only_one_line_on_stdin() {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            r#"
            [ "$#" -eq 0 ] && IFS= read -r line &&
            [ "$line" = synthetic ] && ! read -r extra
        "#,
        ]);
        block_on(save_key(
            &mut command,
            &ApiKey::try_new(" synthetic\r\n").expect("key"),
        ))
        .expect("single line");
    }

    #[test]
    fn invalid_paste_does_not_launch_setup() {
        for paste in ["  ", "one\ntwo", "a\0b", "two words"] {
            assert!(ApiKey::try_new(paste).is_err());
        }
    }

    #[test]
    fn failed_setup_does_not_expose_output() {
        let result = block_on(save_key(
            Command::new("sh").args(["-c", "cat >&2; exit 1"]),
            &ApiKey::try_new("synthetic").expect("key"),
        ));
        assert!(matches!(result, Err(Error::Save)));
    }

    #[test]
    fn install_only_replaces_the_executable_after_successful_extraction() {
        let dir = tempfile::tempdir().expect("temp dir");
        let archive = dir.path().join("release.tar.gz");
        let binary = dir.path().join("soloist");
        fs::write(&binary, "original").expect("old binary");
        fs::write(&archive, "broken").expect("invalid archive");
        assert!(block_on(extract(&archive, &binary)).is_err());
        assert_eq!(fs::read_to_string(&binary).expect("unchanged"), "original");
        let source = dir.path().join("source");
        fs::create_dir(&source).expect("source folder");
        fs::write(source.join("soloist"), "updated").expect("fixture");
        assert!(
            std::process::Command::new("tar")
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(source)
                .arg("soloist")
                .status()
                .expect("tar")
                .success()
        );
        block_on(extract(&archive, &binary)).expect("install");
        assert_eq!(fs::read_to_string(&binary).expect("updated"), "updated");
        assert_eq!(
            fs::metadata(binary).expect("mode").permissions().mode() & 0o777,
            0o700
        );
    }
}
