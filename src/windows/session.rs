use crate::i18n::t;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AppLock {
    pub key: String,
    pub name: String,
}
pub type Locks = std::collections::BTreeMap<usize, AppLock>;

pub const DEFAULT_STRIPS: usize = 8;
pub const MAX_STRIPS: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Preferences {
    pub light: bool,
    pub accent: [u8; 3],
    pub reduced_motion: bool,
    pub motion_speed: u16,
    pub background: bool,
    pub midi: bool,
    pub app_strips: usize,
    pub locks: Locks,
    pub shortcuts: std::collections::BTreeMap<String, u16>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            light: false,
            accent: crate::theme::default_accent(),
            reduced_motion: false,
            motion_speed: 125,
            background: true,
            midi: true,
            app_strips: DEFAULT_STRIPS,
            locks: Locks::new(),
            shortcuts: Default::default(),
        }
    }
}
fn db() -> Result<Connection, String> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(t(
        "LOCALAPPDATA unavailable",
        "Переменная LOCALAPPDATA недоступна",
    ))?)
    .join("FaderQ");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let conn = Connection::open(dir.join("sound.db")).map_err(|e| e.to_string())?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK(id=1), state TEXT NOT NULL)").map_err(|e|e.to_string())?;
    Ok(conn)
}
impl Preferences {
    pub fn load() -> Self {
        let mut prefs: Self = db()
            .ok()
            .and_then(|db| {
                db.query_row("SELECT state FROM settings WHERE id=1", [], |row| {
                    row.get::<_, String>(0)
                })
                .ok()
            })
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        prefs.app_strips = prefs.app_strips.clamp(1, MAX_STRIPS);
        prefs
    }
    pub fn save(&self) -> Result<(), String> {
        let state = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db()?
            .execute("INSERT OR REPLACE INTO settings VALUES (1,?1)", [state])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}
