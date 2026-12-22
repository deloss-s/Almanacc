//! Files next to the database: attachments of drafts and a limited cache of whole messages.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use crate::Result;

/// The cache keeps the messages that were opened last.
const CACHE_LIMIT: u64 = 300 * 1024 * 1024;

pub struct Files {
    drafts: PathBuf,
    cache: PathBuf,
}

impl Files {
    pub fn open(directory: &Path) -> Result<Self> {
        let files = Self {
            drafts: directory.join("drafts"),
            cache: directory.join("cache"),
        };
        fs::create_dir_all(&files.drafts)?;
        fs::create_dir_all(&files.cache)?;
        Ok(files)
    }

    /// Keeps a file that the user attached. `id` must be unique; returns the name for `Attachment`.
    pub fn add_draft_file(&self, id: &str, content: &[u8]) -> Result<String> {
        // The name must never lead out of the directory.
        let name: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
        write(&self.drafts.join(&name), content)?;
        Ok(name)
    }

    pub fn draft_file(&self, name: &str) -> Result<Vec<u8>> {
        let safe = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
        if !safe {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        Ok(fs::read(self.drafts.join(name))?)
    }

    /// Deletes files that no message uses. Fresh ones stay, as their draft may not be saved yet.
    pub fn clean_drafts(&self, used: &HashSet<String>) -> Result<()> {
        for (path, _, modified) in entries(&self.drafts)? {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let is_old = modified
                .elapsed()
                .is_ok_and(|age| age > Duration::from_secs(24 * 3600));
            if is_old && !used.contains(name.as_ref()) {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    }

    /// The whole message as received, if it is here.
    pub fn cached(&self, message: i64) -> Option<Vec<u8>> {
        let path = self.cache_path(message);
        let content = fs::read(&path).ok()?;
        // Marks it as used last. Without this it is only forgotten sooner.
        let _ = fs::File::options()
            .append(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now()));
        Some(content)
    }

    pub fn cache(&self, message: i64, content: &[u8]) -> Result<()> {
        write(&self.cache_path(message), content)?;
        self.trim_cache(CACHE_LIMIT)
    }

    pub fn forget(&self, message: i64) {
        let _ = fs::remove_file(self.cache_path(message));
    }

    fn trim_cache(&self, limit: u64) -> Result<()> {
        let mut files = entries(&self.cache)?;
        files.sort_by_key(|(_, _, modified)| *modified);
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        // The newest file stays, however large it is.
        files.pop();
        for (path, size, _) in files {
            if total <= limit {
                break;
            }
            fs::remove_file(path)?;
            total -= size;
        }
        Ok(())
    }

    fn cache_path(&self, message: i64) -> PathBuf {
        self.cache.join(format!("{message}.eml"))
    }
}

/// Writes under another name first, so that a half-written file is never taken for a whole one.
fn write(path: &Path, content: &[u8]) -> Result<()> {
    let temporary = path.with_extension("part");
    fs::write(&temporary, content)?;
    fs::rename(&temporary, path)?;
    Ok(())
}

fn entries(directory: &Path) -> Result<Vec<(PathBuf, u64, SystemTime)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            found.push((entry.path(), metadata.len(), metadata.modified()?));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_forgets_the_oldest_first() {
        let directory = tempfile::tempdir().unwrap();
        let files = Files::open(directory.path()).unwrap();
        for id in 1..=3 {
            files.cache(id, &[0; 100]).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(files.cached(1).is_some());
        files.trim_cache(200).unwrap();
        assert_eq!(
            [1, 2, 3].map(|id| files.cached(id).is_some()),
            [true, false, true]
        );
    }

    #[test]
    fn draft_files_stay_in_their_directory() {
        let directory = tempfile::tempdir().unwrap();
        let files = Files::open(directory.path()).unwrap();
        let name = files.add_draft_file("../a/b", b"x").unwrap();
        assert_eq!(files.draft_file(&name).unwrap(), b"x");
        for name in ["../drafts/ab", "", "/etc/hosts"] {
            assert!(files.draft_file(name).is_err());
        }
    }
}
