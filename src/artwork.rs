use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::Mutex,
    time::SystemTime,
};

const CAPACITY: u64 = 128 * 1024 * 1024;
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);

pub struct Cache {
    directory: Option<PathBuf>,
    retired: Mutex<bool>,
}

impl Default for Cache {
    fn default() -> Self {
        let directory = if let Some(dir) = std::env::var_os("PHONARIS_DEMO") {
            Some(PathBuf::from(dir).join("covers"))
        } else {
            dirs::cache_dir()
                .filter(|p| p.is_absolute())
                .map(|p| p.join("phonaris/covers"))
        };
        Self {
            directory,
            retired: Mutex::new(false),
        }
    }
}

impl Cache {
    fn path(&self, url: &CoverUrl) -> Option<PathBuf> {
        let key = URL_SAFE_NO_PAD.encode(Sha256::digest(url.as_bytes()));
        Some(self.directory.as_ref()?.join(format!("{key}.cover")))
    }

    fn read(&self, url: &CoverUrl) -> Option<Vec<u8>> {
        let path = self.path(url)?;
        let metadata = path.symlink_metadata().ok()?;
        if !metadata.is_file()
            || metadata.len() > 4194304
            || metadata.modified().ok()?.elapsed().ok()? >= MAX_AGE
        {
            return None;
        }
        fs::read(path).ok()
    }

    fn write(&self, url: &CoverUrl, bytes: &[u8]) -> io::Result<()> {
        let Some(path) = self.path(url) else {
            return Ok(());
        };
        let retired = self.retired.lock().map_err(|_| io::ErrorKind::Other)?;
        if *retired {
            return Ok(());
        }
        let dir = path.parent().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(bytes)?;
        file.persist(path)?;
        self.prune(CAPACITY)
    }

    fn prune(&self, limit: u64) -> io::Result<()> {
        let Some(dir) = &self.directory else {
            return Ok(());
        };
        if !dir.try_exists()? {
            return Ok(());
        }
        let mut files = vec![];
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "cover") && entry.file_type()?.is_file() {
                let info = entry.metadata()?;
                files.push((info.modified()?, info.len(), path));
            }
        }
        files.sort_unstable_by_key(|file| std::cmp::Reverse(file.0));
        let now = SystemTime::now();
        let mut total = 0;
        for (modified, size, path) in files {
            total += size;
            if limit == 0
                || total > limit
                || now.duration_since(modified).unwrap_or_default() >= MAX_AGE
            {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    fn clear(&self) -> io::Result<()> {
        // A download that began before Clear must not repopulate the new cache.
        let mut retired = self.retired.lock().map_err(|_| io::ErrorKind::Other)?;
        *retired = true;
        self.prune(0)
    }

    async fn load(
        &self,
        url: &CoverUrl,
        renderer: gpui::SvgRenderer,
    ) -> Option<Arc<gpui::RenderImage>> {
        let decode = |bytes: Vec<u8>| {
            let format = match image::guess_format(&bytes).ok()? {
                image::ImageFormat::Jpeg => gpui::ImageFormat::Jpeg,
                image::ImageFormat::Png => gpui::ImageFormat::Png,
                _ => return None,
            };
            let (w, h) = image::ImageReader::new(io::Cursor::new(&bytes))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()?;
            if w > 2048 || h > 2048 {
                return None;
            }
            gpui::Image::from_bytes(format, bytes)
                .to_image_data(renderer.clone())
                .ok()
        };
        if let Some(image) = self.read(url).and_then(decode) {
            return Some(image);
        }
        let bytes = if std::env::var_os("PHONARIS_DEMO").is_some() {
            include_bytes!("../assets/soundings.jpg").to_vec()
        } else {
            url.download().await.ok()?
        };
        let image = decode(bytes.clone())?;
        let _ = self.write(url, &bytes);
        Some(image)
    }
}

impl Player {
    fn drop_covers(&mut self, cx: &mut Context<Self>) {
        for image in self.covers.drain().filter_map(|(_, i)| i) {
            cx.drop_image(image, None);
        }
    }

    pub fn clear_cache(&mut self, cx: &mut Context<Self>) {
        if self.clearing {
            return;
        }
        self.clearing = true;
        self.drop_covers(cx);
        let old = std::mem::take(&mut self.cache);
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { old.clear() }).await;
            let _ = this.update(cx, |p, cx| {
                p.clearing = false;
                p.cache_message = Some(if result.is_ok() {
                    "Artwork cache cleared."
                } else {
                    "Could not clear all cached artwork."
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_art(&mut self, cx: &mut Context<Self>) {
        let Screen::Player(state) = &self.screen else {
            self.drop_covers(cx);
            return;
        };
        if self.clearing || !matches!(self.page, Page::Playing | Page::Home) {
            return;
        }
        let visible = self
            .recent
            .iter()
            .chain(&self.playlists)
            .chain([&state.track])
            .filter_map(|t| t.cover.as_ref());
        self.covers.retain(|url, image| {
            let keep = visible.clone().any(|u| u == url);
            if !keep && let Some(img) = image.take() {
                cx.drop_image(img, None)
            }
            keep
        });
        for url in visible {
            if self.covers.contains_key(url) {
                continue;
            }
            self.covers.insert(url.clone(), None);
            let url = url.clone();
            let renderer = cx.svg_renderer();
            let cache = self.cache.clone();
            cx.spawn(async move |this, cx| {
                let source = url.clone();
                let disk = cache.clone();
                let result = cx
                    .background_spawn(async move { disk.load(&source, renderer).await })
                    .await;
                let _ = this.update(cx, |p, cx| {
                    if Arc::ptr_eq(&cache, &p.cache)
                        && let Some(image) = p.covers.get_mut(&url)
                    {
                        *image = result;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_covers_expire_and_clearing_rejects_late_downloads() {
        let dir = tempfile::tempdir().expect("cache directory");
        let cache = Cache {
            directory: Some(dir.path().into()),
            retired: Mutex::new(false),
        };
        let url = CoverUrl::try_new("https://i.scdn.co/image/demo").expect("url");
        let untouched = dir.path().join("settings");
        fs::write(&untouched, "keep").expect("other file");
        cache.write(&url, b"first").expect("write");
        assert_eq!(cache.read(&url).as_deref(), Some(b"first".as_slice()));
        fs::File::open(cache.path(&url).expect("path"))
            .expect("file")
            .set_modified(SystemTime::now() - MAX_AGE)
            .expect("age");
        assert!(cache.read(&url).is_none());
        cache.write(&url, b"fresh").expect("refresh");
        cache.prune(4).expect("size budget");
        assert!(cache.read(&url).is_none());
        cache.write(&url, b"new").expect("write");
        cache.clear().expect("clear");
        cache.write(&url, b"late").expect("discard");
        assert!(cache.read(&url).is_none());
        assert!(untouched.exists());
    }
}
