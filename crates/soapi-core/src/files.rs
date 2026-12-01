//! File helpers shared by every module: errors name the file, and writes never leave a half-written file.

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::{Error, Result};

pub(crate) fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io { path: path.to_path_buf(), source }
}

pub(crate) fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|e| io(path, e))
}

/// Write via a temp file + rename so a crash never leaves a half-written file.
pub(crate) fn write(path: &Path, content: &str) -> Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("toml.tmp");
    // A cloned collection could ship the temp name as a symlink pointing
    // elsewhere: remove whatever is there (a link, not its target), then
    // create_new refuses to follow or reuse anything that reappears.
    let _ = fs::remove_file(&tmp);
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| io(&tmp, e))?;
    file.write_all(content.as_bytes()).map_err(|e| io(&tmp, e))?;
    drop(file);
    fs::rename(&tmp, path).map_err(|e| io(path, e))
}

pub(crate) fn parse<T: serde::de::DeserializeOwned>(path: &Path, text: &str) -> Result<T> {
    toml::from_str(text).map_err(|e| Error::Toml { path: path.to_path_buf(), message: e.to_string() })
}

pub(crate) fn to_toml<T: Serialize>(path: &Path, value: &T) -> Result<String> {
    toml::to_string_pretty(value)
        .map_err(|e| Error::Toml { path: path.to_path_buf(), message: e.to_string() })
}
