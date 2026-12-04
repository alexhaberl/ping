//! Files and paths: `settings.toml`, `hosts.csv`.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::hostfile;
use crate::model::{HostConfigWithoutId, HostDefaults, Settings};

/// Name of the settings file in the configuration directory.
pub const SETTINGS_FILE: &str = "settings.toml";
/// Name of the host list in the data directory.
pub const HOSTS_FILE: &str = "hosts.csv";

/// The directories of pingtool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// Directory of `settings.toml`. On Linux `$XDG_CONFIG_HOME/pingtool`.
    pub config_dir: PathBuf,
    /// Directory of `hosts.csv` and the event files. On Linux `$XDG_DATA_HOME/pingtool`.
    pub data_dir: PathBuf,
}

impl Paths {
    /// Returns the directories of the platform. Returns `None` if the operating system
    /// gives no home directory.
    pub fn platform() -> Option<Self> {
        let dirs = directories::ProjectDirs::from("", "", "pingtool")?;
        Some(Self {
            config_dir: dirs.config_dir().to_path_buf(),
            data_dir: dirs.data_dir().to_path_buf(),
        })
    }

    /// Returns directories below `root`, for tests.
    pub fn under(root: &Path) -> Self {
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
        }
    }

    /// Returns the path of `settings.toml`.
    pub fn settings(&self) -> PathBuf {
        self.config_dir.join(SETTINGS_FILE)
    }

    /// Returns the path of `hosts.csv`.
    pub fn hosts(&self) -> PathBuf {
        self.data_dir.join(HOSTS_FILE)
    }
}

/// A file that pingtool did not read.
#[derive(Debug, Error)]
pub enum FileError {
    /// The operating system did not read or write the file.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// The error of the operating system.
        source: io::Error,
    },
    /// The content of the file is not valid.
    #[error("{path}: {message}")]
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is not valid.
        message: String,
    },
}

/// Reads the settings. A missing file gives the defaults.
///
/// If the file is not valid, the function returns the error. The caller must then use the
/// defaults and must not write the file, so that the user can correct it.
pub fn load_settings(path: &Path) -> Result<Settings, FileError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(source) => {
            return Err(FileError::Io {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    let invalid = |message: String| FileError::Invalid {
        path: path.to_path_buf(),
        message,
    };
    let settings: Settings = toml::from_str(&text).map_err(|err| invalid(err.to_string()))?;
    settings
        .validate()
        .map_err(|err| invalid(err.to_string()))?;
    Ok(settings)
}

/// Writes the settings.
pub fn save_settings(path: &Path, settings: &Settings) -> Result<(), FileError> {
    let text = toml::to_string_pretty(settings).map_err(|err| FileError::Invalid {
        path: path.to_path_buf(),
        message: err.to_string(),
    })?;
    write_atomic(path, text.as_bytes())
}

/// Reads a host list. A missing file gives an empty list.
pub fn load_hosts(path: &Path, defaults: &HostDefaults) -> Result<hostfile::Parsed, FileError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(hostfile::parse(&text, defaults)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(hostfile::Parsed::default()),
        Err(source) => Err(FileError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Writes a host list with all fields of each host.
pub fn save_hosts(path: &Path, hosts: &[HostConfigWithoutId]) -> Result<(), FileError> {
    write_atomic(path, hostfile::export(hosts).as_bytes())
}

/// Writes `data` to `path`: first to a temporary file in the same directory, then a rename
/// over the old file. A reader sees the old file or the new file, never a part of it.
///
/// The function makes the directory if it does not exist.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), FileError> {
    let io_error = |source| FileError::Io {
        path: path.to_path_buf(),
        source,
    };
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(io_error)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(io_error)
}

/// Copies `path` to `path` with the extension `.bak` added. Returns the path of the copy.
pub fn backup(path: &Path) -> Result<PathBuf, FileError> {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    let copy = PathBuf::from(name);
    fs::copy(path, &copy).map_err(|source| FileError::Io {
        path: copy.clone(),
        source,
    })?;
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Family;

    /// Returns a new empty directory for one test.
    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pingtool-config-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn platform_paths_end_with_pingtool() {
        if let Some(paths) = Paths::platform() {
            #[cfg(windows)]
            let (settings, hosts) = ("pingtool/config/settings.toml", "pingtool/data/hosts.csv");
            #[cfg(not(windows))]
            let (settings, hosts) = ("pingtool/settings.toml", "pingtool/hosts.csv");
            assert!(paths.settings().ends_with(settings), "{paths:?}");
            assert!(paths.hosts().ends_with(hosts), "{paths:?}");
        }
    }

    #[test]
    fn missing_files_give_the_defaults() {
        let dir = temp_dir("missing");
        let paths = Paths::under(&dir);
        assert_eq!(
            load_settings(&paths.settings()).unwrap(),
            Settings::default()
        );
        assert_eq!(
            load_hosts(&paths.hosts(), &HostDefaults::default()).unwrap(),
            hostfile::Parsed::default()
        );
    }

    #[test]
    fn settings_round_trip() {
        let dir = temp_dir("settings");
        let paths = Paths::under(&dir);
        let mut settings = Settings::default();
        settings.state.down_after = 5;
        settings.defaults.family = Family::V6;
        settings.ui.theme = crate::model::ThemeMode::Dark;
        settings.ui.density = crate::model::Density::Compact;
        save_settings(&paths.settings(), &settings).unwrap();
        assert_eq!(load_settings(&paths.settings()).unwrap(), settings);
    }

    #[test]
    fn broken_settings_give_an_error_with_the_path() {
        let dir = temp_dir("broken");
        let path = dir.join(SETTINGS_FILE);
        for text in [
            "[state\ndown_after = 3\n",
            "[state]\ndown_after = \"three\"\n",
            "[state]\ndown_after = 0\n",
        ] {
            fs::write(&path, text).unwrap();
            let err = load_settings(&path).unwrap_err();
            assert!(matches!(err, FileError::Invalid { .. }), "{err}");
            assert!(
                err.to_string().starts_with(&path.display().to_string()),
                "{err}"
            );
        }
        let err = load_settings(&path).unwrap_err().to_string();
        assert!(err.contains("state.down_after was 0"), "{err}");
    }

    #[test]
    fn hosts_round_trip() {
        let dir = temp_dir("hosts");
        let paths = Paths::under(&dir);
        let defaults = HostDefaults::default();
        let mut hosts = hostfile::parse("192.0.2.1,core\n192.0.2.2,,500\n", &defaults).hosts;
        hosts[1].paused = true;
        save_hosts(&paths.hosts(), &hosts).unwrap();
        assert_eq!(load_hosts(&paths.hosts(), &defaults).unwrap().hosts, hosts);
    }

    #[test]
    fn write_atomic_replaces_the_file_and_leaves_no_temporary_file() {
        let dir = temp_dir("atomic");
        let path = dir.join("sub").join("file.txt");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        let names: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["file.txt"]);
    }

    #[test]
    fn backup_copies_the_file() {
        let dir = temp_dir("backup");
        let path = dir.join(HOSTS_FILE);
        fs::write(&path, "192.0.2.300\n").unwrap();
        let copy = backup(&path).unwrap();
        assert_eq!(copy, dir.join("hosts.csv.bak"));
        assert_eq!(fs::read_to_string(copy).unwrap(), "192.0.2.300\n");
    }
}
