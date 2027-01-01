use crate::i18n::t;
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::Arc,
};
use symphonia::{
    core::{
        common::Limit,
        formats::{TrackType, probe::Hint},
        io::MediaSourceStream,
        meta::MetadataOptions,
    },
    default::{get_codecs, get_probe},
};
use tempfile::TempPath;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const RATE: usize = 48_000;
const MAX_SECONDS: usize = 120;

#[derive(Debug, Clone)]
pub struct Clip {
    pub id: i64,
    pub name: String,
    pub seconds: f32,
    pub factory: u32,
}

fn library_error(err: impl std::fmt::Display) -> String {
    format!(
        "{} · {err}",
        t("Clip library error", "Ошибка библиотеки звуков")
    )
}

fn data_dir() -> io::Result<PathBuf> {
    Ok(crate::runtime::root()?.join("FaderQ"))
}

fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::other("Expected a real directory"));
    }
    Ok(())
}

pub fn folder() -> Result<PathBuf, String> {
    let dir = data_dir().map_err(library_error)?;
    ensure_dir(&dir).map_err(library_error)?;
    let sounds = dir.join("Sounds");
    ensure_dir(&sounds).map_err(library_error)?;
    Ok(sounds)
}

// Pin the directory for file operations, including cleanup after a failed transaction.
struct Sounds(File);

impl Sounds {
    fn open(path: &Path) -> io::Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_dir() {
            return Err(io::Error::other("Refusing linked Sounds directory"));
        }
        let file = File::open(path)?;
        let opened = file.metadata()?;
        if (opened.dev(), opened.ino()) != (meta.dev(), meta.ino()) {
            return Err(io::Error::other("Sounds directory changed"));
        }
        Ok(Self(file))
    }

    fn path(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.0.as_raw_fd()))
    }

    fn write(&self, name: &str, ext: &str, bytes: &[u8]) -> io::Result<TempPath> {
        let stem: String = name
            .chars()
            .take(48)
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let stem = stem.trim();
        let stem = if stem.is_empty() { "Clip" } else { stem };
        let mut file = tempfile::Builder::new()
            .prefix(&format!("{stem}-"))
            .suffix(&format!(".{ext}"))
            .rand_bytes(12)
            .tempfile_in(self.path())?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        self.0.sync_all()?;
        Ok(file.into_temp_path())
    }

    fn read(&self, filename: &str) -> io::Result<Vec<u8>> {
        if Path::new(filename).file_name().and_then(|n| n.to_str()) != Some(filename) {
            return Err(io::Error::other("Invalid clip filename"));
        }
        let path = self.path().join(filename);
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid clip file",
            ));
        }
        let file = File::open(path)?;
        let opened = file.metadata()?;
        if (opened.dev(), opened.ino()) != (meta.dev(), meta.ino()) {
            return Err(io::Error::other("Clip file changed"));
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("Clip too large"));
        }
        Ok(bytes)
    }

    fn remove(&self, filename: &str, digest: &str) -> io::Result<()> {
        match self.read(filename) {
            Ok(bytes) if checksum(&bytes) == digest => fs::remove_file(self.path().join(filename)),
            Ok(_) => Ok(()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                ) =>
            {
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

fn checksum(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn filename(path: &Path) -> &str {
    path.file_name().unwrap().to_str().unwrap()
}

fn extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"RIFF") || bytes.starts_with(b"RF64") {
        "wav"
    } else if bytes.starts_with(b"FORM") {
        "aiff"
    } else if bytes.starts_with(b"fLaC") {
        "flac"
    } else if bytes.starts_with(b"OggS") {
        "ogg"
    } else if bytes.get(4..8) == Some(b"ftyp") {
        "m4a"
    } else if bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xf6 == 0xf0 {
        "aac"
    } else {
        "mp3"
    }
}

fn has_column(db: &Connection, column: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('clips') WHERE name=?1)",
        [column],
        |row| row.get(0),
    )
}

// SHA-256 of the original kit-v2 and legacy WAV exports. IDs are independent
// of the current pad layout and of changes to the synthesizers.
#[rustfmt::skip]
const ORIGINALS: [(u32, &str, &str); 24] = [
    (1, "Drums · Kick", "de77715f3a0b3f38848ad64bdb5b99cff7f4122591f0704ca7b468f11497cd85"),
    (2, "Drums · Snare", "317b5655358e358ecbe1aeac4206fa3d86ef61fbddf4d47223c493ecdfe0b362"),
    (3, "Drums · Closed Hat", "83f680ef435aa41fd1e04bf0f40d170c526ae82f9f3f24e8ee96e751fa75f078"),
    (4, "Drums · Open Hat", "83c46dbddedff4b6e035b178ac45b7e3dd7f5e97904ab9bf895fc3f9e9fce79a"),
    (5, "Drums · Clap", "789025d09365cf180426da78f86afa0f06ccca87e3556b41abf41560fa05cb3e"),
    (6, "Drums · Low Tom", "db470b2230d438b2b764eaeee906d8c8f56d1b8040131651eaa18f05e3dd7f2b"),
    (7, "Drums · High Tom", "9c4097f4fed61906c27b81b8e6f6c6f911e7c942a3825476eb10932982ef6be9"),
    (8, "Drums · Crash", "a9945206402b03f431e2b08491355662763318e825c6b50a3b7c5da340d150b7"),
    (9, "Drums · Ride", "7f36dda1fdb907b5243eafa87cc2a6a15d924570b1c16805ac0537403421236c"),
    (10, "Meme · Bass Boom", "994a8a2c83748895d4fbd2250f385785f0c69538493bbfd6ad799d2ea3cd2510"),
    (11, "Meme · Fail Trombone", "193b1ddf24b73bd96f02c6eca6800550135c64c35e0a7dcbcd61eb45bd3e240f"),
    (12, "Meme · Record Scratch", "fbc8509ad482b3f16e4f0a625493e3bb0d86ed004955953f48a43407188bde0a"),
    (13, "Meme · Crickets", "c19b6029da83c46803a6240514b668931ea16767a2c00448f27d373439459a9c"),
    (14, "Meme · Glitch", "6d9debd73d0f1c634c7e6a0e92566be7d046be8eca3f408aed9a95b847029271"),
    (15, "Meme · Bonk", "cf1cc7e15c405119af9d2431e1e1ff3c4bf82d84b13c3c33a2530df39deed927"),
    (16, "Meme · Cartoon Spring", "7d484e5055c85c0c8a05ec43746e1cdec4d1a097d52484fe7001e24e2320c197"),
    (17, "Meme · Error Buzzer", "bd6c8336be92577e207e22f37e1a1bb75a3aedbd0ee179fc15c4e0c1afe6d6bd"),
    (18, "Meme · Bubble Pop", "735f7d0680712814ace8ccfb4dcc3750cb5b5ae8f67c0c962526bf65e7d345a6"),
    (101, "Air Sweep", "a07544aa8e3aa7647f1e5abf1bde1e2c7b065719f029727070b542e138ed3422"),
    (102, "Pop", "d5d7b8df479c5fdf95c6da55bfb336de38f18052abe29e0fcca5798054cf24b3"),
    (103, "Dry Rimshot", "2dee7f4013d09f4ea190ff2f5ae7df2af33005db6a9e60cfefec551e7e87885b"),
    (104, "Shutter", "ba2474cf9b985ae2952ae8dabef9832adac1881c8136ffe5d5b32e25736b5271"),
    (105, "Buzzer", "10f43eb63366cd58916691d4a1da6b11c560baf741e7709acbf754c22f1ee05a"),
    (106, "Impact", "d1f34cd275e5492ea2cb2c60fcaf4ec4d9b84309f025201ef8ea798b8958247c"),
];

fn database() -> Result<Connection, String> {
    let sounds = folder()?;
    let path = sounds.with_file_name("sound.db");
    if path.is_symlink() {
        return Err(library_error("Linked database"));
    }
    File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .map_err(library_error)?;
    let mut db = Connection::open(path).map_err(library_error)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS clips (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        seconds REAL NOT NULL,
        filename TEXT NOT NULL,
        digest TEXT NOT NULL,
        factory INTEGER NOT NULL DEFAULT 0
    ) STRICT",
    )
    .map_err(library_error)?;
    if has_column(&db, "source").map_err(library_error)? {
        migrate(&mut db, &sounds)?;
    }
    if !has_column(&db, "factory").map_err(library_error)? {
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(library_error)?;
        if !has_column(&tx, "factory").map_err(library_error)? {
            tx.execute_batch("ALTER TABLE clips ADD COLUMN factory INTEGER NOT NULL DEFAULT 0")
                .map_err(library_error)?;
            // Old exports had no provenance. Adopt at most one exact match per sound.
            // Never run this on later imports or edits, even byte-identical copies.
            for (slot, name, digest) in ORIGINALS {
                tx.execute(
                    "UPDATE clips SET factory=?1 WHERE id=(
                        SELECT min(id) FROM clips WHERE name=?2 AND digest=?3)",
                    params![slot, name, digest],
                )
                .map_err(library_error)?;
            }
        }
        tx.commit().map_err(library_error)?;
    }
    Ok(db)
}

fn migrate(db: &mut Connection, path: &Path) -> Result<(), String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(library_error)?;
    if !has_column(&tx, "source").map_err(library_error)? {
        return Ok(());
    }
    let sounds = Sounds::open(path).map_err(library_error)?;
    let mut files = Vec::new();
    tx.execute_batch(
        "ALTER TABLE clips ADD COLUMN filename TEXT NOT NULL DEFAULT '';
         ALTER TABLE clips ADD COLUMN digest TEXT NOT NULL DEFAULT '';",
    )
    .map_err(library_error)?;
    {
        // Finish the scan before updating rows and load just one original at a time.
        let ids = tx
            .prepare("SELECT id FROM clips")
            .map_err(library_error)?
            .query_map([], |row| row.get::<_, i64>(0))
            .map_err(library_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(library_error)?;
        let mut stmt = tx
            .prepare("SELECT name,source FROM clips WHERE id=?1 AND length(source)<=?2")
            .map_err(library_error)?;
        for id in ids {
            let (name, bytes): (String, Vec<u8>) = stmt
                .query_row(params![id, MAX_BYTES as i64], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .map_err(library_error)?;
            let file = sounds
                .write(&name, extension(&bytes), &bytes)
                .map_err(library_error)?;
            tx.execute(
                "UPDATE clips SET filename=?1,digest=?2 WHERE id=?3",
                params![filename(&file), checksum(&bytes), id],
            )
            .map_err(library_error)?;
            files.push(file);
        }
    }
    tx.execute_batch("ALTER TABLE clips DROP COLUMN source")
        .map_err(library_error)?;
    tx.commit().map_err(library_error)?;
    for mut file in files {
        file.disable_cleanup(true);
    }
    Ok(())
}

pub fn list() -> Result<Vec<Clip>, String> {
    let db = database()?;
    let mut stmt = db
        .prepare("SELECT id,name,seconds,factory FROM clips ORDER BY id")
        .map_err(library_error)?;
    stmt.query_map([], |row| {
        Ok(Clip {
            id: row.get(0)?,
            name: row.get(1)?,
            seconds: row.get(2)?,
            factory: row.get(3)?,
        })
    })
    .map_err(library_error)?
    .collect::<Result<_, _>>()
    .map_err(library_error)
}

pub fn import(path: &Path) -> Result<Clip, String> {
    let read_error = |e| {
        format!(
            "{} · {e}",
            t("Cannot read audio file", "Не удалось прочитать аудиофайл")
        )
    };
    let meta = fs::metadata(path).map_err(read_error)?;
    if !meta.is_file() {
        return Err(t("Select an audio file", "Выберите аудиофайл").into());
    }
    let too_large = t("File exceeds 32 MiB", "Файл больше 32 МиБ");
    if meta.len() > MAX_BYTES {
        return Err(too_large.into());
    }
    let mut source = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .map_err(read_error)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut source)
        .map_err(read_error)?;
    if source.len() as u64 > MAX_BYTES {
        return Err(too_large.into());
    }
    let name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let seconds = read_audio(&source, None)? as f32 / RATE as f32;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty() && e.len() <= 32 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(|| extension(&source));
    store(&name, seconds, ext, &source)
}

fn store(name: &str, seconds: f32, ext: &str, bytes: &[u8]) -> Result<Clip, String> {
    let db = database()?;
    let sounds = Sounds::open(&folder()?).map_err(library_error)?;
    let mut file = sounds.write(name, ext, bytes).map_err(library_error)?;
    db.execute(
        "INSERT INTO clips(name,seconds,filename,digest) VALUES (?1,?2,?3,?4)",
        params![name, seconds, filename(&file), checksum(bytes)],
    )
    .map_err(library_error)?;
    file.disable_cleanup(true);
    Ok(Clip {
        id: db.last_insert_rowid(),
        name: name.into(),
        seconds,
        factory: 0,
    })
}

pub fn save_edit(name: &str, pcm: &[f32]) -> Result<Clip, String> {
    store(
        name,
        pcm.len() as f32 / (2 * RATE) as f32,
        "wav",
        &wav(pcm)?,
    )
}

fn wav(pcm: &[f32]) -> Result<Vec<u8>, String> {
    if pcm.len() > RATE * MAX_SECONDS * 2 {
        return Err(t("Clip exceeds 2 minutes", "Звук длиннее 2 минут").into());
    }
    if pcm.is_empty() || !pcm.len().is_multiple_of(2) {
        return Err(invalid());
    }
    let size = (pcm.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&(RATE as u32).to_le_bytes());
    wav.extend_from_slice(&(RATE as u32 * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    for &sample in pcm {
        if !sample.is_finite() {
            return Err(invalid());
        }
        let value = (sample.clamp(-1., 1.) * 32768.).round() as i16;
        wav.extend_from_slice(&value.to_le_bytes());
    }
    Ok(wav)
}

// Keep new files temporary until the layout and installation marker commit.
pub struct FactoryFiles {
    // Drop temporary /proc/self/fd paths before closing their directory.
    files: Vec<TempPath>,
    sounds: Sounds,
    existing: HashMap<u32, (i64, String, String)>,
}

impl FactoryFiles {
    pub fn open(db: &Connection) -> Result<Self, String> {
        let existing = db
            .prepare("SELECT factory,id,filename,digest FROM clips WHERE factory<>0")
            .map_err(library_error)?
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))
            .map_err(library_error)?
            .collect::<Result<_, _>>()
            .map_err(library_error)?;
        Ok(Self {
            existing,
            sounds: Sounds::open(&folder()?).map_err(library_error)?,
            files: Vec::new(),
        })
    }

    pub fn ensure(
        &mut self,
        db: &Connection,
        slot: u32,
        render: impl FnOnce() -> (String, Vec<f32>),
    ) -> Result<i64, String> {
        let existing = self.existing.remove(&slot);
        if let Some((id, path, digest)) = &existing {
            match self.sounds.read(path) {
                Ok(bytes) if checksum(&bytes) == *digest => return Ok(*id),
                Ok(_) => (),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    ) => {}
                Err(e) => return Err(library_error(e)),
            }
        }
        // Never overwrite or unlink a replaced file. Keep the row ID for pad bindings.
        let (name, pcm) = render();
        let bytes = wav(&pcm)?;
        let file = self
            .sounds
            .write(&name, "wav", &bytes)
            .map_err(library_error)?;
        let seconds = pcm.len() as f32 / (2 * RATE) as f32;
        let digest = checksum(&bytes);
        let id = if let Some((id, ..)) = existing {
            db.execute(
                "UPDATE clips SET seconds=?1,filename=?2,digest=?3 WHERE id=?4",
                params![seconds, filename(&file), digest, id],
            )
            .map_err(library_error)?;
            id
        } else {
            db.execute(
                "INSERT INTO clips(name,seconds,filename,digest,factory) VALUES (?1,?2,?3,?4,?5)",
                params![name, seconds, filename(&file), digest, slot],
            )
            .map_err(library_error)?;
            db.last_insert_rowid()
        };
        self.files.push(file);
        Ok(id)
    }

    pub fn changed(&self) -> bool {
        !self.files.is_empty()
    }

    pub fn keep(mut self) {
        for file in &mut self.files {
            file.disable_cleanup(true);
        }
    }
}

fn entry(db: &Connection, id: i64) -> Result<(String, String), String> {
    db.query_row(
        "SELECT filename,digest FROM clips WHERE id=?1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => t("Clip not found", "Звук не найден").into(),
        _ => library_error(e),
    })
}

pub fn decode(id: i64) -> Result<Arc<[f32]>, String> {
    let (filename, _) = entry(&database()?, id)?;
    let source = Sounds::open(&folder()?)
        .and_then(|s| s.read(&filename))
        .map_err(library_error)?;
    let mut output = Vec::new();
    read_audio(&source, Some(&mut output))?;
    drop(source);
    Ok(output.into())
}

pub fn delete(id: i64) -> Result<(), String> {
    let mut db = database()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(library_error)?;
    let (filename, digest) = entry(&tx, id)?;
    if tx
        .execute("DELETE FROM clips WHERE id=?1 AND factory=0", [id])
        .map_err(library_error)?
        == 0
    {
        return Err(t(
            "Built-in sounds cannot be deleted",
            "Встроенные звуки нельзя удалить",
        )
        .into());
    }
    Sounds::open(&folder()?)
        .and_then(|s| s.remove(&filename, &digest))
        .map_err(library_error)?;
    tx.commit().map_err(library_error)
}

/// Call before removing sound.db, which identifies the managed files.
pub fn purge(dir: &Path) -> io::Result<()> {
    if dir.is_symlink() {
        return Err(io::Error::other("Refusing to purge a linked directory"));
    }
    let path = dir.join("Sounds");
    let sounds = match Sounds::open(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    let db_path = dir.join("sound.db");
    if db_path.try_exists()? {
        let db = Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(io::Error::other)?;
        if has_column(&db, "filename").map_err(io::Error::other)? {
            let mut stmt = db
                .prepare("SELECT filename,digest FROM clips")
                .map_err(io::Error::other)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(io::Error::other)?;
            for row in rows {
                let (name, digest) = row.map_err(io::Error::other)?;
                sounds.remove(&name, &digest)?;
            }
        }
    }
    if fs::read_dir(sounds.path())?.next().is_none() {
        fs::remove_dir(path)?;
    }
    Ok(())
}

fn invalid() -> String {
    t(
        "Unsupported or damaged audio file",
        "Неподдерживаемый или повреждённый аудиофайл",
    )
    .into()
}

// Import validates the whole stream without retaining playback PCM.
fn read_audio(source: &[u8], output: Option<&mut Vec<f32>>) -> Result<usize, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| process(source, output)))
        .map_err(|_| invalid())?
}

fn process(source: &[u8], mut output: Option<&mut Vec<f32>>) -> Result<usize, String> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(source)), Default::default());
    let metadata = MetadataOptions::default()
        .limit_visual_bytes(Limit::Maximum(0))
        .limit_tag_bytes(Limit::Maximum(4096));
    let mut format = get_probe()
        .probe(&Hint::new(), stream, Default::default(), metadata)
        .map_err(|_| invalid())?;
    let track = format.default_track(TrackType::Audio).ok_or_else(invalid)?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(invalid)?;
    let layout_error = t(
        "Only mono and stereo clips are supported",
        "Поддерживаются только моно и стерео",
    );
    if params.channels.as_ref().is_some_and(|c| c.count() > 2) {
        return Err(layout_error.into());
    }
    if params.max_frames_per_packet.is_some_and(|n| n > 262_144) {
        return Err(invalid());
    }
    let mut decoder = get_codecs()
        .make_audio_decoder(params, &Default::default())
        .map_err(|_| invalid())?;
    let mut samples = Vec::<f32>::new();
    let mut rate = 0;
    let mut frames = 0usize;
    let mut previous = [0.0; 2];
    let mut phase = 0;
    while let Some(packet) = format.next_packet().map_err(|_| invalid())? {
        if packet.track_id != id {
            continue;
        }
        let audio = decoder.decode(&packet).map_err(|_| invalid())?;
        let channels = audio.spec().channels().count();
        if !(1..=2).contains(&channels) {
            return Err(layout_error.into());
        }
        let hz = audio.spec().rate() as usize;
        if !(8_000..=192_000).contains(&hz) || (rate != 0 && rate != hz) || audio.frames() > 262_144
        {
            return Err(invalid());
        }
        rate = hz;
        if frames + audio.frames() > MAX_SECONDS * rate {
            return Err(t("Clip exceeds 2 minutes", "Звук длиннее 2 минут").into());
        }
        samples.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut samples);
        if samples.iter().any(|v| !v.is_finite()) {
            return Err(invalid());
        }
        if let Some(out) = &mut output {
            // Carry the fractional source position across packet boundaries.
            for (i, frame) in samples.chunks_exact(channels).enumerate() {
                let current = [frame[0].clamp(-1., 1.), frame[channels - 1].clamp(-1., 1.)];
                if frames + i > 0 {
                    while phase < RATE {
                        let mix = phase as f32 / RATE as f32;
                        for c in 0..2 {
                            out.push(previous[c] + mix * (current[c] - previous[c]));
                        }
                        phase += rate;
                    }
                    phase -= RATE;
                }
                previous = current;
            }
        }
        frames += audio.frames();
    }
    if frames == 0 {
        return Err(invalid());
    }
    let count = (frames * RATE).div_ceil(rate);
    if let Some(out) = output {
        while out.len() < count * 2 {
            out.extend_from_slice(&previous);
        }
    }
    Ok(count)
}
