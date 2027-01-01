use crate::{
    App, Mode, Source,
    eq::{Band, Custom, Fx, Settings},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
pub struct Preferences {
    #[serde(default)]
    pub bindings: crate::transport::Bindings,
    #[serde(default)]
    pub monitor_sink: String,
    #[serde(default)]
    pub shortcuts: std::collections::BTreeMap<String, String>,
    pub light: bool,
    #[serde(default = "crate::theme::default_accent")]
    pub accent: [u8; 3],
    #[serde(default)]
    pub continuous_meters: bool,
    #[serde(default = "enabled")]
    pub peak_hold: bool,
    pub midi: bool,
    pub auto_eq: bool,
    pub restore_mic: bool,
    #[serde(default)]
    pub default_mic: bool,
    #[serde(default)]
    pub compact: bool,
    #[serde(default)]
    pub expanded: bool,
    #[serde(default)]
    pub reduced_motion: bool,
    #[serde(default = "default_motion_speed")]
    pub motion_speed: u16,
    #[serde(default)]
    pub fine: bool,
    #[serde(default = "enabled")]
    pub background: bool,
}
fn default_motion_speed() -> u16 {
    125
}

fn enabled() -> bool {
    true
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            light: false,
            midi: true,
            auto_eq: true,
            restore_mic: false,
            default_mic: false,
            accent: crate::theme::default_accent(),
            continuous_meters: false,
            peak_hold: true,
            compact: false,
            expanded: true,
            reduced_motion: false,
            motion_speed: default_motion_speed(),
            fine: false,
            background: true,
            bindings: Default::default(),
            monitor_sink: String::new(),
            shortcuts: Default::default(),
        }
    }
}
#[derive(Serialize, Deserialize, PartialEq, Debug)]

struct Snapshot {
    prefs: Preferences,
    mode: Mode,
    eq: Settings,
    mic: Settings,
    #[serde(default)]
    eq_custom: Custom,
    #[serde(default)]
    mic_custom: Custom,
    input: String,
    mic_on: bool,
    #[serde(default)]
    mic_channel: crate::output::MicChannel,
    selected: usize,
    mic_selected: usize,
    #[serde(default)]
    mic_fx: bool,
    #[serde(default)]
    channels: Vec<(String, String)>,
    #[serde(default)]
    mix: crate::mixer::MixState,
}
impl Snapshot {
    fn from_app(app: &App) -> Self {
        Self {
            prefs: app.session.prefs.clone(),
            mode: app.mode,
            eq: app.eq.settings.clone(),
            mic: app.mic.settings.clone(),
            eq_custom: app.eq.custom.clone(),
            mic_custom: app.mic.custom.clone(),
            input: app.mix.input.clone(),
            mic_on: app.mic_output.is_some() || app.session.mic_retry.is_some(),
            mic_channel: app.session.mic_channel,
            selected: app.eq.selected,
            mic_selected: app.mic.selected,
            mic_fx: app.session.mic_fx,
            channels: app.mix.bindings(),
            mix: app.mix.state.clone(),
        }
    }
}
pub struct Session {
    pub soundpad: crate::soundpad::Board,
    pub matrix: crate::matrix::Manager,
    pub notices: crate::notices::Center,
    pub mic_fx: bool,
    pub mic_channel: crate::output::MicChannel,
    pub prefs: Preferences,
    pub settings_open: bool,
    pub quit: bool,
    pub unfocused: bool,
    pub autostart: bool,
    pub no_midi: bool,
    pub next_audio: Instant,
    pub mic_retry: Option<Instant>,
    pub next_default_mic: Instant,
    pub audio_error: String,
    pub preview: crate::preview::Preview,
    root: Option<PathBuf>,
    last: Option<Snapshot>,
    save_at: Instant,
    lock: Option<File>,
    db: Option<rusqlite::Connection>,
    pub profiles: Vec<String>,
    inactive_profiles: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    pub active: String,
    pub draft: String,
    pub settings_tab: usize,
    pub meters: crate::meter::Meters,
    pub analyzer: crate::spectrum::Analyzer,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            soundpad: Default::default(),
            matrix: Default::default(),
            mic_fx: false,
            mic_channel: Default::default(),
            prefs: Preferences::default(),
            settings_open: false,
            quit: false,
            unfocused: false,
            autostart: false,
            no_midi: false,
            next_audio: Instant::now(),
            mic_retry: None,
            next_default_mic: Instant::now(),
            audio_error: String::new(),
            notices: Default::default(),
            preview: Default::default(),
            root: None,
            last: None,
            save_at: Instant::now(),
            lock: None,
            db: None,
            profiles: vec![],
            inactive_profiles: Default::default(),
            active: "Default".into(),
            draft: String::new(),
            settings_tab: 0,
            meters: Default::default(),
            analyzer: Default::default(),
        }
    }
}
fn valid_fx(fx: &Fx) -> bool {
    (0.0..=100.).contains(&fx.denoise)
        && (0.0..=100.).contains(&fx.declick)
        && (100.0..=400.).contains(&fx.mic_gain)
        && (0.0..=250.).contains(&fx.highpass)
        && (1000.0..=20000.).contains(&fx.lowpass)
        && (0.0..=100.).contains(&fx.reverb)
        && (0.2..=6.).contains(&fx.decay)
        && (0.0..=120.).contains(&fx.predelay)
        && (1000.0..=18000.).contains(&fx.damping)
        && (0.0..=150.).contains(&fx.width)
        && (0.0..=200.).contains(&fx.stereo_width)
        && (0.0..=300.).contains(&fx.mono_bass)
        && (-80.0..=0.).contains(&fx.exp_threshold)
        && (1.0..=8.).contains(&fx.exp_ratio)
        && (20.0..=1000.).contains(&fx.exp_release)
        && (-60.0..=0.).contains(&fx.threshold)
        && (1.0..=12.).contains(&fx.ratio)
        && (1.0..=100.).contains(&fx.attack)
        && (20.0..=1000.).contains(&fx.release)
        && (20.0..=1000.).contains(&fx.limit_release)
        && (-12.0..=12.).contains(&fx.makeup)
        && (-12.0..=0.).contains(&fx.ceiling)
}
fn valid_bands(bands: &[Band]) -> bool {
    bands.len() <= crate::eq::MAX_BANDS
        && bands.iter().all(|b| {
            (20.0..=20000.).contains(&b.hz)
                && (-12.0..=12.).contains(&b.gain)
                && (0.2..=10.).contains(&b.q)
        })
}
fn valid(s: &Settings, custom: &Custom) -> bool {
    (0.0..=1.).contains(&s.master)
        && valid_bands(&s.bands)
        && valid_fx(&s.fx)
        && custom.bands.as_ref().is_none_or(|bands| valid_bands(bands))
        && custom.fx.as_ref().is_none_or(valid_fx)
}
fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
fn desktop(exe: &Path) -> String {
    let mut path = String::new();
    for c in exe.to_string_lossy().chars() {
        match c {
            '%' => path.push_str("%%"),
            '\\' => path.push_str(r"\\\\"),
            '"' | '$' | '`' => {
                path.push_str(r"\\");
                path.push(c);
            }
            _ => path.push(c),
        }
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=FaderQ\nExec=\"{path}\" --background\nTerminal=false\n"
    )
}
// Only update entries generated by this executable. Preserve user overrides.
fn upgrade_startup(file: &Path, exe: &Path) -> io::Result<()> {
    let desired = desktop(exe);
    let current = fs::read_to_string(file)?;
    let normalized = current.replace("Name=FaderQ by Maltronic\n", "Name=FaderQ\n");
    if current != desired
        && (normalized == desired || normalized == desired.replace(" --background\n", "\n"))
    {
        atomic(file, desired.as_bytes())?;
    }
    Ok(())
}

impl Session {
    pub fn autostart(&mut self, enabled: bool) -> io::Result<()> {
        let Some(root) = &self.root else {
            return Ok(());
        };
        let path = root.join("autostart/faderq.desktop");
        if enabled {
            atomic(&path, desktop(&std::env::current_exe()?).as_bytes())?;
        } else if path.exists() {
            fs::remove_file(path)?;
        }
        self.autostart = enabled;
        Ok(())
    }
}
impl App {
    pub fn load_session(&mut self) -> Result<(), String> {
        if matches!(self.source, Source::Offline) {
            return Ok(());
        }
        let root = crate::runtime::root().map_err(err)?;
        let dir = root.join("FaderQ");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = File::create(dir.join("session.lock")).map_err(|e| e.to_string())?;
        file.try_lock().map_err(|_| "FaderQ is already running")?;
        self.session.lock = Some(file);
        let desktop_path = root.join("autostart/faderq.desktop");
        self.session.autostart = desktop_path.is_file();
        if self.session.autostart
            && let Ok(exe) = std::env::current_exe()
            && let Err(e) = upgrade_startup(&desktop_path, &exe)
        {
            self.error = e.to_string();
        }
        self.session.root = Some(root);
        let db = open_db(&dir, Snapshot::from_app(self))?;
        let name = db
            .query_row("SELECT active FROM app WHERE id=1", [], |row| {
                row.get::<_, String>(0)
            })
            .map_err(err)?;
        self.session.db = Some(db);
        self.refresh_profiles()?;
        self.activate(&name, true)
    }
    pub(crate) fn output_profile(&self, name: &str) -> Result<Settings, String> {
        let db = self.session.db.as_ref().ok_or("Profiles unavailable")?;
        let data: String = db
            .query_row("SELECT state FROM profiles WHERE name=?1", [name], |r| {
                r.get(0)
            })
            .map_err(err)?;
        let saved = decode_profile(&data).map_err(err)?;
        check(&saved)?;
        Ok(saved.eq)
    }
    fn refresh_profiles(&mut self) -> Result<(), String> {
        let db = self.session.db.as_ref().ok_or("Profiles unavailable")?;
        self.session.profiles = db
            .prepare("SELECT name FROM profiles ORDER BY name COLLATE NOCASE")
            .map_err(err)?
            .query_map([], |r| r.get(0))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        Ok(())
    }
    fn activate(&mut self, name: &str, startup: bool) -> Result<(), String> {
        let db = self.session.db.as_ref().ok_or("Profiles unavailable")?;
        let data: String = db
            .query_row("SELECT state FROM profiles WHERE name=?1", [name], |r| {
                r.get(0)
            })
            .map_err(err)?;
        let mut saved = decode_profile(&data).map_err(err)?;
        // Preserve learned shortcuts on upgrade, including global assignments
        // stored outside the mix profile. A clean layout starts in Mute mode.
        if serde_json::from_str::<serde_json::Value>(&data)
            .map_err(err)?
            .pointer("/prefs/bindings/banks")
            .is_none()
        {
            let learned = db
                .query_row(
                    "SELECT json_array_length(state,'$.mappings')>0 FROM midi_learn WHERE id=1",
                    [],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap_or(false);
            let direct = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM soundpad,
                   json_each(coalesce(json_extract(state,'$.pads'),state)) AS pad
                   WHERE json_extract(pad.value,'$.binding') IS NOT NULL)",
                    [],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap_or(false);
            if learned || direct || !saved.prefs.bindings.factory_buttons() {
                saved.prefs.bindings.banks = Default::default();
            }
        }
        check(&saved)?;
        if !startup {
            let enabled = saved.prefs.auto_eq;
            let bindings = std::mem::take(&mut saved.prefs.bindings);
            saved.prefs = self.session.prefs.clone();
            saved.prefs.bindings = bindings;
            saved.prefs.auto_eq = enabled;
            write(db, name, &saved, false)?;
            self.session.matrix.stop();
            self.mix.release();
            self.session.inactive_profiles.insert(
                self.session.active.clone(),
                std::mem::take(&mut self.mix.dismissed),
            );
        }
        self.session.active = name.into();
        self.session.last = None;
        self.session.preview.stop();
        self.session.meters = Default::default();
        let same_input = self.mix.input == saved.input;
        if !same_input || !saved.mic_on {
            self.mic_output = None;
        }
        self.eq.settings = saved.eq;
        self.mic.settings = saved.mic;
        self.eq.custom = saved.eq_custom;
        self.mic.custom = saved.mic_custom;
        self.eq.editor = true;
        self.mic.editor = true;
        self.eq.selected = saved.selected;
        self.mic.selected = saved.mic_selected;
        self.eq.scroll = Default::default();
        self.mic.scroll = Default::default();
        self.eq.sync_bands();
        self.mic.sync_bands();
        self.session.prefs = saved.prefs;
        self.mode = saved.mode;
        self.session.mic_fx = saved.mic_fx;
        self.session.mic_channel = saved.mic_channel;
        self.mix.input = saved.input;
        self.mix.restore(saved.channels);
        self.mix.pan_target = None;
        self.mix.state = saved.mix;
        if matches!(self.source, crate::Source::Device(_)) {
            if startup && std::env::var_os("FADERQ_RECOVERED").is_some() {
                self.mix.resume_profile(Default::default());
            } else if let Some(dismissed) = self.session.inactive_profiles.remove(name) {
                self.mix.resume_profile(dismissed);
            } else {
                self.mix.begin_session(
                    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                        .unwrap_or_default()
                        .trim()
                        .to_owned(),
                );
            }
        }
        self.reset_pickup();
        self.session.audio_error.clear();
        self.session.next_audio = Instant::now();
        self.session.mic_retry = (saved.mic_on
            && self.session.prefs.restore_mic
            && self.mic_output.is_none()
            && !self.mix.input.is_empty())
        .then(Instant::now);
        self.session.next_default_mic = Instant::now();
        Ok(())
    }
    pub fn switch_profile(&mut self, name: &str) -> Result<(), String> {
        self.persist()?;
        self.activate(name, false)?;
        self.session.notices.info(format!(
            "{} · {name}",
            crate::i18n::t("Profile loaded", "Профиль загружен")
        ));
        Ok(())
    }
    pub fn edit_profile(&mut self, action: &str, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
            return Err("Use 1–40 characters.".into());
        }
        self.persist()?;
        let mut fresh = Snapshot::from_app(self);
        if action == "New" {
            fresh.eq = self.eq.flat();
            fresh.mic = self.mic.flat();
            fresh.eq_custom = Custom::default();
            fresh.mic_custom = Custom::default();
            fresh.mix = Default::default();
            fresh.channels.clear();
            fresh.prefs.bindings.banks.faders = 0;
            fresh.mic_on = false;
            fresh.mic_channel = Default::default();
            fresh.selected = 0;
            fresh.mic_selected = 0;
            fresh.mic_fx = false;
            fresh.mode = Mode::Eq;
        }
        let db = self.session.db.as_mut().ok_or("Profiles unavailable")?;
        let tx = db.transaction().map_err(err)?;
        match action {
            "New" => {
                tx.execute(
                    "INSERT INTO profiles(name,state) VALUES(?1,?2)",
                    [name, &serde_json::to_string(&fresh).map_err(err)?],
                )
                .map_err(err)?;
            }
            "Duplicate" => {
                tx.execute(
                    "INSERT INTO profiles(name,state) SELECT ?1,state FROM profiles WHERE name=?2",
                    [name, &self.session.active],
                )
                .map_err(err)?;
                tx.execute("UPDATE app SET active=?1", [name])
                    .map_err(err)?;
            }
            "Rename" => {
                tx.execute(
                    "UPDATE profiles SET name=?1 WHERE name=?2",
                    [name, &self.session.active],
                )
                .map_err(err)?;
            }
            "Delete" if name != self.session.active => {
                tx.execute("DELETE FROM profiles WHERE name=?1", [name])
                    .map_err(err)?;
            }
            _ => return Err("Switch profiles before deleting this one.".into()),
        }
        let reference_change = match action {
            "Rename" if name != self.session.active => Some((self.session.active.as_str(), name)),
            "Delete" => Some((name, "")), // Removing the key would select Live instead of Direct.
            _ => None,
        };
        if let Some((old, new)) = reference_change {
            // Patch only matching outputs. Output keys are arbitrary strings, not JSON paths.
            tx.execute(
                "UPDATE profiles SET state=json_replace(state, '$.mix.matrix.profiles',
                    json_patch(json_extract(state, '$.mix.matrix.profiles'), (
                        SELECT json_group_object(key, ?2)
                        FROM json_each(state, '$.mix.matrix.profiles') WHERE value=?1
                    )))
                 WHERE json_type(state, '$.mix.matrix.profiles')='object'
                   AND EXISTS (SELECT 1 FROM json_each(state, '$.mix.matrix.profiles') WHERE value=?1)",
                [old, new],
            )
            .map_err(err)?;
        }
        tx.commit().map_err(err)?;
        if action == "Delete" {
            self.session.inactive_profiles.remove(name);
        }
        if let Some((old, new)) = reference_change {
            for mix in std::iter::once(&mut self.mix.state)
                .chain(self.session.last.as_mut().map(|saved| &mut saved.mix))
            {
                for profile in mix.matrix.profiles.values_mut() {
                    if profile == old {
                        new.clone_into(profile);
                    }
                }
            }
        }
        if action == "New" {
            self.activate(name, false)?;
        }
        if action != "Delete" {
            self.session.active = name.into();
        }
        let event = match action {
            "Delete" => crate::i18n::t("Profile deleted", "Профиль удалён"),
            "Rename" => crate::i18n::t("Profile renamed", "Профиль переименован"),
            "Duplicate" => crate::i18n::t("Profile copied", "Профиль скопирован"),
            _ => crate::i18n::t("Profile created", "Профиль создан"),
        };
        self.session.notices.info(format!("{event} · {name}"));
        self.refresh_profiles()
    }
    pub(crate) fn persist(&mut self) -> Result<(), String> {
        let Some(db) = &self.session.db else {
            return Ok(());
        };
        let data = Snapshot::from_app(self);
        if self.session.last.as_ref() != Some(&data) {
            write(db, &self.session.active, &data, false)?;
            self.session.last = Some(data);
        }
        Ok(())
    }
    pub fn save_session(&mut self, force: bool) {
        if !force && Instant::now() < self.session.save_at {
            return;
        }
        self.session.save_at = Instant::now() + Duration::from_millis(450);
        if let Err(e) = self.persist() {
            self.error = e;
        }
    }
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
// Through alpha.10 both dynamics stages used the compressor release.
fn decode_profile(data: &str) -> serde_json::Result<Snapshot> {
    let mut profile: serde_json::Value = serde_json::from_str(data)?;
    for key in ["eq", "mic", "eq_custom", "mic_custom"] {
        if let Some(fx) = profile
            .get_mut(key)
            .and_then(|v| v.get_mut("fx"))
            .and_then(|v| v.as_object_mut())
            && let Some(release) = fx.get("release").cloned()
        {
            fx.entry("limit_release").or_insert(release);
        }
    }
    serde_json::from_value(profile)
}

fn check(s: &Snapshot) -> Result<(), String> {
    let count = if s.channels.is_empty() {
        crate::mixer::DEFAULT_CHANNELS
    } else {
        s.channels.len() - 1
    };
    if !valid(&s.eq, &s.eq_custom)
        || !valid(&s.mic, &s.mic_custom)
        || s.mix
            .levels
            .values()
            .any(|v| !(0.0..=crate::scale::level(1., false)).contains(v))
        || s.mix.pans.values().any(|v| !(-1.0..=1.0).contains(v))
        || !(1..=crate::mixer::MAX_CHANNELS).contains(&count)
        || s.mix.empty.iter().any(|&i| i >= count)
    {
        return Err("Invalid profile data".into());
    }
    Ok(())
}
fn write(
    db: &rusqlite::Connection,
    name: &str,
    data: &Snapshot,
    initial: bool,
) -> Result<(), String> {
    let tx = db.unchecked_transaction().map_err(err)?;
    let state = serde_json::to_string(data).map_err(err)?;
    let sql = if initial {
        "INSERT INTO profiles(name,state) VALUES(?1,?2)"
    } else {
        "UPDATE profiles SET state=?2 WHERE name=?1"
    };
    if tx.execute(sql, [name, &state]).map_err(err)? != 1 {
        return Err("Missing profile".into());
    }
    tx.execute("INSERT INTO app(id,active) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET active=excluded.active",[name]).map_err(err)?;
    tx.commit().map_err(err)
}
fn open_db(dir: &Path, mut initial: Snapshot) -> Result<rusqlite::Connection, String> {
    let path = dir.join("sound.db");
    let file = File::options()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(err)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(err)?;
    }
    let db = rusqlite::Connection::open(path).map_err(err)?;
    db.execute_batch("PRAGMA foreign_keys=ON;").map_err(err)?;
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(err)?;
    if version < 2 {
        let tx = db.unchecked_transaction().map_err(err)?;
        match version {
            0 => tx.execute_batch(
                "CREATE TABLE profiles(name TEXT PRIMARY KEY NOT NULL CHECK(length(name) BETWEEN 1 AND 40),state TEXT NOT NULL CHECK(json_valid(state))) STRICT;
                 CREATE TABLE app(id INTEGER PRIMARY KEY CHECK(id=1),active TEXT NOT NULL REFERENCES profiles(name) ON UPDATE CASCADE) STRICT;",
            ),
            // The active curve and effects stay in place until the first preset change.
            1 => tx.execute_batch(
                "UPDATE profiles SET state=json_insert(state,
                    '$.eq_custom', json('{}'), '$.mic_custom', json('{}'))",
            ),
            _ => return Err("Invalid database version.".into()),
        }
        .map_err(err)?;
        tx.pragma_update(None, "user_version", 2).map_err(err)?;
        tx.commit().map_err(err)?;
    } else if version > 2 {
        return Err("This database needs a newer version.".into());
    }
    if !db
        .query_row("SELECT EXISTS(SELECT 1 FROM app)", [], |r| {
            r.get::<_, bool>(0)
        })
        .map_err(err)?
    {
        let path = dir.join("session.json");
        if path.try_exists().map_err(err)? {
            initial = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
        }
        let path = dir.join("mixer.json");
        if path.try_exists().map_err(err)? {
            initial.channels =
                serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
        }
        check(&initial)?;
        write(&db, "Default", &initial, true)?;
    }
    Ok(db)
}
