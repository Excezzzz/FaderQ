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
        }
    }
}
#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[cfg_attr(test, derive(Clone))]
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
            mic_on: app.mic_output.is_some(),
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
    pub audio_error: String,
    pub preview: crate::preview::Preview,
    root: Option<PathBuf>,
    last: Option<Snapshot>,
    save_at: Instant,
    lock: Option<File>,
    db: Option<rusqlite::Connection>,
    pub profiles: Vec<String>,
    pub active: String,
    pub draft: String,
    pub settings_tab: usize,
    pub meters: crate::meter::Meters,
    pub analyzer: crate::spectrum::Analyzer,
}
impl Default for Session {
    fn default() -> Self {
        Self {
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
            audio_error: String::new(),
            notices: Default::default(),
            preview: Default::default(),
            root: None,
            last: None,
            save_at: Instant::now(),
            lock: None,
            db: None,
            profiles: vec![],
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
        if matches!(self.source, Source::Replay(_)) {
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
        check(&saved)?;
        if !startup {
            let enabled = saved.prefs.auto_eq;
            saved.prefs = self.session.prefs.clone();
            saved.prefs.auto_eq = enabled;
            write(db, name, &saved, false)?;
            self.session.matrix.stop();
            self.mix.release();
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
        self.reset_pickup();
        self.session.audio_error.clear();
        self.session.next_audio = Instant::now();
        if saved.mic_on && self.session.prefs.restore_mic && self.mic_output.is_none() {
            self.mix.refresh_sync(true);
            if self.mix.inputs.iter().any(|(id, _)| id == &self.mix.input) {
                match crate::output::Output::microphone(
                    &self.mic.settings,
                    &self.mix.input,
                    saved.mic_channel,
                ) {
                    Ok(out) => self.mic_output = Some(out),
                    Err(e) => self.error = e,
                }
            } else {
                self.error = "Saved microphone unavailable. No other input was selected.".into();
            }
        }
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{effects, zoom};

    fn test_app() -> App {
        let profile = crate::zoom::profile();
        App {
            transport: Default::default(),
            session: Default::default(),
            eq: crate::eq::Eq::new(&crate::zoom::FREQ),
            mic: crate::eq::Eq::new(&crate::zoom::MIC_FREQ),
            mix: crate::mixer::Mixer::new(zoom::FREQ.len(), false),
            output: None,
            mic_output: None,
            error: String::new(),
            mode: Mode::Eq,
            journal: false,
            state: crate::Monitor::new(&profile),
            profile,
            source: Source::Replay(Default::default()),
            status: String::new(),
            next: Instant::now(),
        }
    }

    #[test]
    fn matrix_profile_references_follow_rename_and_become_direct_on_delete() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.session.db = Some(open_db(dir.path(), Snapshot::from_app(&app)).unwrap());
        let mut expected = std::collections::BTreeMap::from([
            ("out.1".to_owned(), "Target".to_owned()),
            ("out[2]".to_owned(), "Target".to_owned()),
            ("direct".to_owned(), String::new()),
            ("other".to_owned(), "Default".to_owned()),
        ]);
        app.mix.state.matrix.profiles = expected.clone();
        app.edit_profile("Duplicate", "Target").unwrap();
        app.edit_profile("Duplicate", "Saved").unwrap();
        app.switch_profile("Target").unwrap();
        let db = app.session.db.as_ref().unwrap();
        db.execute_batch(
            r#"UPDATE profiles SET state=json_set(state,'$.future','Target') WHERE name='Saved';
             INSERT INTO profiles VALUES('Legacy','{  "extra": 42 }');"#,
        )
        .unwrap();
        for (action, name, replacement) in
            [("Rename", "Studio", "Studio"), ("Delete", "Studio", "")]
        {
            if action == "Delete" {
                app.switch_profile("Default").unwrap();
            }
            app.edit_profile(action, name).unwrap();
            for key in ["out.1", "out[2]"] {
                replacement.clone_into(expected.get_mut(key).unwrap());
            }
            assert_eq!(app.mix.state.matrix.profiles, expected);
            assert_eq!(
                app.session.last.as_ref().unwrap().mix.matrix.profiles,
                expected
            );
            let db = app.session.db.as_ref().unwrap();
            for profile in ["Default", "Saved", &app.session.active] {
                let state: String = db
                    .query_row(
                        "SELECT state FROM profiles WHERE name=?1",
                        [profile],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(
                    decode_profile(&state).unwrap().mix.matrix.profiles,
                    expected
                );
                if profile == "Saved" {
                    assert_eq!(
                        serde_json::from_str::<serde_json::Value>(&state).unwrap()["future"],
                        "Target"
                    );
                }
            }
            let legacy: String = db
                .query_row(
                    "SELECT state FROM profiles WHERE name='Legacy'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(legacy, r#"{  "extra": 42 }"#);
        }
    }

    #[test]
    fn matrix_profile_reference_failure_rolls_back_profile_edit() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.mix
            .state
            .matrix
            .profiles
            .insert("out".into(), "Default".into());
        app.session.db = Some(open_db(dir.path(), Snapshot::from_app(&app)).unwrap());
        app.persist().unwrap();
        app.session
            .db
            .as_ref()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER reject_update BEFORE UPDATE OF state ON profiles
             BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
            )
            .unwrap();
        assert!(
            app.edit_profile("Rename", "Studio")
                .unwrap_err()
                .contains("blocked")
        );
        assert_eq!(app.session.active, "Default");
        assert_eq!(app.mix.state.matrix.profiles["out"], "Default");
        assert_eq!(
            app.session.last.as_ref().unwrap().mix.matrix.profiles["out"],
            "Default"
        );
        assert!(app.output_profile("Default").is_ok());
        assert!(app.output_profile("Studio").is_err());
    }

    #[test]
    fn background_faders_take_over_immediately_and_profile_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.session.db = Some(open_db(dir.path(), Snapshot::from_app(&app)).unwrap());
        app.mix.demo();
        app.switch(Mode::Mix);
        let master = app.mix.channel_count();
        let initial = [app.mix.strips[0].level, app.mix.strips[master].level];
        for status in [0xe0, 0xe8] {
            app.receive(&[status, 0, 4]);
        }
        assert_eq!(
            [app.mix.strips[0].level, app.mix.strips[master].level],
            initial
        );
        app.focused(false);
        for status in [0xe0, 0xe8] {
            app.receive(&[status, 0, 8]);
        }
        let position = 1024. / 16383.;
        let level = crate::scale::level(position, false);
        assert_eq!(app.mix.strips[0].level, level);
        assert_eq!(
            app.mix.strips[master].level,
            crate::scale::level(position, true)
        );
        app.focused(true);
        // An external level change leaves the hardware below the target.
        app.mix.strips[0].level = 0.75;
        app.receive(&[0xe0, 0, 10]);
        app.receive(&[0xe0, 0, 12]);
        assert_eq!(app.mix.strips[0].level, 0.75);
        app.focused(false);
        app.mix.pan(0, 0.3);
        app.mix.mute(0);
        app.mix.set_auto(0, false);
        app.save_session(true);
        assert!(app.error.is_empty());
        drop(app);
        let mut loaded = test_app();
        loaded.session.db = Some(open_db(dir.path(), Snapshot::from_app(&loaded)).unwrap());
        loaded.activate("Default", true).unwrap();
        assert_eq!(loaded.mix.state.levels["Browser"], level);
        assert_eq!(loaded.mix.state.pans["Browser"], 0.3);
        assert!(loaded.mix.state.mutes["Browser"]);
        assert!(!loaded.mix.is_auto(0));
    }
    #[test]
    fn migrate_v1_and_recall_custom_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.eq.settings.bands[1].gain = 2.3;
        app.mic.settings.bands[2].q = 4.1;
        app.eq.settings.fx.reverb = 15.;
        app.mic.settings.fx.denoise = 62.;
        app.eq.settings.master = 0.3;
        app.mic.settings.bypass = true;
        let original = Snapshot::from_app(&app);
        {
            let db = open_db(dir.path(), Snapshot::from_app(&app)).unwrap();
            db.execute_batch(
                "UPDATE profiles SET state=json_remove(state,'$.eq_custom','$.mic_custom');
                 INSERT INTO profiles SELECT 'Other',state FROM profiles;
                 PRAGMA user_version=1;",
            )
            .unwrap();
        }
        let mut app = test_app();
        let db = open_db(dir.path(), Snapshot::from_app(&app)).unwrap();
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 2);
        let migrated: i64 = db
            .query_row(
                "SELECT count(*) FROM profiles WHERE json_type(state,'$.eq_custom')='object'
                 AND json_type(state,'$.mic_custom')='object'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(migrated, 2);
        app.session.db = Some(db);
        app.activate("Default", true).unwrap();
        assert_eq!(Snapshot::from_app(&app), original);
        app.eq.select_preset(&zoom::PRESETS, Some(1));
        app.mic.select_preset(&zoom::MIC_PRESETS, Some(2));
        effects::select_preset(&mut app.eq, false, Some(4));
        effects::select_preset(&mut app.mic, true, Some(1));
        let factory = Snapshot::from_app(&app);
        app.persist().unwrap();
        drop(app);

        let mut app = test_app();
        app.session.db = Some(open_db(dir.path(), Snapshot::from_app(&app)).unwrap());
        app.activate("Default", true).unwrap();
        assert_eq!(Snapshot::from_app(&app), factory);
        app.edit_profile("Duplicate", "Copy").unwrap();
        app.eq.select_preset(&zoom::PRESETS, None);
        effects::select_preset(&mut app.mic, true, None);
        assert_eq!(app.eq.settings.bands, original.eq.bands);
        assert_eq!(app.eq.settings.fx, factory.eq.fx);
        assert_eq!(app.mic.settings.bands, factory.mic.bands);
        assert_eq!(app.mic.settings.fx, original.mic.fx);
        app.mic.select_preset(&zoom::MIC_PRESETS, None);
        effects::select_preset(&mut app.eq, false, None);
        assert_eq!(app.eq.settings, original.eq);
        assert_eq!(app.mic.settings, original.mic);

        app.eq.settings.bands[1].gain = -7.;
        app.eq.select_preset(&zoom::PRESETS, Some(1));
        app.edit_profile("New", "Clean").unwrap();
        assert_eq!(app.eq.custom, Custom::default());
        assert_eq!(app.mic.custom, Custom::default());
        app.switch_profile("Default").unwrap();
        assert_eq!(Snapshot::from_app(&app), factory);
        app.switch_profile("Copy").unwrap();
        app.eq.select_preset(&zoom::PRESETS, None);
        assert_eq!(app.eq.settings.bands[1].gain, -7.);
    }

    #[test]
    fn legacy_limiter_release() {
        let mut saved = serde_json::to_value(Snapshot::from_app(&test_app())).unwrap();
        saved["eq"]["fx"]["release"] = 250.into();
        saved["eq"]["fx"]
            .as_object_mut()
            .unwrap()
            .remove("limit_release");
        saved["mic"]["fx"]["release"] = 300.into();
        let profile = decode_profile(&saved.to_string()).unwrap();
        assert_eq!(profile.eq.fx.limit_release, 250.);
        assert_eq!(profile.mic.fx.limit_release, 120.);
    }

    #[test]
    fn imaging_and_expander_ranges() {
        let mut fx = Fx::default();
        for (field, min, max) in [
            ("stereo_width", 0., 200.),
            ("mono_bass", 0., 300.),
            ("exp_threshold", -80., 0.),
            ("exp_ratio", 1., 8.),
            ("exp_release", 20., 1000.),
            ("limit_release", 20., 1000.),
        ] {
            for value in [min - 1., min, max, max + 1.] {
                let mut json = serde_json::to_value(fx).unwrap();
                json[field] = serde_json::json!(value);
                let candidate = serde_json::from_value(json).unwrap();
                assert_eq!(valid_fx(&candidate), value == min || value == max);
            }
        }
        fx.exp_ratio = f32::NAN;
        assert!(!valid_fx(&fx));
    }

    #[test]
    fn reject_invalid_custom_before_recall() {
        let mut app = test_app();
        app.eq.custom.bands = Some(vec![app.eq.settings.bands[0]; crate::eq::MAX_BANDS + 1]);
        assert!(check(&Snapshot::from_app(&app)).is_err());
        app.eq.custom.bands = None;
        app.mic.custom.fx = Some(Fx {
            ratio: 0.,
            ..Fx::default()
        });
        assert!(check(&Snapshot::from_app(&app)).is_err());
    }

    #[test]
    fn legacy_protection_does_not_block_deletion_after_custom_recall() {
        let mut app = test_app();
        app.eq.add_band(99., 1.);
        app.mic.add_band(99., 1.);
        app.mic.select_preset(&zoom::PRESETS, Some(0));
        let mut json = serde_json::to_value(Snapshot::from_app(&app)).unwrap();
        for key in ["eq", "mic", "eq_custom", "mic_custom"] {
            json[key]["original"] =
                serde_json::json!([true, true, true, true, true, true, true, true]);
        }
        let saved = decode_profile(&json.to_string()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        app.session.db = Some(open_db(dir.path(), saved).unwrap());
        app.activate("Default", true).unwrap();
        app.mic.select_preset(&zoom::PRESETS, None);
        for eq in [&mut app.eq, &mut app.mic] {
            let extra = eq.settings.bands.iter().position(|b| b.hz == 99.).unwrap();
            assert!(eq.remove_band(extra));
            assert!(eq.remove_band(0));
            assert_eq!(eq.slot(Some(0)), None);
            assert_eq!(eq.slot(Some(1)), Some(0));
        }
    }

    #[test]
    fn variable_bands_and_faders_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let mut saved = Snapshot::from_app(&test_app());
        let band = saved.eq.bands[0];
        let max = crate::eq::MAX_BANDS;
        saved.eq.bands.clear();
        saved.eq.faders = Some(vec![]);
        saved.eq_custom.bands = Some(vec![band; 2]);
        saved.eq_custom.faders = Some(vec![Some(3), None]);
        saved.mic.bands = vec![band; max];
        let mut map = vec![None; max];
        map[max - 1] = Some(2);
        saved.mic.faders = Some(map);
        saved.mic_custom.bands = Some(vec![]);
        saved.mic_custom.faders = Some(vec![]);
        saved.selected = max;
        saved.mic_selected = max;
        drop(open_db(dir.path(), saved.clone()).unwrap());
        let mut app = test_app();
        app.session.db = Some(open_db(dir.path(), Snapshot::from_app(&app)).unwrap());
        app.activate("Default", true).unwrap();
        assert_eq!(app.eq.picked, [false]);
        assert_eq!(app.mic.picked, vec![false; max + 1]);
        saved.selected = 0;
        saved.mic_selected = max - 1;
        assert_eq!(Snapshot::from_app(&app), saved);
        saved.mic.bands.push(band);
        assert!(check(&saved).is_err());
    }

    #[test]
    fn mic_channel_is_local_to_each_profile() {
        use crate::output::MicChannel;
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        let mut legacy = serde_json::to_value(Snapshot::from_app(&app)).unwrap();
        legacy.as_object_mut().unwrap().remove("mic_channel");
        let saved = decode_profile(&legacy.to_string()).unwrap();
        assert_eq!(saved.mic_channel, MicChannel::Stereo);
        app.session.db = Some(open_db(dir.path(), saved).unwrap());
        app.activate("Default", true).unwrap();
        app.session.mic_channel = MicChannel::Right;
        app.edit_profile("New", "Fresh").unwrap();
        assert_eq!(app.session.mic_channel, MicChannel::Stereo);
        app.switch_profile("Default").unwrap();
        assert_eq!(app.session.mic_channel, MicChannel::Right);
    }

    #[test]
    fn channel_count_is_local_to_each_profile() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        app.session.db = Some(open_db(dir.path(), Snapshot::from_app(&app)).unwrap());
        app.activate("Default", true).unwrap();
        app.mix.add_channel();
        app.mix.strips[8].key = "Pinned".into();
        app.mix.strips[9].key = "Output".into();
        app.edit_profile("Duplicate", "Wide").unwrap();
        app.edit_profile("New", "Fresh").unwrap();
        assert_eq!(app.mix.channel_count(), 8);
        app.mix.remove_channel();
        app.switch_profile("Wide").unwrap();
        assert_eq!(app.mix.channel_count(), 9);
        assert_eq!(app.mix.strips[8].key, "Pinned");
        assert_eq!(app.mix.strips[9].key, "Output");
        app.switch_profile("Fresh").unwrap();
        assert_eq!(app.mix.channel_count(), 7);
        let mut bad = Snapshot::from_app(&app);
        bad.channels.truncate(1);
        assert!(check(&bad).is_err());
        bad.channels
            .resize(crate::mixer::MAX_CHANNELS + 2, Default::default());
        assert!(check(&bad).is_err());
    }

    #[test]
    fn import_and_switch_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = test_app();
        let mut legacy = Snapshot::from_app(&app);
        legacy.eq.master = 0.7;
        legacy.channels[2] = ("test".into(), "Example".into());
        fs::write(
            dir.path().join("mixer.json"),
            serde_json::to_vec(&legacy.channels).unwrap(),
        )
        .unwrap();
        let mut json = serde_json::to_value(&legacy).unwrap();
        json.as_object_mut().unwrap().remove("channels");
        json.as_object_mut().unwrap().remove("mix");
        json.as_object_mut().unwrap().remove("eq_custom");
        json.as_object_mut().unwrap().remove("mic_custom");
        fs::write(dir.path().join("session.json"), json.to_string()).unwrap();
        app.session.db = Some(open_db(dir.path(), Snapshot::from_app(&app)).unwrap());
        app.activate("Default", true).unwrap();
        assert_eq!(Snapshot::from_app(&app), legacy);
        app.edit_profile("Duplicate", "Voice").unwrap();
        app.eq.settings.master = 0.33;
        app.eq.settings.fx.reverb = 37.;
        app.mic.settings.fx.lowpass = 13200.;
        app.mic.settings.muted = true;
        app.mix.state.mutes.insert("test".into(), true);
        app.edit_profile("Rename", "Chat").unwrap();
        assert!(app.edit_profile("Rename", "Default").is_err());
        app.switch_profile("Default").unwrap();
        assert_eq!(Snapshot::from_app(&app), legacy);
        app.switch_profile("Chat").unwrap();
        assert_eq!(app.eq.settings.master, 0.33);
        assert_eq!(app.eq.settings.fx.reverb, 37.);
        assert_eq!(app.mic.settings.fx.lowpass, 13200.);
        assert!(app.mic.settings.muted && app.mix.state.mutes["test"]);
        assert!(app.edit_profile("Delete", "Chat").is_err());
        app.edit_profile("Delete", "Default").unwrap();
        app.session.db = None;
        app.session.db = Some(open_db(dir.path(), legacy).unwrap());
        app.refresh_profiles().unwrap();
        assert_eq!(app.session.profiles, ["Chat"]);
        app.eq.settings.bands[0].gain = 4.;
        app.edit_profile("New", "Clean").unwrap();
        assert_eq!(app.eq.settings, app.eq.flat());
        app.switch_profile("Chat").unwrap();
        assert_eq!(app.eq.settings.bands[0].gain, 4.);
    }
    #[test]
    fn legacy_motion_speed_and_round_trip() {
        let mut data = serde_json::to_value(super::Preferences::default()).unwrap();
        data.as_object_mut().unwrap().remove("motion_speed");
        let mut prefs: super::Preferences = serde_json::from_value(data).unwrap();
        assert_eq!(prefs.motion_speed, 125);
        prefs.motion_speed = 175;
        assert_eq!(
            serde_json::from_value::<super::Preferences>(serde_json::to_value(&prefs).unwrap())
                .unwrap(),
            prefs
        );
    }
    #[test]
    fn settings_round_trip() {
        let mut eq = crate::eq::Eq::new(&crate::zoom::FREQ);
        eq.settings.bands[2].gain = -5.7;
        let prefs = super::Preferences {
            light: true,
            midi: false,
            auto_eq: true,
            restore_mic: false,
            default_mic: false,
            accent: crate::theme::default_accent(),
            continuous_meters: false,
            peak_hold: true,
            compact: false,
            expanded: true,
            reduced_motion: false,
            motion_speed: 175,
            fine: false,
            background: true,
            bindings: Default::default(),
        };
        let saved = super::Snapshot {
            prefs,
            mode: crate::Mode::Mix,
            eq: eq.settings.clone(),
            mic: crate::eq::Eq::new(&crate::zoom::MIC_FREQ).settings,
            eq_custom: Default::default(),
            mic_custom: Default::default(),
            input: "input".into(),
            mic_on: false,
            mic_channel: crate::output::MicChannel::Right,
            selected: 2,
            mic_selected: 3,
            mic_fx: true,
            channels: vec![],
            mix: Default::default(),
        };
        let bytes = serde_json::to_vec(&saved).unwrap();
        assert_eq!(saved, serde_json::from_slice(&bytes).unwrap());
        assert!(super::valid(&saved.eq, &saved.eq_custom));
        eq.settings.bands[0].q = 0.;
        assert!(!super::valid(&eq.settings, &saved.eq_custom));
    }
    #[test]
    fn upgrade_legacy_startup_preserves_custom_commands() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("faderq.desktop");
        let exe = dir.path().join("Test Home/faderq");
        let entry = super::desktop(&exe);
        let old = entry.replace("Name=FaderQ\n", "Name=FaderQ by Maltronic\n");
        for legacy in [
            &old,
            &old.replace(" --background", ""),
            &entry.replace(" --background", ""),
        ] {
            std::fs::write(&file, legacy).unwrap();
            super::upgrade_startup(&file, &exe).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), entry);
        }
        let custom = old.replace("--background", "--no-midi");
        std::fs::write(&file, &custom).unwrap();
        super::upgrade_startup(&file, &exe).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), custom);
    }

    #[test]
    fn autostart_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = super::Session {
            root: Some(dir.path().into()),
            ..Default::default()
        };
        s.autostart(true).unwrap();
        let file = dir.path().join("autostart/faderq.desktop");
        assert!(std::fs::read_to_string(&file).unwrap().contains("Exec=\""));
        s.autostart(false).unwrap();
        assert!(!file.exists());
    }
}
