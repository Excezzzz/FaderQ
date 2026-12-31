// Non-blocking PulseAudio capture. Consume fragments in place, keeping only peak levels.
use libpulse_binding as pulse;
use pulse::{
    context,
    mainloop::standard::{IterateResult, Mainloop},
    sample::{Format, Spec},
    stream::{self, PeekResult, Stream},
};
use std::time::{Duration, Instant};

struct Capture {
    streams: Vec<Stream>,
    context: context::Context,
    main: Mainloop,
    names: [String; 2],
    started: Instant,
}
impl Drop for Capture {
    fn drop(&mut self) {
        for stream in &mut self.streams {
            let _ = stream.disconnect();
        }
        self.context.disconnect();
    }
}
fn peak(data: &[u8]) -> f32 {
    data.as_chunks::<4>()
        .0
        .iter()
        .map(|v| f32::from_le_bytes(*v).abs())
        .fold(0., f32::max)
}
impl Capture {
    fn new(input: &str, output: &str) -> Result<Self, ()> {
        let main = Mainloop::new().ok_or(())?;
        let mut context = context::Context::new(&main, "FaderQ Meters").ok_or(())?;
        context
            .connect(None, context::FlagSet::NOAUTOSPAWN, None)
            .map_err(|_| ())?;
        Ok(Self {
            streams: vec![],
            context,
            main,
            names: [input.into(), output.into()],
            started: Instant::now(),
        })
    }
    fn read(
        &mut self,
        calibration: &mut crate::calibrate::Calibration,
    ) -> Result<Option<[f32; 2]>, ()> {
        for _ in 0..12 {
            match self.main.iterate(false) {
                IterateResult::Success(0) => break,
                IterateResult::Success(_) => (),
                _ => return Err(()),
            }
        }
        let waiting = || {
            if self.started.elapsed() > Duration::from_secs(3) {
                Err(())
            } else {
                Ok(None)
            }
        };
        match self.context.get_state() {
            context::State::Failed | context::State::Terminated => return Err(()),
            context::State::Ready => (),
            _ => return waiting(),
        }
        if self.streams.is_empty() {
            let spec = Spec {
                format: Format::F32le,
                channels: 2,
                rate: 48000,
            };
            let attr = pulse::def::BufferAttr {
                maxlength: 48000 * 8 / 4,
                fragsize: 48000 * 8 / 50,
                tlength: u32::MAX,
                prebuf: u32::MAX,
                minreq: u32::MAX,
            };
            for name in &self.names {
                let mut stream =
                    Stream::new(&mut self.context, "Peak meter", &spec, None).ok_or(())?;
                stream
                    .connect_record(
                        Some(name),
                        Some(&attr),
                        stream::FlagSet::DONT_MOVE | stream::FlagSet::ADJUST_LATENCY,
                    )
                    .map_err(|_| ())?;
                self.streams.push(stream);
            }
        }
        let mut peaks = [0.; 2];
        for (i, (stream, value)) in self.streams.iter_mut().zip(&mut peaks).enumerate() {
            match stream.get_state() {
                stream::State::Ready => (),
                stream::State::Failed | stream::State::Terminated => return Err(()),
                _ => return waiting(),
            }
            while stream.readable_size().unwrap_or(0) > 0 {
                match stream.peek().map_err(|_| ())? {
                    PeekResult::Empty => break,
                    PeekResult::Hole(_) => (),
                    PeekResult::Data(bytes) => {
                        if i == 0 {
                            calibration.push(bytes);
                        }
                        *value = peak(bytes).max(*value);
                    }
                }
                stream.discard().map_err(|_| ())?;
            }
        }
        Ok(Some(peaks))
    }
}
#[derive(Default)]
pub struct Meters {
    capture: Option<Capture>,
    pub calibration: crate::calibrate::Calibration,
    pub levels: Option<[f32; 2]>,
    retry: Option<Instant>,
    last: Option<Instant>,
}
impl Meters {
    pub fn failed(&self) -> bool {
        self.retry.is_some()
    }
    pub fn update(&mut self, input: &str, output: &str) {
        let now = Instant::now();
        if self.retry.is_some_and(|t| t > now) {
            return;
        }
        self.retry = None;
        if self
            .capture
            .as_ref()
            .is_none_or(|c| c.names[0] != input || c.names[1] != output)
        {
            self.calibration = Default::default();
            self.capture = Capture::new(input, output).ok();
            self.levels = None;
        }
        match self
            .capture
            .as_mut()
            .ok_or(())
            .and_then(|capture| capture.read(&mut self.calibration))
        {
            Ok(Some(values)) => {
                let decay = self
                    .last
                    .replace(now)
                    .map_or(0., |t| 24. * now.duration_since(t).as_secs_f32());
                let levels = self.levels.get_or_insert([-90.; 2]);
                for (db, amp) in levels.iter_mut().zip(values) {
                    *db = (20. * amp.log10()).max(*db - decay).max(-90.);
                }
            }
            Ok(None) => (),
            Err(()) => {
                self.calibration = Default::default();
                self.capture = None;
                self.levels = None;
                self.retry = Some(now + Duration::from_secs(3));
            }
        }
    }
}
