//! Core Audio objects stay in one MTA worker. The UI only sees owned data.
use crate::i18n::t;
use std::{
    path::Path,
    ptr::null,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{CloseHandle, S_OK},
        Media::Audio::{
            AudioSessionStateExpired, EDataFlow,
            Endpoints::{IAudioEndpointVolume, IAudioMeterInformation},
            IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2,
            IChannelAudioVolume, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume,
            MMDeviceEnumerator, eCapture, eMultimedia, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                CoUninitialize, STGM_READ,
                StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
    },
    core::{Interface, PWSTR, Result},
};

#[derive(Clone, Default)]
pub struct Snapshot {
    pub channels: Vec<Channel>,
    pub master: Option<Channel>,
    pub mic: Option<Channel>,
    pub error: Option<String>,
}

#[derive(Clone, Default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub app_key: Option<String>,
    pub volume: f32,
    pub muted: bool,
    pub pan: Option<f32>,
    pub peak: Option<f32>,
}

#[derive(Clone, Copy)]
enum Change {
    Volume(f32),
    Mute(bool),
    Pan(f32),
}

pub struct Audio {
    commands: Option<mpsc::Sender<(String, Change)>>,
    latest: Arc<Mutex<Arc<Snapshot>>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Default for Audio {
    fn default() -> Self {
        Self::new()
    }
}

impl Audio {
    #[cfg(test)]
    pub(crate) fn offline() -> Self {
        Self {
            commands: None,
            latest: Default::default(),
            worker: None,
        }
    }

    pub fn new() -> Self {
        let (commands, receiver) = mpsc::channel();
        let latest = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
        let output = latest.clone();
        let worker = thread::Builder::new()
            .name("Core Audio".into())
            .spawn(move || {
                let publish = |snapshot| *output.lock().unwrap() = Arc::new(snapshot);
                if let Err(error) = run(receiver, publish) {
                    publish(Snapshot {
                        error: Some(format!(
                            "{} ({error})",
                            t(
                                "Core Audio initialization failed",
                                "Не удалось запустить Core Audio"
                            )
                        )),
                        ..Snapshot::default()
                    });
                }
            })
            .map_err(|error| {
                *latest.lock().unwrap() = Arc::new(Snapshot {
                    error: Some(format!(
                        "{} ({error})",
                        t(
                            "Cannot start audio worker",
                            "Не удалось запустить поток обработки звука"
                        )
                    )),
                    ..Snapshot::default()
                });
            })
            .ok();
        Self {
            commands: Some(commands),
            latest,
            worker,
        }
    }

    pub fn snapshot(&mut self) -> Snapshot {
        let snapshot = self.latest.lock().unwrap().clone();
        (*snapshot).clone()
    }

    fn send(&self, id: &str, change: Change) {
        if let Some(commands) = &self.commands {
            let _ = commands.send((id.to_owned(), change));
        }
    }

    pub fn volume(&self, id: &str, value: f32) {
        if value.is_finite() {
            self.send(id, Change::Volume(value.clamp(0., 1.)));
        }
    }

    pub fn mute(&self, id: &str, value: bool) {
        self.send(id, Change::Mute(value));
    }

    pub fn pan(&self, id: &str, value: f32) {
        if value.is_finite() {
            self.send(id, Change::Pan(value.clamp(-1., 1.)));
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            // Disconnect before joining so recv_timeout wakes immediately.
            self.commands.take();
            let _ = worker.join();
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn run(commands: mpsc::Receiver<(String, Change)>, publish: impl Fn(Snapshot)) -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _apartment = Apartment;
    let mut mixer = Mixer::default();
    let mut refresh = Instant::now();
    loop {
        if Instant::now() >= refresh {
            mixer = Mixer::discover();
            refresh = Instant::now() + Duration::from_secs(1);
        }
        let next = Instant::now() + Duration::from_millis(40);
        publish(mixer.snapshot());
        // Even a slow COM read must leave a chance to process commands and shutdown.
        loop {
            match commands.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok((id, change)) => {
                    if let Some(strip) = mixer.strips.iter().find(|strip| strip.id == id)
                        && let Err(error) = strip.apply(change)
                    {
                        mixer.error = Some(format!(
                            "{} · {} ({error})",
                            t(
                                "Cannot adjust channel",
                                "Не удалось изменить параметры канала"
                            ),
                            strip.name
                        ));
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
            }
            if Instant::now() >= next {
                break;
            }
        }
    }
}

#[derive(Default)]
struct Mixer {
    strips: Vec<Strip>,
    error: Option<String>,
}

impl Mixer {
    fn discover() -> Self {
        let mut mixer = Self::default();
        let devices: IMMDeviceEnumerator =
            match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
                Ok(devices) => devices,
                Err(error) => {
                    mixer.error = Some(format!(
                        "{} ({error})",
                        t(
                            "Cannot list audio devices",
                            "Не удалось получить список аудиоустройств"
                        )
                    ));
                    return mixer;
                }
            };
        if let Err(error) = mixer.endpoint(&devices, eRender) {
            mixer.error = Some(format!(
                "{} ({error})",
                t(
                    "Cannot refresh playback controls",
                    "Не удалось обновить параметры воспроизведения"
                )
            ));
        }
        // Capture is optional, including on machines with no microphone.
        let _ = mixer.endpoint(&devices, eCapture);
        mixer
            .strips
            .sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        mixer
    }

    fn endpoint(&mut self, devices: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<()> {
        unsafe {
            let device = devices.GetDefaultAudioEndpoint(flow, eMultimedia)?;
            let id = take_string(device.GetId()?);
            let name = device_name(&device)
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if flow == eRender {
                        t("Master", "Мастер")
                    } else {
                        t("Microphone", "Микрофон")
                    }
                    .into()
                });
            let volume = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?;
            self.strips.push(Strip {
                id: format!("device:{id}"),
                name,
                app_key: None,
                meter: device.Activate(CLSCTX_ALL, None).ok(),
                control: Control::Endpoint(flow, volume),
            });
            if flow == eRender {
                let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
                for index in 0..sessions.GetCount()? {
                    // A session can disappear between enumeration and QueryInterface.
                    if let Ok(session) = sessions.GetSession(index)
                        && session
                            .GetState()
                            .is_ok_and(|state| state != AudioSessionStateExpired)
                        && let Ok(strip) = Strip::session(session)
                    {
                        self.strips.push(strip);
                    }
                }
            }
        }
        Ok(())
    }

    fn snapshot(&self) -> Snapshot {
        let mut snapshot = Snapshot {
            error: self.error.clone(),
            ..Snapshot::default()
        };
        for strip in &self.strips {
            let Ok(channel) = strip.read() else { continue };
            match strip.control {
                Control::Endpoint(flow, _) if flow == eRender => snapshot.master = Some(channel),
                Control::Endpoint(..) => snapshot.mic = Some(channel),
                Control::Session(..) => snapshot.channels.push(channel),
            }
        }
        snapshot
    }
}

enum Control {
    Endpoint(EDataFlow, IAudioEndpointVolume),
    Session(ISimpleAudioVolume, Option<IChannelAudioVolume>),
}

struct Strip {
    id: String,
    name: String,
    app_key: Option<String>,
    meter: Option<IAudioMeterInformation>,
    control: Control,
}

impl Strip {
    fn session(session: IAudioSessionControl) -> Result<Self> {
        let info: IAudioSessionControl2 = session.cast()?;
        unsafe {
            let id = take_string(info.GetSessionInstanceIdentifier()?);
            let pid = info.GetProcessId().unwrap_or_default();
            let system = info.IsSystemSoundsSession() == S_OK;
            let path = (!system && pid != 0).then(|| process_path(pid)).flatten();
            let app_key = if system {
                Some("system-sounds".into())
            } else {
                path.as_deref()
                    .map(|path| path.replace('\\', "/").to_lowercase())
            };
            let name = if system {
                t("System Sounds", "Системные звуки").into()
            } else {
                info.GetDisplayName()
                    .ok()
                    .map(|s| take_string(s))
                    .filter(|s| !s.trim().is_empty() && !s.starts_with('@'))
                    .or_else(|| {
                        Some(
                            Path::new(path.as_deref()?)
                                .file_stem()?
                                .to_string_lossy()
                                .into_owned(),
                        )
                    })
                    .unwrap_or_else(|| format!("{} {pid}", t("Application", "Приложение")))
            };
            Ok(Self {
                id: format!("session:{id}"),
                name,
                app_key,
                meter: session.cast().ok(),
                control: Control::Session(session.cast()?, session.cast().ok()),
            })
        }
    }

    fn stereo(&self) -> Option<[f32; 2]> {
        unsafe {
            match &self.control {
                Control::Endpoint(_, v) if v.GetChannelCount().ok()? == 2 => Some([
                    v.GetChannelVolumeLevelScalar(0).ok()?,
                    v.GetChannelVolumeLevelScalar(1).ok()?,
                ]),
                Control::Session(_, Some(v)) if v.GetChannelCount().ok()? == 2 => {
                    let mut levels = [0.; 2];
                    v.GetAllVolumes(&mut levels).ok()?;
                    Some(levels)
                }
                _ => None,
            }
        }
    }

    fn read(&self) -> Result<Channel> {
        unsafe {
            let (volume, muted) = match &self.control {
                Control::Endpoint(_, v) => (v.GetMasterVolumeLevelScalar()?, v.GetMute()?),
                Control::Session(v, _) => (v.GetMasterVolume()?, v.GetMute()?),
            };
            Ok(Channel {
                id: self.id.clone(),
                name: self.name.clone(),
                app_key: self.app_key.clone(),
                volume,
                muted: muted.as_bool(),
                pan: self.stereo().and_then(|[l, r]| {
                    let max = l.max(r);
                    (max > 0.).then(|| (r - l) / max)
                }),
                peak: self
                    .meter
                    .as_ref()
                    .and_then(|meter| meter.GetPeakValue().ok()),
            })
        }
    }

    fn apply(&self, change: Change) -> Result<()> {
        unsafe {
            match (&self.control, change) {
                (Control::Endpoint(_, v), Change::Volume(level)) => {
                    v.SetMasterVolumeLevelScalar(level, null())
                }
                (Control::Session(v, _), Change::Volume(level)) => v.SetMasterVolume(level, null()),
                (Control::Endpoint(_, v), Change::Mute(muted)) => v.SetMute(muted, null()),
                (Control::Session(v, _), Change::Mute(muted)) => v.SetMute(muted, null()),
                (control, Change::Pan(pan)) => {
                    let Some([l, r]) = self.stereo() else {
                        return Ok(());
                    };
                    // Preserve the loudest side, including any pre-existing attenuation.
                    let max = l.max(r);
                    let left = max * (1. - pan.max(0.));
                    let right = max * (1. + pan.min(0.));
                    match control {
                        Control::Session(_, Some(v)) => v.SetAllVolumes(&[left, right], null()),
                        Control::Session(_, None) => Ok(()),
                        Control::Endpoint(_, v) => {
                            v.SetChannelVolumeLevelScalar(0, left, null())?;
                            v.SetChannelVolumeLevelScalar(1, right, null())
                        }
                    }
                }
            }
        }
    }
}

// Only for NUL-terminated strings returned with CoTaskMem ownership.
unsafe fn take_string(value: PWSTR) -> String {
    if value.is_null() {
        return String::new();
    }
    unsafe {
        let text = String::from_utf16_lossy(value.as_wide());
        CoTaskMemFree(Some(value.0.cast()));
        text
    }
}

fn device_name(device: &IMMDevice) -> Result<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ)?;
        let mut name = store.GetValue(&PKEY_Device_FriendlyName)?;
        let text = PropVariantToStringAlloc(&name).map(|value| take_string(value));
        let _ = PropVariantClear(&mut name);
        text
    }
}

fn process_path(pid: u32) -> Option<String> {
    let mut buffer = vec![0; 32768];
    let mut len = buffer.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    String::from_utf16(&buffer[..len as usize])
        .ok()
        .filter(|s| !s.is_empty())
}

// Preserve the installation root, release channel and executable. Only
// replace version fields in known updater and Windows Store layouts.
pub fn version_family(path: &str) -> String {
    fn version(value: &str) -> bool {
        let parts = value.split('.').collect::<Vec<_>>();
        (2..=4).contains(&parts.len())
            && parts
                .iter()
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }
    let mut parts = path.split('/').collect::<Vec<_>>();
    let package;
    for i in 1..parts.len().saturating_sub(1) {
        let dir = parts[i];
        if dir.strip_prefix("app-").is_some_and(version) {
            parts[i] = "app-*";
        } else if parts[i - 1] == "windowsapps" {
            let mut fields = dir.splitn(3, '_');
            if let (Some(name), Some(v), Some(rest)) = (fields.next(), fields.next(), fields.next())
                && version(v)
            {
                package = format!("{name}_*_{rest}");
                parts[i] = &package;
                break;
            }
        }
    }
    let mut family = parts.join("/");
    if let Some(exe) = family.strip_suffix(".exe")
        && let Some((base, v)) = exe.rsplit_once(['-', '_', ' '])
        && !base.ends_with('/')
        && !base.is_empty()
        && version(v.strip_prefix('v').unwrap_or(v))
    {
        family = format!("{base}-*.exe");
    }
    family
}

#[test]
fn app_identity_keeps_installation_and_release_channel() {
    assert_eq!(
        version_family("apps/player-1.2.exe"),
        version_family("apps/player-2.0.exe")
    );
    assert_ne!(
        version_family("apps/player-beta-1.2.exe"),
        version_family("apps/player-2.0.exe")
    );
    let stable = version_family("c:/apps/player/app-1.2.3/player.exe");
    assert_eq!(
        stable,
        version_family("c:/apps/player/app-2.0.0/player.exe")
    );
    for other in [
        "d:/apps/player/app-2.0.0/player.exe",
        "c:/apps/player-beta/app-2.0.0/player.exe",
        "c:/apps/player/app-2.0.0-beta/player.exe",
        "c:/apps/player/app-2.0.0/other.exe",
    ] {
        assert_ne!(stable, version_family(other));
    }
    let store = version_family("c:/windowsapps/player_1.2.3.4_x64__vendor/player.exe");
    assert_eq!(
        store,
        version_family("c:/windowsapps/player_2.0.0.0_x64__vendor/player.exe")
    );
    assert_ne!(
        store,
        version_family("c:/windowsapps/player_2.0.0.0_x64__other/player.exe")
    );
}
