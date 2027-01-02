// Shared location for profiles, UI preferences, MIDI mappings and Soundpad.
use rusqlite::Connection;
use std::{
    io,
    path::{Path, PathBuf},
};

pub fn directory() -> io::Result<PathBuf> {
    #[cfg(target_os = "linux")]
    let root = crate::runtime::root()?;
    #[cfg(windows)]
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
        io::Error::other(crate::i18n::t(
            "Missing application data folder",
            "Папка данных приложения не найдена",
        ))
    })?);
    Ok(root.join("FaderQ"))
}

pub fn open() -> Result<Connection, String> {
    let dir = directory().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_in(&dir)
}

pub fn open_in(dir: &Path) -> Result<Connection, String> {
    let path = dir.join("sound.db");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        // Never open and close a second file descriptor on an existing database:
        // closing it can release POSIX locks held by another SQLite connection.
        match std::fs::File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                if !meta.is_file() {
                    return Err("Expected a regular database file".into());
                }
                if meta.permissions().mode() & 0o777 != 0o600 {
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                        .map_err(|e| e.to_string())?;
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Connection::open(path).map_err(|e| e.to_string())
}
