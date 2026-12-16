use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::SystemTime,
};

use sha2::{Digest, Sha256};

const FOLDER: &str = "pictures";

/// When the folder grows over the limit, the pictures that were not used for
/// the longest time are deleted until this share of it is left.
const KEEP_PERCENT: u64 = 80;

/// Files of downloaded pictures. Blocks on the disk.
pub struct DiskCache {
    folder: PathBuf,
    limit: u64,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// `None` until the folder is measured.
    size: Option<u64>,
    /// Grows when everything is deleted.
    generation: u64,
}

/// Stands for an address and a size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureKey(String);

impl PictureKey {
    pub fn new(url: &str, width: u32, height: u32) -> Self {
        // The signature after the question mark changes every day, the picture
        // does not.
        let path = url.split('?').next().unwrap_or(url);
        let hash = Sha256::digest(format!("{width}x{height} {path}"));
        Self(hash.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

impl DiskCache {
    /// Uses a folder inside `directory`. Nothing is created before the first
    /// picture is stored.
    pub fn new(directory: &Path, limit: u64) -> Self {
        Self {
            folder: directory.join(FOLDER),
            limit,
            state: Mutex::default(),
        }
    }

    /// Changes when the cache is cleared. Read it before a download starts.
    pub fn generation(&self) -> u64 {
        self.lock().generation
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn load(&self, key: &PictureKey) -> Option<Vec<u8>> {
        let path = self.folder.join(&key.0);
        let bytes = fs::read(&path).ok()?;
        // Remembers when it was used last. It does not matter if this fails.
        let _ = fs::File::options()
            .append(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::now()));
        Some(bytes)
    }

    /// Does nothing if the cache was cleared after `generation`: the picture
    /// belongs to an account that signed out.
    pub fn store(&self, key: &PictureKey, bytes: &[u8], generation: u64) -> io::Result<()> {
        let mut state = self.lock();
        if state.generation != generation {
            return Ok(());
        }
        create_private_folder(&self.folder)?;
        // Another program run never sees half of a file.
        let unfinished = self.folder.join(format!("{}.new", key.0));
        fs::write(&unfinished, bytes)?;
        fs::rename(&unfinished, self.folder.join(&key.0))?;

        let size = match state.size {
            Some(size) => size + bytes.len() as u64,
            None => self.files()?.iter().map(|file| file.size).sum(),
        };
        state.size = Some(size);
        if size > self.limit {
            state.size = Some(self.remove_old()?);
        }
        Ok(())
    }

    pub fn remove(&self, key: &PictureKey) {
        // It may be gone already.
        let _ = fs::remove_file(self.folder.join(&key.0));
    }

    /// Deletes everything, for signing out.
    pub fn clear(&self) -> io::Result<()> {
        let mut state = self.lock();
        state.generation += 1;
        state.size = None;
        match fs::remove_dir_all(&self.folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn files(&self) -> io::Result<Vec<StoredFile>> {
        fs::read_dir(&self.folder)?
            .map(|entry| {
                let entry = entry?;
                let data = entry.metadata()?;
                Ok(StoredFile {
                    path: entry.path(),
                    size: data.len(),
                    used: data.modified()?,
                })
            })
            .collect()
    }

    /// Returns the size of what is left.
    fn remove_old(&self) -> io::Result<u64> {
        let mut files = self.files()?;
        files.sort_by_key(|file| file.used);
        let mut size: u64 = files.iter().map(|file| file.size).sum();
        for file in files {
            if size <= self.limit / 100 * KEEP_PERCENT {
                break;
            }
            fs::remove_file(&file.path)?;
            size -= file.size;
        }
        Ok(size)
    }
}

struct StoredFile {
    path: PathBuf,
    size: u64,
    used: SystemTime,
}

/// Other users of the computer must not see the pictures.
fn create_private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn key(name: &str) -> PictureKey {
        PictureKey::new(name, 10, 10)
    }

    #[test]
    fn the_signature_does_not_matter_but_the_size_does() {
        let url = "https://media.discordapp.net/a.png";
        assert_eq!(
            PictureKey::new(&format!("{url}?ex=1"), 10, 10),
            PictureKey::new(&format!("{url}?ex=2"), 10, 10)
        );
        assert_ne!(PictureKey::new(url, 10, 10), PictureKey::new(url, 20, 10));
    }

    #[test]
    fn keeps_the_pictures_that_were_used_last() {
        let directory = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(directory.path(), 1000);
        assert_eq!(cache.load(&key("a")), None);
        for name in ["a", "b", "c"] {
            cache.store(&key(name), &[0; 300], 0).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(cache.load(&key("a")).is_some());
        std::thread::sleep(Duration::from_millis(20));
        cache.store(&key("d"), &[0; 300], 0).unwrap();
        let left = ["a", "b", "c", "d"].map(|name| cache.load(&key(name)).is_some());
        assert_eq!(left, [true, false, false, true]);
    }

    #[test]
    fn nothing_comes_back_after_clearing() {
        let directory = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(directory.path(), 1000);
        cache.clear().unwrap();
        let before = cache.generation();
        cache.store(&key("a"), b"a", before).unwrap();
        cache.clear().unwrap();
        cache.store(&key("b"), b"b", before).unwrap();
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    }
}
