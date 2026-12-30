//! Blocking operations for caller-owned workers. Only install downloads code.
//! Trust GitHub's HTTPS release metadata, never a checksum from the asset host.
use serde::Deserialize;
use sha2::{Digest, Sha256};
#[cfg(any(target_os = "linux", test))]
use std::fs;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const REPO: &str = "https://github.com/Excezzzz/FaderQ";
const LATEST: &str = "https://api.github.com/repos/Excezzzz/FaderQ/releases/latest";
const LIMIT: u64 = 128 * 1024 * 1024;
const UNSUPPORTED: &str = "Unsupported installation. Update FaderQ manually from GitHub Releases.";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    metadata: Metadata,
}

#[derive(Clone, Debug, Deserialize)]
struct Metadata {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    state: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

fn version(s: &str) -> Result<[u64; 3], String> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        *n = parts
            .next()
            .and_then(|p| p.parse().ok())
            .ok_or("Invalid release version.")?;
    }
    let [a, b, c] = numbers;
    if format!("{a}.{b}.{c}") != s {
        return Err("Invalid release version.".into());
    }
    Ok(numbers)
}

impl Metadata {
    fn newer(&self, current: &str) -> Result<Option<String>, String> {
        let v = self
            .tag_name
            .strip_prefix('v')
            .ok_or("Invalid release tag.")?;
        let next = version(v)?;
        if self.draft || self.prerelease || self.html_url != format!("{REPO}/releases/tag/v{v}") {
            return Err("Unexpected GitHub release.".into());
        }
        Ok((next > version(current)?).then(|| v.to_owned()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    #[cfg(target_os = "linux")]
    Local,
    #[cfg(target_os = "linux")]
    Arch,
    #[cfg(target_os = "linux")]
    Deb,
    #[cfg(target_os = "linux")]
    Rpm,
    #[cfg(windows)]
    Setup,
}

impl Format {
    fn matches(self, name: &str, v: &str) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Local => name == format!("FaderQ-{v}-linux-x86_64.tar.gz"),
            #[cfg(target_os = "linux")]
            Self::Arch => name
                .strip_prefix(&format!("faderq-{v}-"))
                .and_then(|n| n.strip_suffix("-x86_64.pkg.tar.zst"))
                .is_some_and(|n| {
                    !n.starts_with('0')
                        && !n.is_empty()
                        && n.bytes().all(|b| b.is_ascii_digit())
                        && n.len() <= 10
                }),
            #[cfg(target_os = "linux")]
            Self::Deb => name == format!("faderq_{v}_amd64.deb"),
            #[cfg(target_os = "linux")]
            Self::Rpm => name == format!("faderq-{v}-1.x86_64.rpm"),
            #[cfg(windows)]
            Self::Setup => name == format!("FaderQ-{v}-windows-x86_64-setup.exe"),
        }
    }
}

impl Release {
    fn asset(&self, format: Format) -> Result<(&Asset, &str), String> {
        // version is public for the UI. Bind it back to the original API response.
        if self.metadata.newer(env!("CARGO_PKG_VERSION"))?.as_ref() != Some(&self.version) {
            return Err("Release version mismatch.".into());
        }
        let mut matches = self
            .metadata
            .assets
            .iter()
            .filter(|a| format.matches(&a.name, &self.version));
        let asset = matches.next().ok_or("No matching FaderQ update package.")?;
        let url = format!("{REPO}/releases/download/v{}/{}", self.version, asset.name);
        if matches.next().is_some()
            || asset.state != "uploaded"
            || asset.browser_download_url != url
            || !(1..=LIMIT).contains(&asset.size)
        {
            return Err("Invalid or ambiguous GitHub asset.".into());
        }
        let hash = asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("Missing or invalid GitHub SHA-256 digest.")?;
        Ok((asset, hash))
    }
}

fn error(e: io::Error) -> String {
    e.to_string()
}

fn fetch(url: &str, download: bool, limit: u64, out: &mut impl Write) -> Result<(), String> {
    #[cfg(windows)]
    let mut curl = {
        use std::os::windows::process::CommandExt;
        let root = absolute_env("SystemRoot").ok_or("Missing Windows system directory.")?;
        let mut cmd = Command::new(root.join("System32/curl.exe"));
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        cmd
    };
    #[cfg(not(windows))]
    let mut curl = Command::new("/usr/bin/curl");
    // Disable curlrc before any other option. Never follow redirects for metadata.
    curl.args([
        "-q",
        "--silent",
        "--fail",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--max-time",
        if download { "180" } else { "20" },
        "--user-agent",
        concat!("FaderQ/", env!("CARGO_PKG_VERSION")),
    ]);
    curl.args([
        "--location",
        "--max-redirs",
        if download { "4" } else { "0" },
    ]);
    let mut child = curl
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot start system curl. {e}"))?;
    // Enforce the bound even for chunked responses and older curl versions.
    let copied = io::copy(&mut child.stdout.take().unwrap().take(limit + 1), out);
    if !matches!(copied, Ok(n) if n <= limit) {
        let _ = child.kill();
    }
    let status = child.wait().map_err(error)?;
    if copied.map_err(error)? > limit || !status.success() {
        return Err("GitHub request failed or exceeded its size limit.".into());
    }
    Ok(())
}

pub fn check() -> Result<Option<Release>, String> {
    let mut json = Vec::new();
    fetch(LATEST, false, 2 * 1024 * 1024, &mut json)?;
    let metadata: Metadata =
        serde_json::from_slice(&json).map_err(|_| "Invalid GitHub release data.")?;
    Ok(metadata
        .newer(env!("CARGO_PKG_VERSION"))?
        .map(|version| Release { version, metadata }))
}

fn absolute_env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn verify(path: &Path, size: u64, hash: &str) -> Result<(), String> {
    let mut file = File::open(path).map_err(error)?;
    let mut digest = Sha256::new();
    if io::copy(&mut file, &mut digest).map_err(error)? != size
        || !format!("{:x}", digest.finalize()).eq_ignore_ascii_case(hash)
    {
        return Err("Update size or SHA-256 mismatch.".into());
    }
    Ok(())
}

#[derive(Debug)]
pub enum Installation {
    #[cfg(windows)]
    Setup,
    #[cfg(target_os = "linux")]
    Restart(PathBuf),
}

pub fn install(release: &Release) -> Result<Installation, String> {
    if !cfg!(target_arch = "x86_64") {
        return Err(UNSUPPORTED.into());
    }
    let (format, root) = destination()?;
    #[cfg(target_os = "linux")]
    let launcher = (format != Format::Local)
        .then(|| package_manager(format))
        .transpose()?;
    let (asset, hash) = release.asset(format)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".faderq-update-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let stage = builder.tempdir_in(&root).map_err(error)?;
    let path = stage.path().join(&asset.name);
    fetch(
        &asset.browser_download_url,
        true,
        asset.size,
        &mut File::create_new(&path).map_err(error)?,
    )?;
    verify(&path, asset.size, hash)?;

    #[cfg(target_os = "linux")]
    if format == Format::Local {
        let binary = stage.path().join("faderq");
        extract(&path, &binary, &release.version).map_err(error)?;
        let target = root.join("faderq");
        // A missing dynamic loader or runtime library must leave the working
        // installation intact. --help exits before opening audio or a window.
        let status = Command::new(&binary)
            .arg("--help")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(error)?;
        if !status.success() {
            return Err(crate::i18n::t(
                "The new version cannot run on this system.",
                "Новая версия не запускается в этой системе.",
            )
            .into());
        }
        ensure_running_file(&target)?;
        fs::rename(binary, &target).map_err(error)?;
        return Ok(Installation::Restart(target));
    }

    #[cfg(target_os = "linux")]
    {
        let mut manager = launcher.ok_or(UNSUPPORTED)?;
        let mut child = manager.arg(&path).spawn().map_err(error)?;
        // A GUI frontend can hand the path to another process and exit before
        // the transaction starts. Verify the installed executable itself.
        let target = PathBuf::from("/usr/bin/faderq");
        let mut finished = false;
        for _ in 0..600 {
            if !finished && let Some(status) = child.try_wait().map_err(error)? {
                if !status.success() {
                    break;
                }
                finished = true;
            }
            if replaced_with(&target, &release.version) {
                if !finished {
                    std::thread::spawn(move || child.wait());
                }
                return Ok(Installation::Restart(target));
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if !finished {
            std::thread::spawn(move || child.wait());
        }
        Err(crate::i18n::t(
            "Package installation was not confirmed. FaderQ will keep running.",
            "Установка пакета не подтверждена. FaderQ продолжит работу.",
        )
        .into())
    }
    #[cfg(windows)]
    {
        // Only an explicit in-app update gets the restart arguments. Ordinary
        // Setup and silent deployment keep their normal behavior.
        let mut setup = Command::new(&path);
        setup
            .arg("/S")
            .arg(format!("/FADERQUPDATE={}", std::process::id()));
        if std::env::args_os().any(|a| a == "--no-midi") {
            setup.arg("/NOMIDI");
        }
        // The installer and the new instance inherit this private directory.
        setup.env("FADERQ_UPDATE_STAGE", stage.path());
        let mut child = setup.spawn().map_err(error)?;
        std::thread::spawn(move || {
            let _ = child.wait();
            drop(stage);
        });
        Ok(Installation::Setup)
    }
}

#[cfg(windows)]
pub fn cleanup_setup() {
    // The old instance exits before Setup can replace it. The new instance
    // removes just this release's installer after Windows unlocks the file.
    let Some(dir) = absolute_env("FADERQ_UPDATE_STAGE") else {
        return;
    };
    let Some(local) = absolute_env("LOCALAPPDATA") else {
        return;
    };
    if dir.parent() != Some(local.join("Temp").as_path())
        || !dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|s| s.starts_with(".faderq-update-"))
        || !dir
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !m.is_symlink())
    {
        return;
    }
    let installer = dir.join(concat!(
        "FaderQ-",
        env!("CARGO_PKG_VERSION"),
        "-windows-x86_64-setup.exe"
    ));
    std::thread::spawn(move || {
        for _ in 0..50 {
            if std::fs::remove_file(&installer).is_ok() {
                let _ = std::fs::remove_dir(&dir);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}

#[cfg(target_os = "linux")]
fn replaced_with(path: &Path, version: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    let (Ok(running), Ok(installed)) = (fs::metadata("/proc/self/exe"), fs::metadata(path)) else {
        return false;
    };
    if running.dev() == installed.dev() && running.ino() == installed.ino() {
        return false;
    }
    Command::new(path)
        .arg("--version")
        .output()
        .is_ok_and(|out| {
            out.status.success() && out.stdout == format!("FaderQ {version}\n").as_bytes()
        })
}

#[cfg(target_os = "linux")]
pub fn restart(path: &Path, background: bool, no_midi: bool) -> io::Error {
    use std::os::unix::process::CommandExt;
    // Replace this process so the autostart service retains its MainPID.
    let mut cmd = Command::new(path);
    if background {
        cmd.arg("--background");
    }
    if no_midi {
        cmd.arg("--no-midi");
    }
    cmd.exec()
}

#[cfg(windows)]
fn destination() -> Result<(Format, PathBuf), String> {
    // Inherit the user's profile ACL, not a possibly shared TMP directory.
    let local = absolute_env("LOCALAPPDATA").ok_or(UNSUPPORTED)?;
    let exe = std::env::current_exe().map_err(error)?;
    let installed = local.join(r"Programs\FaderQ\FaderQ.exe");
    if !exe.as_os_str().eq_ignore_ascii_case(installed.as_os_str())
        || !installed.with_file_name("Uninstall.exe").is_file()
    {
        return Err(UNSUPPORTED.into());
    }
    Ok((Format::Setup, local.join("Temp")))
}

#[cfg(target_os = "linux")]
fn ensure_running_file(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let running = fs::metadata("/proc/self/exe").map_err(error)?;
    let target = fs::symlink_metadata(path).map_err(error)?;
    if !target.is_file() || target.dev() != running.dev() || target.ino() != running.ino() {
        return Err("Installation changed. Restart FaderQ and check again.".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn destination() -> Result<(Format, PathBuf), String> {
    let exe = std::env::current_exe().map_err(error)?;
    ensure_running_file(&exe)?;
    if exe == Path::new("/usr/bin/faderq") {
        let format = package_format()?;
        return Ok((format, PathBuf::from("/tmp")));
    }
    let home = absolute_env("HOME").ok_or(UNSUPPORTED)?;
    let bin = home.join(".local/bin");
    if exe != bin.join("faderq") {
        return Err(UNSUPPORTED.into());
    }
    let data = absolute_env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
    let desktop =
        fs::read_to_string(data.join("applications/FaderQ.desktop")).map_err(|_| UNSUPPORTED)?;
    if !desktop.lines().any(|line| line == "X-FaderQ-Local=true") {
        return Err(UNSUPPORTED.into());
    }
    Ok((Format::Local, bin))
}

#[cfg(target_os = "linux")]
fn package_format() -> Result<Format, String> {
    // Ask which database owns this executable. Several clients may coexist.
    for (format, tool, args, expected) in [
        (Format::Arch, "/usr/bin/pacman", &["-Qqo"][..], "faderq"),
        (
            Format::Deb,
            "/usr/bin/dpkg-query",
            &["-S"][..],
            "faderq: /usr/bin/faderq",
        ),
        (
            Format::Rpm,
            "/usr/bin/rpm",
            &["-qf", "--queryformat", "%{NAME}"][..],
            "faderq",
        ),
    ] {
        if let Ok(output) = Command::new(tool)
            .args(args)
            .arg("/usr/bin/faderq")
            .env("LC_ALL", "C")
            .output()
            && output.status.success()
            && String::from_utf8_lossy(&output.stdout).trim() == expected
        {
            return Ok(format);
        }
    }
    Err(UNSUPPORTED.into())
}

#[cfg(target_os = "linux")]
fn package_manager(format: Format) -> Result<Command, String> {
    // Avoid arbitrary MIME handlers (notably archive viewers for Arch packages).
    let choices: &[(&str, &[&str])] = match format {
        Format::Arch => &[("/usr/bin/pamac-installer", &[]), ("/usr/bin/octopi", &[])],
        Format::Deb | Format::Rpm => &[
            ("/usr/bin/plasma-discover", &["--local-filename"]),
            ("/usr/bin/gnome-software", &["--local-filename"]),
        ],
        Format::Local => &[],
    };
    for (path, args) in choices {
        if Path::new(path).is_file() {
            let mut command = Command::new(path);
            command.args(*args);
            return Ok(command);
        }
    }
    if format == Format::Deb && Path::new("/usr/bin/gdebi-gtk").is_file() {
        return Ok(Command::new("/usr/bin/gdebi-gtk"));
    }
    Err("No supported graphical package manager found. Update FaderQ manually.".into())
}

#[cfg(target_os = "linux")]
fn extract(archive: &Path, binary: &Path, v: &str) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let expected = format!("FaderQ-{v}-linux-x86_64/faderq");
    let gzip = flate2::read::GzDecoder::new(File::open(archive)?);
    let mut tar = tar::Archive::new(gzip.take(LIMIT + 1));
    let mut found = false;
    let invalid = || io::Error::other("Invalid portable FaderQ archive.");
    // Raw entries avoid extension-based path rewriting. Never unpack archive paths.
    for entry in tar.entries()?.raw(true) {
        let mut entry = entry?;
        if entry.path_bytes() != expected.as_bytes() {
            continue;
        }
        let size = entry.size();
        if found || !entry.header().entry_type().is_file() || !(20..=LIMIT).contains(&size) {
            return Err(invalid());
        }
        let mut header = [0; 20];
        entry.read_exact(&mut header)?;
        if &header[..7] != b"\x7fELF\x02\x01\x01" || header[18..] != [62, 0] {
            return Err(invalid());
        }
        let mut out = File::create_new(binary)?;
        out.write_all(&header)?;
        if io::copy(&mut entry, &mut out)? + 20 != size {
            return Err(invalid());
        }
        out.set_permissions(fs::Permissions::from_mode(0o755))?;
        out.sync_all()?;
        found = true;
    }
    let mut remaining = tar.into_inner();
    io::copy(&mut remaining, &mut io::sink())?;
    if !found || remaining.limit() == 0 {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const V: &str = "9999.10.0";
    #[cfg(windows)]
    const FORMAT: Format = Format::Setup;
    #[cfg(target_os = "linux")]
    const FORMAT: Format = Format::Local;

    #[cfg(target_os = "linux")]
    #[test]
    fn wait_for_the_requested_package_version() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("faderq");
        assert!(!replaced_with(&path, "1.2.3"));
        assert!(!replaced_with(Path::new("/proc/self/exe"), "1.2.3"));
        fs::write(
            &path,
            "#!/bin/sh\ntest \"$1\" = --version && echo FaderQ 1.2.3\n",
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!replaced_with(&path, "1.2.4"));
        assert!(replaced_with(&path, "1.2.3"));
    }
    fn release() -> Release {
        #[cfg(windows)]
        let name = format!("FaderQ-{V}-windows-x86_64-setup.exe");
        #[cfg(target_os = "linux")]
        let name = format!("FaderQ-{V}-linux-x86_64.tar.gz");
        Release {
            version: V.into(),
            metadata: serde_json::from_value(serde_json::json!({
                "tag_name":format!("v{V}"), "html_url":format!("{REPO}/releases/tag/v{V}"),
                "draft":false,"prerelease":false,
                "assets":[{"name": name, "state":"uploaded","size":3,
                    "digest":format!("sha256:{}", "a".repeat(64)),
                    "browser_download_url":format!("{REPO}/releases/download/v{V}/{name}")}]
            }))
            .unwrap(),
        }
    }

    #[test]
    fn only_newer_canonical_stable_releases() {
        let mut m = release().metadata;
        assert_eq!(m.newer("9999.9.9").unwrap().as_deref(), Some(V));
        assert_eq!(m.newer(V).unwrap(), None);
        assert_eq!(m.newer("10000.0.0").unwrap(), None);
        for bad in [
            "1.0",
            "01.2.3",
            "1.2.3.4",
            "1.2.3-rc1",
            "1.2.3+1",
            "1.2.3/../",
        ] {
            assert!(version(bad).is_err());
        }
        m.draft = true;
        assert!(m.newer("1.0.0").is_err());
        m.draft = false;
        m.prerelease = true;
        assert!(m.newer("1.0.0").is_err());
        m.prerelease = false;
        m.html_url = m.html_url.replace("Excezzzz", "other");
        assert!(m.newer("1.0.0").is_err());
    }

    #[test]
    fn bind_asset_to_release_and_reject_ambiguous_metadata() {
        let mut r = release();
        assert!(r.asset(FORMAT).is_ok());
        r.version = "9999.11.0".into();
        assert!(r.asset(FORMAT).is_err());
        let mut r = release();
        r.metadata.assets.push(r.metadata.assets[0].clone());
        assert!(r.asset(FORMAT).is_err());
        for change in [
            (|a: &mut Asset| a.name.push_str(".sha256")) as fn(&mut Asset),
            |a| {
                a.browser_download_url = a
                    .browser_download_url
                    .replace("github.com", "github.com.example")
            },
            |a| a.browser_download_url.push_str("?other"),
            |a| a.state = "open".into(),
            |a| a.size = 0,
            |a| a.size = LIMIT + 1,
            |a| a.digest = None,
            |a| a.digest = Some(format!("sha256:{}", "z".repeat(64))),
        ] {
            let mut r = release();
            change(&mut r.metadata.assets[0]);
            assert!(r.asset(FORMAT).is_err());
        }
    }

    #[test]
    fn require_both_length_and_digest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("asset");
        fs::write(&path, b"abc").unwrap();
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        verify(&path, 3, expected).unwrap();
        assert!(verify(&path, 4, expected).is_err());
        fs::write(&path, b"abd").unwrap();
        assert!(verify(&path, 3, expected).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn package_names_are_exact() {
        assert!(Format::Deb.matches("faderq_1.2.3_amd64.deb", "1.2.3"));
        assert!(Format::Rpm.matches("faderq-1.2.3-1.x86_64.rpm", "1.2.3"));
        assert!(Format::Arch.matches("faderq-1.2.3-12-x86_64.pkg.tar.zst", "1.2.3"));
        assert!(!Format::Arch.matches("faderq-1.2.3-../1-x86_64.pkg.tar.zst", "1.2.3"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn portable_extracts_one_regular_binary_only() {
        use flate2::{Compression, write::GzEncoder};
        use tar::EntryType::{Regular, Symlink};
        for kinds in [vec![Regular], vec![Symlink], vec![Regular, Regular], vec![]] {
            let dir = tempfile::tempdir().unwrap();
            let archive = dir.path().join("test.tar.gz");
            let binary = dir.path().join("output");
            let gzip = GzEncoder::new(File::create(&archive).unwrap(), Compression::fast());
            let mut tar = tar::Builder::new(gzip);
            let mut elf = [0; 20];
            elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            elf[18] = 62;
            for kind in &kinds {
                let mut header = tar::Header::new_gnu();
                header.set_entry_type(*kind);
                header.set_size(20);
                tar.append_data(
                    &mut header,
                    format!("FaderQ-{V}-linux-x86_64/faderq"),
                    &elf[..],
                )
                .unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap();
            assert!(extract(&archive, &binary, "1.0.0").is_err());
            assert_eq!(extract(&archive, &binary, V).is_ok(), kinds == [Regular]);
            if kinds == [Regular] {
                assert_eq!(fs::read(binary).unwrap(), elf);
            }
        }
    }
}
