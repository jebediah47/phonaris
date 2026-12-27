use soloist::Volume;
use std::{env, fs, io, path::PathBuf};

fn directory() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("PHONARIS_DEMO") {
        return Some(PathBuf::from(dir));
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(".config/phonaris"))
}

pub fn read(name: &str) -> String {
    directory()
        .and_then(|dir| fs::read_to_string(dir.join(name)).ok())
        .unwrap_or_default()
}

pub fn write(name: &str, value: &str) -> io::Result<()> {
    let dir = directory().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(name), value)
}

fn write_atomic(name: &str, value: &str) -> io::Result<()> {
    let dir = directory().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(&dir)?;
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    io::Write::write_all(&mut file, value.as_bytes())?;
    file.persist(dir.join(name))?;
    Ok(())
}

pub fn load_volume() -> Option<Volume> {
    serde_json::from_str(&read("volume")).ok()
}

pub fn save_volume(volume: Volume) -> io::Result<()> {
    write_atomic("volume", &volume.to_string())
}

pub fn load_on_screen_keyboard() -> bool {
    read("on-screen-keyboard").trim() == "on"
}

pub fn save_on_screen_keyboard(enabled: bool) -> io::Result<()> {
    write("on-screen-keyboard", if enabled { "on" } else { "off" })
}

pub struct ReceiverName {
    default: String,
    custom: Option<String>,
    pub legacy: String,
}

pub const DEVICE_NAME_LIMIT: usize = 64;

fn valid_device_name(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()
        && value.chars().count() <= DEVICE_NAME_LIMIT
        && !value.chars().any(char::is_control))
    .then_some(value)
}

impl ReceiverName {
    fn from_saved(saved: String) -> Option<Self> {
        let suffix = saved.strip_prefix("Phonaris ")?;
        if suffix.len() != 16 || !suffix.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            default: format!("Phonaris {}", suffix[..6].to_ascii_uppercase()),
            custom: None,
            legacy: saved,
        })
    }

    pub fn advertised(&self) -> &str {
        self.custom.as_deref().unwrap_or(&self.default)
    }

    pub fn save_custom(&mut self, value: &str) -> io::Result<()> {
        let value = valid_device_name(value).ok_or(io::ErrorKind::InvalidInput)?;
        write_atomic("device-name", value)?;
        self.custom = Some(value.to_owned());
        Ok(())
    }

    pub fn active(&self, reported: Option<&str>) -> Option<&str> {
        let reported = reported?;
        [
            self.advertised(),
            self.default.as_str(),
            self.legacy.as_str(),
        ]
        .into_iter()
        .find(|name| *name == reported)
    }
}

pub fn receiver_name() -> Option<ReceiverName> {
    let mut name = if env::var_os("PHONARIS_DEMO").is_some() {
        ReceiverName {
            default: "Phonaris".into(),
            custom: None,
            legacy: "Phonaris Demo".into(),
        }
    } else if let Some(name) = ReceiverName::from_saved(read("receiver-name")) {
        name
    } else {
        let mut random = [0; 8];
        getrandom::fill(&mut random).ok()?;
        let name = format!("Phonaris {:016x}", u64::from_ne_bytes(random));
        write("receiver-name", &name).ok()?;
        ReceiverName::from_saved(name)?
    };
    name.custom = valid_device_name(&read("device-name")).map(str::to_owned);
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::{DEVICE_NAME_LIMIT, ReceiverName, valid_device_name};

    #[test]
    fn existing_receiver_keeps_a_short_stable_name() {
        let name =
            ReceiverName::from_saved("Phonaris 12ab34cd56ef7890".into()).expect("saved name");
        assert_eq!(name.advertised(), "Phonaris 12AB34");
    }

    #[test]
    fn active_receiver_matches_both_exact_names() {
        let name =
            ReceiverName::from_saved("Phonaris 12ab34cd56ef7890".into()).expect("saved name");
        for reported in ["Phonaris 12ab34cd56ef7890", "Phonaris 12AB34"] {
            assert_eq!(name.active(Some(reported)), Some(reported));
        }
        assert_eq!(name.active(Some("Phonaris 12ab34ef56ab7890")), None);
    }

    #[test]
    fn custom_receiver_name_accepts_spaces_and_unicode_and_rejects_invalid_input() {
        assert_eq!(
            valid_device_name("  Living Room 🎵 "),
            Some("Living Room 🎵")
        );
        for invalid in ["   ", "Living\nRoom", &"a".repeat(DEVICE_NAME_LIMIT + 1)] {
            assert_eq!(valid_device_name(invalid), None);
        }
    }

    #[test]
    fn custom_receiver_name_is_used_for_advertising_and_exact_matching() {
        let mut name =
            ReceiverName::from_saved("Phonaris 12ab34cd56ef7890".into()).expect("saved name");
        name.custom = Some("Living Room".into());
        assert_eq!(name.advertised(), "Living Room");
        assert_eq!(name.active(Some("Living Room")), Some("Living Room"));
        assert_eq!(name.active(Some("living room")), None);
    }
}
