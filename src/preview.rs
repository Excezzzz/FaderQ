// Fixed-length, memory-only preview. Recording ends before playback starts.
use crate::i18n::t;
use crate::pulse::Client;
use libpulse_binding::{
    def::BufferAttr,
    mainloop::standard::IterateResult,
    operation::{Operation, State as OpState},
    sample::{Format, Spec},
    stream::{FlagSet, PeekResult, SeekMode, State, Stream},
};
use std::time::{Duration, Instant};
const BYTES: usize = 48000 * 2 * 2 * 4;
struct Job {
    drain: Option<Operation<dyn FnMut(bool)>>,
    stream: Stream,
    client: Client,
    data: Vec<u8>,
    playback: bool,
    offset: usize,
    started: Instant,
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Some(op) = &mut self.drain
            && op.get_state() == OpState::Running
        {
            op.cancel();
        }
        let _ = self.stream.disconnect();
    }
}
fn stream(c: &mut Client, source: Option<&str>) -> Result<Stream, String> {
    let spec = Spec {
        format: Format::S16le,
        rate: 48000,
        channels: 2,
    };
    let mut st = Stream::new(&mut c.ctx, "Microphone preview", &spec, None).ok_or(t(
        "Preview stream unavailable",
        "Поток проверки микрофона недоступен",
    ))?;
    let attr = BufferAttr {
        maxlength: 192000,
        tlength: 38400,
        prebuf: u32::MAX,
        minreq: 4800,
        fragsize: 4800,
    };
    match source {
        Some(name) => st.connect_record(Some(name), Some(&attr), FlagSet::DONT_MOVE),
        None => st.connect_playback(None, Some(&attr), FlagSet::empty(), None, None),
    }
    .map_err(|e| format!("{e}"))?;
    Ok(st)
}
impl Job {
    fn poll(&mut self) -> Result<bool, String> {
        if self.started.elapsed() > Duration::from_secs(8) {
            return Err(t(
                "Audio preview timed out",
                "Время проверки микрофона истекло",
            )
            .into());
        }
        for _ in 0..32 {
            match self.client.main.iterate(false) {
                IterateResult::Success(0) => break,
                IterateResult::Success(_) => (),
                _ => {
                    return Err(t(
                        "Preview disconnected",
                        "Соединение прервано при проверке микрофона",
                    )
                    .into());
                }
            }
        }
        match self.stream.get_state() {
            State::Ready => (),
            State::Terminated | State::Failed => {
                return Err(t(
                    "Preview stream failed",
                    "Ошибка аудиопотока при проверке микрофона",
                )
                .into());
            }
            _ => return Ok(false),
        }
        if let Some(drain) = &self.drain {
            return match drain.get_state() {
                OpState::Done => Ok(true),
                OpState::Running => Ok(false),
                _ => Err(t("Playback interrupted", "Воспроизведение прервано").into()),
            };
        }
        if self.playback {
            let size = self
                .stream
                .writable_size()
                .unwrap_or(0)
                .min(BYTES - self.offset);
            if size > 0 {
                self.stream
                    .write_copy(
                        &self.data[self.offset..self.offset + size],
                        0,
                        SeekMode::Relative,
                    )
                    .map_err(|e| format!("{e}"))?;
                self.offset += size;
            }
            if self.offset == BYTES {
                self.drain = Some(self.stream.drain(None));
            }
        } else {
            while self.data.len() < BYTES && self.stream.readable_size().unwrap_or(0) > 0 {
                let left = BYTES - self.data.len();
                match self.stream.peek().map_err(|e| format!("{e}"))? {
                    PeekResult::Empty => break,
                    PeekResult::Hole(n) => self.data.resize(self.data.len() + n.min(left), 0),
                    PeekResult::Data(buf) => {
                        self.data.extend_from_slice(&buf[..buf.len().min(left)])
                    }
                }
                self.stream.discard().map_err(|e| format!("{e}"))?;
            }
            if self.data.len() == BYTES {
                self.stream.disconnect().map_err(|e| format!("{e}"))?;
                self.stream = stream(&mut self.client, None)?;
                self.playback = true;
                self.started = Instant::now();
            }
        }
        Ok(false)
    }
}
#[derive(Default)]
pub struct Preview {
    job: Option<Job>,
    temporary: Option<crate::output::Output>,
}
impl Preview {
    pub fn label(&self) -> &'static str {
        match &self.job {
            None => t("Test · 4 s", "Проверка · 4 с"),
            Some(job) if job.playback => t("Stop playback", "Остановить воспроизведение"),
            Some(_) => t("Stop recording", "Остановить запись"),
        }
    }
    pub fn source(&self) -> Option<&str> {
        self.temporary.as_ref().map(|o| o.mic_name())
    }
    pub fn active(&self) -> bool {
        self.job.is_some()
    }
    pub fn stop(&mut self) {
        self.job = None;
        self.temporary = None;
    }
    pub fn temporary(
        &mut self,
        source: &str,
        settings: &crate::eq::Settings,
        channel: crate::output::MicChannel,
    ) -> Result<(), String> {
        let out = crate::output::Output::microphone(settings, source, channel)?;
        self.start(out.mic_name())?;
        self.temporary = Some(out);
        Ok(())
    }
    pub fn start(&mut self, source: &str) -> Result<(), String> {
        self.stop();
        let mut client = Client::new("FaderQ Preview")?;
        let stream = stream(&mut client, Some(source))?;
        self.job = Some(Job {
            client,
            stream,
            drain: None,
            data: Vec::with_capacity(BYTES),
            playback: false,
            offset: 0,
            started: Instant::now(),
        });
        Ok(())
    }
    pub fn poll(&mut self) -> Result<(), String> {
        let Some(job) = self.job.as_mut() else {
            return Ok(());
        };
        let result = job.poll();
        if job.playback {
            self.temporary = None;
        }
        if !matches!(result, Ok(false)) {
            self.stop();
        }
        result.map(|_| ())
    }
}
#[test]
#[ignore = "uses the isolated null sink monitor"]
fn isolated_preview() {
    assert!(
        std::env::var("PULSE_SERVER")
            .unwrap()
            .ends_with("/target/pw-test/pulse/native")
    );
    assert_eq!(crate::pulse::default_sink().unwrap(), "MSD_Test");
    let output =
        crate::output::Output::routed(&crate::eq::Eq::new(&crate::zoom::FREQ).settings).unwrap();
    let mut preview = Preview::default();
    let mut heard = false;
    let eq = crate::eq::Eq::new(&crate::zoom::MIC_FREQ);
    preview
        .temporary("MSD_Input", &eq.settings, Default::default())
        .unwrap();
    while preview.active() {
        preview.poll().unwrap();
        heard |= preview.job.as_ref().is_some_and(|j| j.playback);
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(heard);
    assert!(
        crate::pulse::sinks()
            .unwrap()
            .iter()
            .any(|v| v.key.clone() + ".monitor" == output.monitor())
    );
}
