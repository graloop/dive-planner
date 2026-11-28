//! JSON files in the data directory, written atomically (temp file + rename).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use dive_core::import::ImportReport;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::profile::Profile;

pub const PROFILE_FILE: &str = "profile.json";
pub const LAST_IMPORT_FILE: &str = "last_import.json";

/// The most recent Shearwater / UDDF import, kept so it can be applied later.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastImport {
    /// Seconds since the Unix epoch.
    pub imported_at_unix: u64,
    pub file_name: Option<String>,
    pub report: ImportReport,
}

impl LastImport {
    pub fn new(file_name: Option<String>, report: ImportReport) -> Self {
        let imported_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            imported_at_unix,
            file_name,
            report,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
    /// Held for the whole of each write, so concurrent saves (two PUTs, two
    /// imports) never share a temp file or interleave their renames.
    write_lock: Arc<tokio::sync::Mutex<()>>,
}

impl Store {
    /// Uses `dir`, creating it if needed.
    pub fn open(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            write_lock: Arc::default(),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> io::Result<Option<T>> {
        match std::fs::read(self.path(name)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn write<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
        let target = self.path(name);
        let tmp = self.path(&format!(".{name}.tmp"));
        let _guard = self.write_lock.lock().await;
        {
            use tokio::io::AsyncWriteExt;
            let mut f = tokio::fs::File::create(&tmp).await?;
            f.write_all(&json).await?;
            f.write_all(b"\n").await?;
            // Data on disk before the rename makes it visible.
            f.sync_all().await?;
        }
        tokio::fs::rename(&tmp, &target).await?;
        // Persist the rename itself (the directory entry).
        #[cfg(unix)]
        tokio::fs::File::open(&self.dir).await?.sync_all().await?;
        Ok(())
    }

    /// Loads the profile, falling back to defaults when there is none. A file
    /// that cannot be parsed is moved aside (`profile.json.bad`) so the server
    /// still starts.
    pub fn load_profile(&self) -> io::Result<Profile> {
        match self.read::<Profile>(PROFILE_FILE) {
            Ok(Some(p)) => match p.validate() {
                Ok(()) => Ok(p),
                Err(msg) => {
                    tracing::warn!("stored profile is invalid ({msg}); using defaults");
                    self.set_aside(PROFILE_FILE)?;
                    Ok(Profile::default())
                }
            },
            Ok(None) => Ok(Profile::default()),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                tracing::warn!("cannot parse {PROFILE_FILE} ({e}); using defaults");
                self.set_aside(PROFILE_FILE)?;
                Ok(Profile::default())
            }
            Err(e) => Err(e),
        }
    }

    fn set_aside(&self, name: &str) -> io::Result<()> {
        let bad = self.path(&format!("{name}.bad"));
        tracing::warn!("moving {name} to {}", bad.display());
        std::fs::rename(self.path(name), bad)
    }

    pub async fn save_profile(&self, profile: &Profile) -> io::Result<()> {
        self.write(PROFILE_FILE, profile).await
    }

    pub fn load_last_import(&self) -> io::Result<Option<LastImport>> {
        self.read(LAST_IMPORT_FILE)
    }

    pub async fn save_last_import(&self, last: &LastImport) -> io::Result<()> {
        self.write(LAST_IMPORT_FILE, last).await
    }
}
