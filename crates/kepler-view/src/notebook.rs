//! Small text files of `key = value` lines: settings and the cards of worlds.
//! Anyone can read and mend them; what makes no sense is passed over.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub type Lines = BTreeMap<String, String>;

pub fn parse(text: &str) -> Lines {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .filter(|(key, _)| !key.is_empty())
        .collect()
}

pub fn text(lines: &Lines) -> String {
    // A line break inside a value would start another line.
    let clean = |s: &str| s.replace(['\n', '\r'], " ");
    lines
        .iter()
        .map(|(key, value)| format!("{} = {}\n", clean(key).replace('=', "-"), clean(value)))
        .collect()
}

pub fn read(path: &Path) -> io::Result<Lines> {
    Ok(parse(&fs::read_to_string(path)?))
}

/// All or nothing: a crash leaves the old file or the new one.
pub fn write(path: &Path, lines: &Lines) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(temp);
    let done = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(text(lines).as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

/// Where this program keeps its things: `KEPLER_HOME`, or the place the system
/// has for it.
pub fn home() -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(home) = var("KEPLER_HOME") {
        return home.into();
    }
    if cfg!(windows) {
        if let Some(data) = var("APPDATA") {
            return PathBuf::from(data).join("KEPLER");
        }
    } else if let Some(data) = var("XDG_DATA_HOME") {
        return PathBuf::from(data).join("kepler");
    } else if let Some(home) = var("HOME") {
        return PathBuf::from(home).join(".local/share/kepler");
    }
    PathBuf::from("kepler-data")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_and_nonsense_is_passed_over() {
        let mut lines = Lines::new();
        lines.insert("name".into(), "Two = one\nplus one".into());
        lines.insert("empty".into(), String::new());
        let back = parse(&text(&lines));
        assert_eq!(back["name"], "Two = one plus one");
        assert_eq!(back["empty"], "");
        assert_eq!(parse("# a = b\nnonsense\n = 3\nx=1").len(), 1);
    }
}
