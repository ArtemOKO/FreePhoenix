use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// An empty file with this name next to the executable turns on portable mode.
const PORTABLE_MARKER: &str = "portable";

/// Data folder next to the portable Windows executable.
const PORTABLE_DIR: &str = "data";

/// Data folder next to an AppImage. The name is longer than on Windows because
/// the AppImage often lies in a shared folder such as Downloads.
const APPIMAGE_DIR: &str = "FreePhoenix-data";

#[cfg(windows)]
const APP_DIR: &str = "FreePhoenix";
#[cfg(not(windows))]
const APP_DIR: &str = "freephoenix";

/// Where FreePhoenix keeps its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageMode {
    /// The per-user folders of the operating system.
    Installed,
    /// One folder next to the program.
    Portable,
}

/// Folders for settings, cache and logs.
///
/// Tokens are never stored here, not even in portable mode: they belong in
/// the system keyring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub mode: StorageMode,
    pub config: PathBuf,
    pub cache: PathBuf,
    pub logs: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum PathsError {
    #[error("the operating system did not report a user folder")]
    NoUserFolder,
    #[error("cannot locate the running program")]
    CurrentExe(#[source] io::Error),
    #[error("cannot create {path}")]
    Create {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl AppPaths {
    /// Picks the folders for this run and creates them.
    ///
    /// A portable copy whose folder cannot be created, for example on a
    /// read-only disk, is an error: silently writing to the user's profile
    /// would break what portable promises.
    pub fn prepare() -> Result<Self, PathsError> {
        let exe = env::current_exe().map_err(PathsError::CurrentExe)?;
        let appimage = env::var_os("APPIMAGE").map(PathBuf::from);
        let paths = match portable_root(&exe, appimage.as_deref()) {
            Some(root) => Self::portable(&root),
            None => Self::installed()?,
        };
        for path in [&paths.config, &paths.cache, &paths.logs] {
            create_private_dir(path).map_err(|source| PathsError::Create {
                path: path.clone(),
                source,
            })?;
        }
        Ok(paths)
    }

    fn portable(root: &Path) -> Self {
        Self {
            mode: StorageMode::Portable,
            config: root.join("config"),
            cache: root.join("cache"),
            logs: root.join("logs"),
        }
    }

    fn installed() -> Result<Self, PathsError> {
        let config = dirs::config_dir().ok_or(PathsError::NoUserFolder)?;
        // On Windows the cache folder is the whole of %LOCALAPPDATA%, so
        // cache and logs share one application folder there.
        #[cfg(windows)]
        let (cache, logs) = {
            let local = dirs::data_local_dir()
                .ok_or(PathsError::NoUserFolder)?
                .join(APP_DIR);
            (local.join("cache"), local.join("logs"))
        };
        #[cfg(not(windows))]
        let (cache, logs) = (
            dirs::cache_dir()
                .ok_or(PathsError::NoUserFolder)?
                .join(APP_DIR),
            dirs::state_dir()
                .or_else(dirs::data_local_dir)
                .ok_or(PathsError::NoUserFolder)?
                .join(APP_DIR)
                .join("logs"),
        );
        Ok(Self {
            mode: StorageMode::Installed,
            config: config.join(APP_DIR),
            cache,
            logs,
        })
    }
}

/// The portable data folder, or `None` when the marker file is missing.
///
/// An AppImage runs from a read-only mount, so its data goes next to the
/// AppImage file instead. The variable alone is not trusted: programs started
/// from another AppImage inherit it.
fn portable_root(exe: &Path, appimage: Option<&Path>) -> Option<PathBuf> {
    let exe_dir = exe.parent()?;
    if !exe_dir.join(PORTABLE_MARKER).is_file() {
        return None;
    }
    match appimage.and_then(Path::parent) {
        Some(dir) => Some(dir.join(APPIMAGE_DIR)),
        None => Some(exe_dir.join(PORTABLE_DIR)),
    }
}

/// The cache holds messages, so on Linux other users must not read new folders.
/// On Windows a profile folder is private already.
fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_marker_the_mode_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("freephoenix");
        assert_eq!(portable_root(&exe, None), None);
        assert_eq!(
            portable_root(&exe, Some(Path::new("/apps/Other.AppImage"))),
            None
        );
    }

    #[test]
    fn marker_puts_data_next_to_the_program() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(PORTABLE_MARKER), "").unwrap();
        let exe = dir.path().join("freephoenix");
        assert_eq!(portable_root(&exe, None), Some(dir.path().join("data")));
    }

    #[test]
    fn appimage_data_goes_next_to_the_image_file() {
        let mount = tempfile::tempdir().unwrap();
        fs::write(mount.path().join(PORTABLE_MARKER), "").unwrap();
        let exe = mount.path().join("freephoenix");
        assert_eq!(
            portable_root(&exe, Some(Path::new("/apps/FreePhoenix.AppImage"))),
            Some(PathBuf::from("/apps/FreePhoenix-data"))
        );
    }

    #[test]
    fn portable_folders_stay_inside_the_root() {
        let root = Path::new("root");
        let paths = AppPaths::portable(root);
        assert_eq!(paths.mode, StorageMode::Portable);
        for path in [&paths.config, &paths.cache, &paths.logs] {
            assert!(path.starts_with(root));
        }
    }
}
