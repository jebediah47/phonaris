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

pub fn load_on_screen_keyboard() -> bool {
    read("on-screen-keyboard").trim() == "on"
}

pub fn save_on_screen_keyboard(enabled: bool) -> io::Result<()> {
    write("on-screen-keyboard", if enabled { "on" } else { "off" })
}

pub struct ReceiverName {
    pub advertised: String,
    pub legacy: String,
}

impl ReceiverName {
    fn from_saved(saved: String) -> Option<Self> {
        let suffix = saved.strip_prefix("Phonaris ")?;
        if suffix.len() != 16 || !suffix.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            advertised: format!("Phonaris {}", suffix[..6].to_ascii_uppercase()),
            legacy: saved,
        })
    }

    pub fn active(&self, reported: Option<&str>) -> Option<&str> {
        let reported = reported?;
        [self.advertised.as_str(), self.legacy.as_str()]
            .into_iter()
            .find(|name| *name == reported)
    }
}

pub fn receiver_name() -> Option<ReceiverName> {
    if env::var_os("PHONARIS_DEMO").is_some() {
        return None;
    }
    if let Some(name) = ReceiverName::from_saved(read("receiver-name")) {
        return Some(name);
    }
    let mut random = [0; 8];
    getrandom::fill(&mut random).ok()?;
    let name = format!("Phonaris {:016x}", u64::from_ne_bytes(random));
    write("receiver-name", &name).ok()?;
    ReceiverName::from_saved(name)
}

#[cfg(test)]
mod tests {
    use super::ReceiverName;

    #[test]
    fn existing_receiver_keeps_a_short_stable_name() {
        let name =
            ReceiverName::from_saved("Phonaris 12ab34cd56ef7890".into()).expect("saved name");
        assert_eq!(name.advertised, "Phonaris 12AB34");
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
}
