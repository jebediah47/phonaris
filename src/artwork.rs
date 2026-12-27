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

pub enum Cover {
    Loading,
    Ready(Arc<gpui::RenderImage>, SystemTime),
    Failed(std::time::Instant),
}

impl Cover {
    pub fn image(&self) -> Option<&Arc<gpui::RenderImage>> {
        if let Self::Ready(image, _) = self {
            Some(image)
        } else {
            None
        }
    }

    pub fn fresh(&self) -> bool {
        match self {
            Self::Loading => true,
            Self::Ready(_, modified) => fresh(*modified),
            Self::Failed(at) => at.elapsed() < Duration::from_secs(60),
        }
    }
}

fn fresh(modified: SystemTime) -> bool {
    modified.elapsed().is_ok_and(|age| age < MAX_AGE)
}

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

    fn read(&self, url: &CoverUrl) -> Option<(Vec<u8>, SystemTime)> {
        let path = self.path(url)?;
        let metadata = path.symlink_metadata().ok()?;
        let modified = metadata.modified().ok()?;
        if !metadata.is_file() || metadata.len() > 4194304 || !fresh(modified) {
            return None;
        }
        Some((fs::read(path).ok()?, modified))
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
        let mut total = 0;
        for (modified, size, path) in files {
            if limit == 0 || !fresh(modified) || total + size > limit {
                fs::remove_file(path)?;
            } else {
                total += size;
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

    async fn load(&self, url: &CoverUrl, renderer: gpui::SvgRenderer) -> Option<Cover> {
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
        if let Some((bytes, modified)) = self.read(url)
            && let Some(image) = decode(bytes)
        {
            if std::env::var_os("PHONARIS_DEMO_ARTWORK").is_some() {
                eprintln!("Demo artwork disk hit: {}", url.as_str());
            }
            return Some(Cover::Ready(image, modified));
        }
        let bytes = if std::env::var_os("PHONARIS_DEMO").is_some() {
            if std::env::var_os("PHONARIS_DEMO_ARTWORK").is_some() {
                eprintln!("Demo artwork fetch: {}", url.as_str());
            }
            let art: &[u8] = match url.as_str().rsplit('/').next() {
                Some("demo0") => include_bytes!("../assets/contemporary-device.jpg"),
                Some("demo1") => include_bytes!("../assets/vintage-device.jpg"),
                Some("demo2") => include_bytes!("../assets/millennium-device.jpg"),
                Some("demo3") => include_bytes!("../assets/ready.jpg"),
                Some("demo4") => include_bytes!("../assets/modern-preview.jpg"),
                Some("demo5") => include_bytes!("../assets/vintage-preview.jpg"),
                Some("demo6") => include_bytes!("../assets/millennium-preview.jpg"),
                Some("demoThumbnail") => include_bytes!("../assets/demo-thumbnail.jpg"),
                Some("demoSoundings") => include_bytes!("../assets/soundings.jpg"),
                Some("demoDaybreak") => include_bytes!("../assets/welcome.jpg"),
                _ => return None,
            };
            art.to_vec()
        } else {
            url.download().await.ok()?
        };
        let image = decode(bytes.clone())?;
        let _ = self.write(url, &bytes);
        Some(Cover::Ready(image, SystemTime::now()))
    }
}

impl Player {
    fn drop_covers(&mut self, cx: &mut Context<Self>) {
        for (_, cover) in self.covers.drain() {
            if let Cover::Ready(image, _) = cover {
                cx.drop_image(image, None);
            }
        }
    }

    pub fn clear_cache(&mut self, cx: &mut Context<Self>) {
        if self.clearing {
            return;
        }
        self.clearing = true;
        self.drop_covers(cx);
        let old = std::mem::take(&mut self.cache);
        self.library.liked_songs = Default::default();
        let old_tracks = self.library.track_cache.take();
        self.library.track_cache = old_tracks.as_ref().map(|cache| cache.replacement());
        cx.spawn(async move |this, cx| {
            let cleared = cx
                .background_spawn(async move {
                    let artwork = old.clear().is_ok();
                    let tracks = old_tracks
                        .map_or_else(playlist::cache::clear_unlinked, |cache| cache.clear())
                        .is_ok();
                    artwork && tracks
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                p.clearing = false;
                p.cache_message = Some(if cleared {
                    "Cache cleared."
                } else {
                    "Could not clear all cached data."
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn retain_art(&mut self, cx: &mut Context<Self>) {
        let mut visible = self.visible_covers.borrow_mut();
        let mut bytes = 0;
        self.covers.retain(|url, image| {
            let keep =
                image.fresh() && (!matches!(image, Cover::Failed(_)) || visible.contains(url));
            if let Some(img) = image.image() {
                if keep {
                    bytes += img.as_bytes(0).map_or(0, |frame| frame.len() as u64);
                } else {
                    cx.drop_image(img.clone(), None);
                }
            }
            keep
        });
        if bytes <= CAPACITY {
            visible.clear();
            return;
        }
        let mut idle = self
            .covers
            .iter()
            .filter_map(|(url, cover)| {
                let Cover::Ready(_, modified) = cover else {
                    return None;
                };
                (!visible.contains(url)).then(|| (*modified, url.clone()))
            })
            .collect::<Vec<_>>();
        visible.clear();
        idle.sort_unstable_by_key(|(modified, _)| *modified);
        for (_, url) in idle {
            if bytes <= CAPACITY {
                break;
            }
            if let Some(Cover::Ready(img, _)) = self.covers.remove(&url) {
                bytes -= img.as_bytes(0).map_or(0, |frame| frame.len() as u64);
                cx.drop_image(img, None);
            }
        }
    }

    pub fn request_cover(&mut self, url: CoverUrl, cx: &mut Context<Self>) {
        if self.clearing || !self.window_visible || self.covers.contains_key(&url) {
            return;
        }
        self.covers.insert(url.clone(), Cover::Loading);
        cx.notify();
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
                    *image = result.unwrap_or_else(|| Cover::Failed(std::time::Instant::now()));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoded_covers_inherit_expiry_from_disk() {
        let image = Arc::new(gpui::RenderImage::new(Vec::new()));
        assert!(Cover::Ready(image.clone(), SystemTime::now()).fresh());
        assert!(!Cover::Ready(image, SystemTime::now() - MAX_AGE).fresh());
    }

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
        assert_eq!(
            cache.read(&url).map(|(bytes, _)| bytes),
            Some(b"first".to_vec())
        );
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
