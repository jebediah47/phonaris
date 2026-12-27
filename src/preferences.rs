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

pub fn load_tv_mode() -> bool {
    parse_tv_mode(&read("tv-mode"))
}

pub fn save_tv_mode(enabled: bool) -> io::Result<()> {
    write("tv-mode", if enabled { "on" } else { "off" })
}

pub fn load_on_screen_keyboard() -> bool {
    read("on-screen-keyboard").trim() == "on"
}

pub fn save_on_screen_keyboard(enabled: bool) -> io::Result<()> {
    write("on-screen-keyboard", if enabled { "on" } else { "off" })
}

pub fn receiver_name() -> Option<String> {
    if env::var_os("PHONARIS_DEMO").is_some() {
        return None;
    }
    let saved = read("receiver-name");
    if saved
        .strip_prefix("Phonaris ")
        .is_some_and(|suffix| suffix.len() == 16 && suffix.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Some(saved);
    }
    let mut random = [0; 8];
    getrandom::fill(&mut random).ok()?;
    let name = format!("Phonaris {:016x}", u64::from_ne_bytes(random));
    write("receiver-name", &name).ok()?;
    Some(name)
}

fn parse_tv_mode(value: &str) -> bool {
    value.trim() != "off"
}

#[test]
fn tv_mode_defaults_on_until_explicitly_disabled() {
    assert!(parse_tv_mode(""));
    assert!(parse_tv_mode("unknown"));
    assert!(parse_tv_mode("on"));
    assert!(!parse_tv_mode("off\n"));
}
