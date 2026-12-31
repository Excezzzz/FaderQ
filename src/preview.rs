// Live monitoring. Only the current Pulse fragment is held by the client.
use crate::{
    eq::Settings,
    i18n::t,
    output::{MicChannel, Output},
    pulse::{self, Client},
};
use libpulse_binding::{
    def::BufferAttr,
    mainloop::standard::IterateResult,
    sample::{Format, Spec},
    stream::{FlagSet, PeekResult, SeekMode, State, Stream},
};
use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::mpsc::{self, Sender, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn fq_duck_open() -> *mut c_void;
    fn fq_duck_tick(handle: *mut c_void, step: f32) -> bool;
    fn fq_duck_close(handle: *mut c_void);
}
struct Duck(NonNull<c_void>);
impl Drop for Duck {
    fn drop(&mut self) {
        // Created, driven and destroyed exclusively on the monitor worker.
        unsafe { fq_duck_close(self.0.as_ptr()) };
    }
}

fn stream(c: &mut Client, name: &str, record: bool) -> Result<Stream, String> {
    let spec = Spec {
        format: Format::S16le,
        rate: 48000,
        channels: 2,
    };
    let mut st = Stream::new(&mut c.ctx, "Microphone preview", &spec, None).ok_or(t(
        "Preview stream unavailable",
        "Поток прослушивания недоступен",
    ))?;
    // 192 bytes/ms. Bound server queues, including after a worker stall.
    let attr = BufferAttr {
        maxlength: 192 * 80,
        tlength: 192 * 24,
        prebuf: 192 * 12,
        minreq: 192 * 4,
        fragsize: 192 * 5,
    };
    let flags = FlagSet::DONT_MOVE | FlagSet::ADJUST_LATENCY;
    if record {
        st.connect_record(Some(name), Some(&attr), flags)
    } else {
        st.connect_playback(Some(name), Some(&attr), flags, None, None)
    }
    .map_err(|e| format!("{e}"))?;
    Ok(st)
}

fn monitor(source: &str, sink: &str, stop: mpsc::Receiver<()>) -> Result<(), String> {
    // Drop the Pulse connection before restoring other streams, even on errors.
    let duck = Duck(NonNull::new(unsafe { fq_duck_open() }).ok_or("PipeWire unavailable")?);
    let mut client = Client::new("FaderQ Preview")?;
    let mut input = stream(&mut client, source, true)?;
    let mut output = stream(&mut client, sink, false)?;
    let mut last_audio = Instant::now();
    let mut fade = Instant::now();
    let mut samples = 0usize;
    let mut loud = 0usize;
    let mut scratch = [0u8; 192 * 80];
    while matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
        for _ in 0..32 {
            match client.main.iterate(false) {
                IterateResult::Success(0) => break,
                IterateResult::Success(_) => (),
                _ => return Err("Pulse disconnected".into()),
            }
        }
        let step = if fade.elapsed() >= Duration::from_millis(4) {
            fade = Instant::now();
            1. / 32.
        } else {
            0.
        };
        if !unsafe { fq_duck_tick(duck.0.as_ptr(), step) } {
            return Err("PipeWire disconnected".into());
        }
        if last_audio.elapsed() > Duration::from_secs(2) {
            return Err(t("No microphone signal", "Нет данных от микрофона").into());
        }
        for (stream, device) in [(&input, source), (&output, sink)] {
            if matches!(stream.get_state(), State::Failed | State::Terminated)
                || stream.get_state() == State::Ready
                    && stream.get_device_name().as_deref() != Some(device)
            {
                return Err(t("Monitor disconnected", "Устройство прослушивания отключено").into());
            }
        }
        if input.get_state() == State::Ready && output.get_state() == State::Ready {
            while input.readable_size().unwrap_or(0) > 0 {
                match input.peek().map_err(|e| format!("{e}"))? {
                    PeekResult::Empty => break,
                    PeekResult::Hole(_) => (),
                    PeekResult::Data(buf) => {
                        // Fade in at low gain (-18 dB), independent of restored Pulse levels.
                        let n = buf.len().min(scratch.len());
                        for (dst, sample) in scratch[..n]
                            .as_chunks_mut::<2>()
                            .0
                            .iter_mut()
                            .zip(buf[..n].as_chunks::<2>().0)
                        {
                            let gain = samples.min(9600) as f32 / 9600. * 0.125;
                            // Cut monitoring if the processed mic stays near clipping
                            // (e.g. loudspeaker feedback). Leave the call path alone.
                            let value = i16::from_le_bytes(*sample);
                            if value.unsigned_abs() > 24576 {
                                loud += 3;
                            } else {
                                loud = loud.saturating_sub(1);
                            }
                            if loud > 24000 {
                                return Err(t(
                                    "Monitor stopped: loud signal. Use headphones.",
                                    "Слишком громкий сигнал. Используйте наушники.",
                                )
                                .into());
                            }
                            *dst = ((value as f32 * gain) as i16).to_le_bytes();
                            samples = samples.saturating_add(1);
                        }
                        output
                            .write_copy(&scratch[..n], 0, SeekMode::Relative)
                            .map_err(|e| format!("{e}"))?;
                        last_audio = Instant::now();
                    }
                }
                input.discard().map_err(|e| format!("{e}"))?;
            }
        }
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

struct Job {
    stop: Sender<()>,
    worker: JoinHandle<Result<(), String>>,
    input: String,
    devices: (String, u32, u64),
    next: Instant,
}
impl Job {
    fn finish(self) -> Result<(), String> {
        let _ = self.stop.send(());
        self.worker.join().map_err(|_| "Monitor worker stopped")?
    }
}

fn devices(input: &str, sink: &str) -> Result<(String, u32, u64), String> {
    let missing = t("Audio device unavailable", "Аудиоустройство недоступно");
    let source = pulse::indexed_sources()?
        .into_iter()
        .find(|(_, key, _)| key == input && !pulse::processor_node(key))
        .ok_or(missing)?;
    let output = pulse::sinks()?
        .into_iter()
        .find(|s| {
            s.key == sink
                && !pulse::processor_node(sink)
                && sink != "auto_null"
                && !sink.ends_with(".monitor")
        })
        .ok_or(missing)?;
    Ok((pulse::default_sink()?, source.0, output.serial))
}

#[derive(Default)]
pub struct Preview {
    job: Option<Job>,
    restoring: Option<JoinHandle<Result<(), String>>>,
    temporary: Option<Output>,
    sink: String,
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.finish();
    }
}
impl Preview {
    pub fn label(&self) -> &'static str {
        if self.active() {
            t("Stop", "Остановить")
        } else {
            t("Listen", "Слушать")
        }
    }
    pub fn source(&self) -> Option<&str> {
        self.temporary.as_ref().map(|o| o.mic_name())
    }
    pub fn active(&self) -> bool {
        self.job.is_some()
    }
    pub fn stop(&mut self) {
        if let Some(job) = self.job.take() {
            // The release ramp runs on the worker, never on the UI thread.
            let _ = job.stop.send(());
            self.restoring = Some(job.worker);
        }
        self.temporary = None;
    }
    pub fn finish(&mut self) {
        self.stop();
        if let Some(worker) = self.restoring.take() {
            let _ = worker.join();
        }
    }
    pub fn start(
        &mut self,
        input: &str,
        settings: &Settings,
        channel: MicChannel,
        live: Option<&Output>,
        eq: Option<&Output>,
    ) -> Result<(), String> {
        self.finish();
        let default = pulse::default_sink()?;
        let sink = eq
            .filter(|o| o.node_name() == default)
            .and_then(|o| o.routes.as_ref())
            .map_or(default.as_str(), |routes| routes.original())
            .to_owned();
        let devices = devices(input, &sink)?;
        let temporary = if live.is_none() {
            Some(Output::microphone(settings, input, channel)?)
        } else {
            None
        };
        let source = live.or(temporary.as_ref()).unwrap().mic_name().to_owned();
        let deadline = Instant::now() + Duration::from_millis(500);
        while !pulse::recording_devices()?
            .iter()
            .any(|(key, _)| *key == source)
        {
            if Instant::now() >= deadline {
                return Err(t("Microphone unavailable", "Микрофон недоступен").into());
            }
            thread::sleep(Duration::from_millis(5));
        }
        let (stop, rx) = mpsc::channel();
        self.sink.clone_from(&sink);
        let worker = thread::Builder::new()
            .name("mic-monitor".into())
            .spawn(move || monitor(&source, &sink, rx))
            .map_err(|e| format!("{e}"))?;
        self.temporary = temporary;
        self.job = Some(Job {
            stop,
            worker,
            input: input.into(),
            devices,
            next: Instant::now(),
        });
        Ok(())
    }
    pub fn poll(
        &mut self,
        input: &str,
        settings: &Settings,
        channel: MicChannel,
    ) -> Result<(), String> {
        let Some(job) = &mut self.job else {
            return Ok(());
        };
        if job.worker.is_finished() {
            let result = self.job.take().unwrap().finish();
            self.temporary = None;
            return result;
        }
        let result = (|| {
            if job.input != input || settings.muted {
                return Ok(false);
            }
            if Instant::now() >= job.next {
                job.next = Instant::now() + Duration::from_millis(150);
                if devices(input, &self.sink)? != job.devices {
                    return Ok(false);
                }
            }
            if let Some(out) = &mut self.temporary {
                out.update_channel(settings, channel)?;
            }
            Ok(true)
        })();
        if !matches!(result, Ok(true)) {
            self.stop();
        }
        result.map(|_| ())
    }
}
