// One persistent control connection per calling thread. Never called on the DSP thread.
use libpulse_binding as pa;
use pa::{
    callbacks::ListResult,
    channelmap::{Map, Position},
    context::{self, Context},
    mainloop::standard::{IterateResult, Mainloop},
    operation::{Operation, State},
    volume::{ChannelVolumes, Volume},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

// A previous installation can still own routes during an upgrade.
pub fn processor_node(name: &str) -> bool {
    name.starts_with("faderq.") || name.starts_with("msd.")
}

#[derive(Default, Clone)]
pub struct Endpoint {
    pub index: u32,
    pub serial: u64,
    pub key: String,
    pub label: String,
    pub sink: u32,
    pub volume: f32,
    pub raw: ChannelVolumes,
    pub map: Map,
    pub muted: bool,
    pub channels: u8,
}
pub const APP_MAX: f32 = 1.584_893_2; // 10^(12/60) in Pulse units

impl Endpoint {
    fn pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        use Position::*;
        let positions = self.map.get();
        [
            (FrontLeft, FrontRight),
            (RearLeft, RearRight),
            (SideLeft, SideRight),
            (FrontLeftOfCenter, FrontRightOfCenter),
            (TopFrontLeft, TopFrontRight),
            (TopRearLeft, TopRearRight),
        ]
        .into_iter()
        .filter_map(move |(left, right)| {
            if positions.len() != self.raw.get().len() {
                return None;
            }
            let index = |p| positions.iter().position(|&v| v == p);
            Some((index(left)?, index(right)?))
        })
    }

    pub fn pan(&self) -> Option<f32> {
        let v = self.raw.get();
        self.pairs()
            .map(|(l, r)| {
                let (left, right) = (v[l].0, v[r].0);
                let peak = left.max(right);
                (peak, (right as f32 - left as f32) / peak.max(1) as f32)
            })
            .max_by_key(|x| x.0)
            .map(|x| x.1)
    }

    pub fn adjusted(
        &self,
        level: Option<f32>,
        pan: Option<f32>,
        master: bool,
    ) -> Option<ChannelVolumes> {
        if self.raw.len() == 0 || (level.is_none() && self.pan().is_none()) {
            return None;
        }
        let mut raw = self.raw;
        let limit = if master { 1. } else { APP_MAX };
        let peak = level.unwrap_or(self.volume).clamp(0., limit);
        if level.is_some() || self.volume > limit {
            raw.scale(Volume((peak * Volume::NORMAL.0 as f32).round() as u32))?;
        }
        if let Some(pan) = pan {
            let v = raw.get_mut();
            for (l, r) in self.pairs() {
                let peak = v[l].0.max(v[r].0) as f32;
                v[l] = Volume((peak * (1. - pan.max(0.))).round() as u32);
                v[r] = Volume((peak * (1. + pan.min(0.))).round() as u32);
            }
        }
        Some(raw)
    }
}

#[derive(Copy, Clone)]
pub enum Change<'a> {
    Default(&'a str),
    DefaultSource(&'a str),
    Move(u32, &'a str),
    MoveRecording(u32, &'a str),
    Mute(bool),
    Mix(Option<f32>, Option<f32>),
    #[cfg(test)]
    Volume(f32),
    Raw(&'a ChannelVolumes),
}
pub struct Client {
    pub ctx: Context,
    pub main: Mainloop,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.ctx.disconnect();
    }
}
impl Client {
    pub fn new(name: &str) -> Result<Self, String> {
        let main = Mainloop::new().ok_or("Audio loop unavailable")?;
        let mut ctx = Context::new(&main, name).ok_or("Audio context unavailable")?;
        ctx.connect(None, context::FlagSet::NOAUTOSPAWN, None)
            .map_err(|e| format!("{e}"))?;
        let mut c = Self { ctx, main };
        c.wait(|c| c.ctx.get_state() == context::State::Ready)?;
        Ok(c)
    }
    fn wait(&mut self, ready: impl Fn(&Self) -> bool) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_millis(500);
        while !ready(self) {
            if Instant::now() >= deadline {
                return Err("Audio server timed out".into());
            }
            if matches!(
                self.ctx.get_state(),
                context::State::Failed | context::State::Terminated
            ) {
                return Err("Audio server disconnected".into());
            }
            match self.main.iterate(false) {
                IterateResult::Success(0) => std::thread::sleep(Duration::from_micros(150)),
                IterateResult::Success(_) => (),
                _ => return Err("Audio loop stopped".into()),
            }
        }
        Ok(())
    }
    fn finish<T: ?Sized>(&mut self, mut op: Operation<T>) -> Result<(), String> {
        if let Err(e) = self.wait(|_| op.get_state() != State::Running) {
            op.cancel();
            return Err(e);
        }
        if op.get_state() == State::Done {
            Ok(())
        } else {
            Err("Audio request cancelled".into())
        }
    }
}
thread_local! {static CONNECTION:RefCell<Option<Client>>=const{RefCell::new(None)};}
fn with<T>(f: impl FnOnce(&mut Client) -> Result<T, String>) -> Result<T, String> {
    CONNECTION.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Some(Client::new("FaderQ Control")?);
        }
        let result = f(slot.as_mut().unwrap());
        if result.is_err() {
            *slot = None;
        }
        result
    })
}
pub fn default_sink() -> Result<String, String> {
    default_device(false)
}
pub fn default_source() -> Result<String, String> {
    default_device(true)
}
fn default_device(source: bool) -> Result<String, String> {
    with(|c| {
        let name = Rc::new(RefCell::new(None));
        let out = name.clone();
        let op = c.ctx.introspect().get_server_info(move |info| {
            let device = if source {
                &info.default_source_name
            } else {
                &info.default_sink_name
            };
            *out.borrow_mut() = device.as_deref().map(str::to_owned)
        });
        c.finish(op)?;
        name.take().ok_or_else(|| {
            if source {
                "No default audio input"
            } else {
                "No default audio output"
            }
            .into()
        })
    })
}
macro_rules! query {
    ($method:ident, $row:ident, $convert:expr) => {{
        with(|c| {
            let rows = Rc::new(RefCell::new(Vec::new()));
            let target = rows.clone();
            let done = Rc::new(Cell::new(false));
            let success = done.clone();
            let op = c.ctx.introspect().$method(move |item| match item {
                ListResult::Item($row) => {
                    if let Some(row) = $convert {
                        target.borrow_mut().push(row);
                    }
                }
                ListResult::End => success.set(true),
                ListResult::Error => (),
            });
            c.finish(op)?;
            if !done.get() {
                return Err("Could not read audio devices".into());
            }
            Ok(rows.take())
        })
    }};
}
pub fn sinks() -> Result<Vec<Endpoint>, String> {
    query!(
        get_sink_info_list,
        v,
        v.name.as_deref().map(|name| Endpoint {
            index: v.index,
            serial: v
                .proplist
                .get_str("object.serial")
                .and_then(|s| s.parse().ok())
                .unwrap_or(v.index.into()),
            key: name.into(),
            label: v.description.as_deref().unwrap_or(name).into(),
            sink: v.index,
            raw: v.volume,
            map: v.channel_map,
            volume: v.volume.max().0 as f32 / 65536.,
            muted: v.mute,
            channels: v.volume.len(),
        })
    )
}
pub fn sources() -> Result<Vec<(String, String)>, String> {
    Ok(recording_devices()?
        .into_iter()
        .filter(|(name, _)| !processor_node(name))
        .collect())
}
pub fn recording_devices() -> Result<Vec<(String, String)>, String> {
    Ok(indexed_sources()?
        .into_iter()
        .map(|(_, key, label)| (key, label))
        .collect())
}
pub fn indexed_sources() -> Result<Vec<(u32, String, String)>, String> {
    query!(
        get_source_info_list,
        v,
        v.name
            .as_deref()
            .filter(|name| v.monitor_of_sink.is_none() && !name.ends_with(".monitor"))
            .map(|name| (
                v.index,
                name.into(),
                v.description.as_deref().unwrap_or(name).into()
            ))
    )
}
fn app_identity(props: &pa::proplist::Proplist, recording: bool) -> Option<(String, String)> {
    let prop = |key| props.get_str(key).filter(|s| !s.trim().is_empty());
    let bridge = !recording && prop("node.name").is_some_and(|s| s.starts_with("fq-jack-out-"));
    prop("application.name")
        .or_else(|| prop("application.process.binary"))
        .or_else(|| prop("node.description"))
        .or_else(|| prop("node.name"))
        .or_else(|| prop("media.name"))
        .and_then(|label| {
            let key = prop("application.id")
                .or_else(|| prop("application.process.binary"))
                .unwrap_or_else(|| label.clone());
            if key == "pipewire"
                || label.starts_with("FaderQ")
                || label.starts_with("MidiSoundDeck")
                || prop("node.name").as_deref().is_some_and(processor_node)
                || (!bridge && prop("node.link-group").is_some())
                || prop("stream.capture.sink").as_deref() == Some("true")
                || prop("media.role").is_some_and(|s| s.eq_ignore_ascii_case("filter"))
            {
                return None;
            }

            if recording
                && (prop("application.process.id").and_then(|id| id.parse().ok())
                    == Some(std::process::id())
                    || prop("application.process.binary")
                        .is_some_and(|s| matches!(s.as_str(), "faderq" | "midisounddeck"))
                    || prop("media.role").is_some_and(|s| s.eq_ignore_ascii_case("monitor"))
                    || prop("node.name").is_some_and(|s| s.starts_with("fq-jack-")))
            {
                return None;
            }
            Some((key, label))
        })
}

pub struct Recording {
    pub index: u32,
    pub serial: u64,
    pub source: u32,
    pub key: String,
    pub label: String,
}

pub fn recordings() -> Result<Vec<Recording>, String> {
    query!(get_source_output_info_list, v, {
        app_identity(&v.proplist, true).and_then(|(key, label)| {
            Some(Recording {
                index: v.index,
                serial: v.proplist.get_str("object.serial")?.parse().ok()?,
                source: v.source,
                key,
                label,
            })
        })
    })
}

pub fn playback() -> Result<Vec<Endpoint>, String> {
    query!(get_sink_input_info_list, v, {
        app_identity(&v.proplist, false).map(|(key, label)| Endpoint {
            index: v.index,
            key,
            label,
            sink: v.sink,
            serial: v
                .proplist
                .get_str("object.serial")
                .and_then(|s| s.parse().ok())
                .unwrap_or(v.index.into()),
            raw: v.volume,
            map: v.channel_map,
            volume: v.volume.max().0 as f32 / 65536.,
            muted: v.mute,
            channels: v.volume.len(),
        })
    })
}
pub fn change(target: Option<(&str, bool, u8)>, change: Change<'_>) -> Result<(), String> {
    with(|c| {
        let result = Rc::new(Cell::new(false));
        let flag = result.clone();
        let cb = Box::new(move |ok| flag.set(ok));
        let mut api = c.ctx.introspect();
        let op = match change {
            Change::Default(name) => c.ctx.set_default_sink(name, cb),
            Change::DefaultSource(name) => c.ctx.set_default_source(name, cb),
            Change::Move(id, name) => api.move_sink_input_by_name(id, name, Some(cb)),
            Change::MoveRecording(id, name) => api.move_source_output_by_name(id, name, Some(cb)),
            action => {
                let (id, master, _n) = target.ok_or("Missing channel")?;
                let index = || id.parse::<u32>().map_err(|_| "Invalid stream");
                match action {
                    Change::Raw(vol) => {
                        if master {
                            api.set_sink_volume_by_name(id, vol, Some(cb))
                        } else {
                            api.set_sink_input_volume(index()?, vol, Some(cb))
                        }
                    }
                    #[cfg(test)]
                    Change::Volume(level) => {
                        if _n == 0 {
                            return Err("Volume unavailable".into());
                        }
                        let mut vol = ChannelVolumes::default();
                        vol.set(_n, Volume((level * 65536.).round() as u32));
                        if master {
                            api.set_sink_volume_by_name(id, &vol, Some(cb))
                        } else {
                            api.set_sink_input_volume(index()?, &vol, Some(cb))
                        }
                    }
                    Change::Mute(muted) => {
                        if master {
                            api.set_sink_mute_by_name(id, muted, Some(cb))
                        } else {
                            api.set_sink_input_mute(index()?, muted, Some(cb))
                        }
                    }
                    _ => unreachable!(),
                }
            }
        };
        c.finish(op)?;
        if result.get() {
            Ok(())
        } else {
            Err("Audio server rejected change".into())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn balance_uses_mapped_pairs_and_leaves_center_alone() {
        use Position::*;
        let mut row = Endpoint {
            volume: 1.,
            ..Default::default()
        };
        row.map.set_len(5);
        row.map.get_mut().copy_from_slice(&[
            FrontRight,
            RearLeft,
            FrontCenter,
            FrontLeft,
            RearRight,
        ]);
        row.raw.set(5, Volume::NORMAL);
        row.raw.get_mut()[1] = Volume(20000);
        row.raw.get_mut()[4] = Volume(20000);
        row.raw = row.adjusted(None, Some(-1.), false).unwrap();
        assert_eq!(
            row.raw.get(),
            &[
                Volume(0),
                Volume(20000),
                Volume::NORMAL,
                Volume::NORMAL,
                Volume(0)
            ]
        );
        assert_eq!(row.pan(), Some(-1.));
        row.raw = row.adjusted(None, Some(0.), false).unwrap();
        assert_eq!(row.pan(), Some(0.));
        assert_eq!(row.raw.get()[4], Volume(20000));
        row.raw = row.adjusted(Some(2.), Some(0.5), true).unwrap();
        assert_eq!(row.raw.max(), Volume::NORMAL);
        assert_eq!(row.pan(), Some(0.5));
        row.raw = row.adjusted(Some(2.), None, false).unwrap();
        assert_eq!(row.raw.max(), Volume((APP_MAX * 65536.).round() as u32));
        assert!((row.pan().unwrap() - 0.5).abs() < 0.0001);
    }
    #[test]
    fn unpaired_channels_have_no_pan() {
        let mut row = Endpoint::default();
        row.map.init_mono();
        row.raw.set(1, Volume::NORMAL);
        assert_eq!(row.pan(), None);
        assert!(row.adjusted(None, Some(1.), false).is_none());
        row.map.init_stereo();
        row.map.get_mut()[1] = Position::RearRight;
        row.raw.set(2, Volume::NORMAL);
        assert_eq!(row.pan(), None);
    }
}
