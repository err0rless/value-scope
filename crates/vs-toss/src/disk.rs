//! Files that survive a crash in the middle of writing, and damage.

use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Where state is kept. Without a path nothing is read or written.
#[derive(Clone, Debug)]
pub struct Folder(pub Option<PathBuf>);

#[derive(Debug, PartialEq)]
pub enum Found<T> {
    Nothing,
    Whole(T),
    /// From before the last change, because the file is missing or damaged.
    Older(T),
    /// The file and its copy are damaged. They stay in the folder under another name.
    Damaged,
}

impl<T> Found<T> {
    pub fn value(self) -> Option<T> {
        match self {
            Self::Whole(value) | Self::Older(value) => Some(value),
            Self::Nothing | Self::Damaged => None,
        }
    }
}

impl Folder {
    pub fn load<T: DeserializeOwned>(&self, name: &str) -> Found<T> {
        let Some(dir) = &self.0 else {
            return Found::Nothing;
        };
        let (path, copy) = (dir.join(name), dir.join(format!("{name}.bak")));
        let file = read(&path);
        if file.is_err() {
            set_aside(&path);
        }
        if let Ok(Some(value)) = file {
            return Found::Whole(value);
        }
        match read(&copy) {
            Ok(Some(value)) => Found::Older(value),
            Ok(None) if file.is_ok() => Found::Nothing,
            Ok(None) => Found::Damaged,
            Err(()) => {
                set_aside(&copy);
                Found::Damaged
            }
        }
    }

    /// At any moment either the old or the new content is there, never a part of it.
    pub fn save(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let Some(dir) = &self.0 else {
            return Ok(());
        };
        let path = dir.join(name);
        let bytes = serde_json::to_vec(value)?;
        fs::create_dir_all(dir)?;
        if path.exists() {
            fs::copy(&path, dir.join(format!("{name}.bak")))?;
        }
        replace(&path, &bytes)
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, ()> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|_| ()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

/// Writes a new file next to the old one and then puts it in its place.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    let new = path.with_file_name(name);
    let mut file = File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&new, path)?;
    settle(path);
    Ok(())
}

/// On Linux the name of a new file is only safe once its folder is written, too.
pub fn settle(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        let _ = File::open(dir).and_then(|dir| dir.sync_all());
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Keeps a damaged file for whoever wants to look into it.
pub fn set_aside(path: &Path) {
    let now = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f");
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".damaged-{now}"));
    let other = path.with_file_name(name);
    if fs::rename(path, &other).is_err() {
        let _ = fs::copy(path, &other);
    }
}

/// Two instances would revoke each other's token and overwrite each other's files. `None`
/// if another one runs. The lock ends with the file.
pub fn lock(dir: &Path) -> Option<File> {
    fs::create_dir_all(dir).ok()?;
    let file = File::create(dir.join("lock")).ok()?;
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => None,
        // Some file systems can't lock. That is no reason to refuse to work.
        Ok(()) | Err(TryLockError::Error(_)) => Some(file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::scratch;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_damaged_file_gives_way_to_its_copy_and_is_kept() {
        let dir = scratch();
        let folder = Folder(Some(dir.to_path_buf()));
        assert_eq!(folder.load::<u32>("state"), Found::Nothing);
        folder.save("state", &1).unwrap();
        folder.save("state", &2).unwrap();
        assert_eq!(folder.load("state"), Found::Whole(2));
        fs::write(dir.join("state"), "{\"cut of").unwrap();
        assert_eq!(folder.load("state"), Found::Older(1));
        assert!(names(&dir).iter().any(|n| n.starts_with("state.damaged-")));
        // The good copy isn't overwritten with the damaged file.
        folder.save("state", &3).unwrap();
        assert_eq!(folder.load("state"), Found::Whole(3));
    }

    #[test]
    fn damage_of_both_is_reported_and_not_taken_for_nothing() {
        let dir = scratch();
        let folder = Folder(Some(dir.to_path_buf()));
        fs::write(dir.join("state"), [0xff, 0]).unwrap();
        fs::write(dir.join("state.bak"), "").unwrap();
        assert_eq!(folder.load::<u32>("state"), Found::Damaged);
        let kept = names(&dir);
        assert_eq!(kept.len(), 2, "{kept:?}");
        assert!(kept.iter().all(|n| n.contains(".damaged-")), "{kept:?}");
    }

    #[test]
    fn only_one_instance_gets_the_folder() {
        let dir = scratch();
        let first = lock(&dir);
        assert!(first.is_some());
        assert!(lock(&dir).is_none());
        drop(first);
        assert!(lock(&dir).is_some());
    }
}
