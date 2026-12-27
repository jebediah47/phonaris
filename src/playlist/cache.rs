use super::{PlaylistItem, SpotifyUri};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

const MAX_FILE: u64 = 16 * 1024 * 1024;
const CAPACITY: u64 = 64 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

pub(crate) struct Cache {
    directory: PathBuf,
    link: String,
    retired: Mutex<bool>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Snapshot<T> {
    pub items: T,
    pub complete: bool,
}

fn directory() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("PHONARIS_DEMO") {
        return Some(PathBuf::from(dir).join("playlist-tracks"));
    }
    dirs::cache_dir()
        .filter(|path| path.is_absolute())
        .map(|path| path.join("phonaris/playlist-tracks-v1"))
}

pub(crate) fn clear_unlinked() -> io::Result<()> {
    if let Some(directory) = directory() {
        prune(&directory, 0)?;
    }
    Ok(())
}

impl Cache {
    pub(crate) fn new_link_id() -> Option<String> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).ok()?;
        Some(URL_SAFE_NO_PAD.encode(random))
    }

    pub(crate) fn for_link(link: &str) -> Option<Arc<Self>> {
        Some(Arc::new(Self::new(directory()?, link.to_owned())))
    }

    fn new(directory: PathBuf, link: String) -> Self {
        Self {
            directory,
            link,
            retired: Mutex::new(false),
        }
    }

    fn path(&self, playlist: Option<&SpotifyUri>) -> PathBuf {
        let source = playlist.map_or("liked", |uri| uri.as_str());
        let mut digest = Sha256::new();
        digest.update(self.link.as_bytes());
        digest.update(b"\0");
        digest.update(source.as_bytes());
        let key = URL_SAFE_NO_PAD.encode(digest.finalize());
        self.directory.join(format!("{key}.tracks"))
    }

    pub(super) fn read(
        &self,
        playlist: Option<&SpotifyUri>,
    ) -> Option<(Snapshot<Vec<PlaylistItem>>, Duration)> {
        if *self.retired.lock().ok()? {
            return None;
        }
        let path = self.path(playlist);
        let info = path.symlink_metadata().ok()?;
        let age = info.modified().ok()?.elapsed().ok()?;
        if !info.is_file() || info.len() > MAX_FILE || age >= MAX_AGE {
            return None;
        }
        let file = File::open(path).ok()?;
        let snapshot: Snapshot<Vec<PlaylistItem>> =
            serde_json::from_reader(BufReader::new(file.take(MAX_FILE + 1))).ok()?;
        snapshot
            .items
            .iter()
            .enumerate()
            .all(|(index, item)| index == item.position)
            .then_some((snapshot, age))
    }

    pub(super) fn write(
        &self,
        playlist: Option<&SpotifyUri>,
        items: &[PlaylistItem],
        complete: bool,
    ) -> io::Result<()> {
        let retired = self.retired.lock().map_err(|_| io::ErrorKind::Other)?;
        if *retired {
            return Ok(());
        }
        let path = self.path(playlist);
        if !complete
            && path
                .symlink_metadata()
                .is_ok_and(|info| info.is_file() && info.modified().is_ok_and(fresh))
        {
            return Ok(());
        }
        fs::create_dir_all(&self.directory)?;
        let mut file = tempfile::Builder::new()
            .suffix(".tracks-tmp")
            .tempfile_in(&self.directory)?;
        {
            let mut writer = BufWriter::new(file.as_file_mut());
            serde_json::to_writer(&mut writer, &Snapshot { items, complete })?;
            writer.flush()?;
        }
        if file.as_file().metadata()?.len() <= MAX_FILE {
            file.persist(path)?;
            prune(&self.directory, CAPACITY)?;
        }
        Ok(())
    }

    pub(crate) fn clear(&self) -> io::Result<()> {
        let mut retired = self.retired.lock().map_err(|_| io::ErrorKind::Other)?;
        *retired = true;
        prune(&self.directory, 0)
    }

    pub(crate) fn replacement(&self) -> Arc<Self> {
        Arc::new(Self::new(self.directory.clone(), self.link.clone()))
    }
}

fn fresh(modified: std::time::SystemTime) -> bool {
    modified.elapsed().is_ok_and(|age| age < MAX_AGE)
}

fn prune(directory: &Path, capacity: u64) -> io::Result<()> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|ext| ext == "tracks" || ext == "tracks-tmp")
            && entry.file_type()?.is_file()
        {
            let info = entry.metadata()?;
            files.push((info.modified()?, info.len(), path));
        }
    }
    files.sort_unstable_by_key(|file| std::cmp::Reverse(file.0));
    let mut total = 0;
    for (modified, size, path) in files {
        if capacity == 0 || !fresh(modified) || size > capacity - total {
            fs::remove_file(path)?;
        } else {
            total += size;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_snapshots_survive_reopening_and_clear_rejects_late_writes() {
        let dir = tempfile::tempdir().expect("cache directory");
        let cache = Cache::new(dir.path().into(), "first link".into());
        let other_link = Cache::new(dir.path().into(), "other link".into());
        let playlist = SpotifyUri::try_new("spotify:playlist:demo").expect("playlist");
        let (items, _) = crate::spotify::demo_items(0);
        cache
            .write(Some(&playlist), &items, false)
            .expect("write preview");
        assert!(!cache.read(Some(&playlist)).expect("preview").0.complete);
        cache
            .write(Some(&playlist), &items, true)
            .expect("write snapshot");
        cache
            .write(Some(&playlist), &items[..1], false)
            .expect("discard late preview");

        let reopened = cache.replacement();
        let (saved, _) = reopened.read(Some(&playlist)).expect("playlist snapshot");
        assert!(saved.complete);
        assert_eq!(saved.items.len(), 2);
        assert_eq!(saved.items[0].title, items[0].title);
        assert_eq!(saved.items[0].cover, items[0].cover);
        assert!(reopened.read(None).is_none());
        assert!(other_link.read(Some(&playlist)).is_none());

        let abandoned = dir.path().join("preview.tracks-tmp");
        fs::write(&abandoned, "unfinished snapshot").expect("abandoned write");
        cache.clear().expect("clear");
        assert!(!abandoned.exists());
        cache
            .write(Some(&playlist), &items, true)
            .expect("discard late write");
        assert!(reopened.read(Some(&playlist)).is_none());
    }
}
