use std::ffi::{CString, c_char, c_int, c_void};
use std::ptr::{NonNull, null};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::time::{Duration, Instant};

const MAX_AGE: Duration = Duration::from_millis(60);
type Block = (Instant, Vec<f32>, String);

#[derive(Default)]
pub struct Monitor {
    worker: Option<(SyncSender<Block>, Receiver<String>)>,
    failure: Option<String>,
}

impl Monitor {
    pub fn push(&mut self, pcm: &[f32], sink: &str) {
        if pcm.len() < 2 {
            return;
        }
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel(5);
            let (errors, reports) = mpsc::sync_channel(1);
            if let Err(err) = std::thread::Builder::new()
                .name("pad-monitor".into())
                .spawn(move || playback(rx, errors))
            {
                self.failure = Some(err.to_string());
                return;
            }
            self.worker = Some((tx, reports));
        }
        // Bound catch-up after a stalled UI and keep complete stereo frames.
        let pcm = &pcm[..pcm.len() & !1];
        let recent = &pcm[pcm.len().saturating_sub(48 * 2 * 60)..];
        let (tx, _) = self.worker.as_ref().unwrap();
        // On overload, skip this block instead of waiting for the audio server.
        if let Err(TrySendError::Disconnected(_)) =
            tx.try_send((Instant::now(), recent.to_vec(), sink.to_owned()))
        {
            self.worker = None;
            self.failure = Some("FaderQ Soundpad worker stopped".into());
        }
    }

    pub fn error(&mut self) -> Option<String> {
        self.failure
            .take()
            .or_else(|| self.worker.as_ref()?.1.try_recv().ok())
    }
}

fn playback(rx: Receiver<Block>, errors: SyncSender<String>) {
    while let Ok(first) = rx.recv() {
        if let Err(code) = play_session(&rx, first) {
            let _ = errors.try_send(format!("FaderQ Soundpad: PulseAudio error {code}"));
            // Avoid reconnecting on every UI tick while the server is down.
            std::thread::sleep(Duration::from_millis(500));
            while rx.try_recv().is_ok() {}
        }
    }
}

fn play_session(rx: &Receiver<Block>, first: Block) -> Result<(), c_int> {
    let mut sink = first.2;
    let mut stream = Stream::open(&sink)?;
    // A Pulse simple stream that runs dry can stall on the next short hit.
    // Let the server pace silence between hits instead of waiting on the UI.
    const SILENCE: [f32; 480] = [0.; 480];
    let mut last = Instant::now();
    stream.write(&first.1)?;
    loop {
        match rx.try_recv() {
            Ok((sent, pcm, destination)) => {
                if destination != sink {
                    stream = Stream::open(&destination)?;
                    sink = destination;
                }
                if sent.elapsed() <= MAX_AGE {
                    stream.write(&pcm)?;
                    last = Instant::now();
                }
            }
            Err(TryRecvError::Disconnected) => return Ok(()),
            Err(TryRecvError::Empty) => {
                if last.elapsed() > Duration::from_secs(2) {
                    return Ok(());
                }
                stream.write(&SILENCE)?;
            }
        }
    }
}

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

#[link(name = "pulse-simple")]
unsafe extern "C" {
    fn pa_simple_new(
        server: *const c_char,
        name: *const c_char,
        direction: c_int,
        device: *const c_char,
        stream: *const c_char,
        spec: *const SampleSpec,
        map: *const c_void,
        attr: *const BufferAttr,
        error: *mut c_int,
    ) -> *mut c_void;
    fn pa_simple_write(
        s: *mut c_void,
        data: *const c_void,
        bytes: usize,
        error: *mut c_int,
    ) -> c_int;
    fn pa_simple_free(s: *mut c_void);
}

struct Stream(NonNull<c_void>);

impl Stream {
    fn open(sink: &str) -> Result<Self, c_int> {
        let device = CString::new(sink).map_err(|_| 3)?;
        let spec = SampleSpec {
            format: if cfg!(target_endian = "little") { 5 } else { 6 }, // PA_SAMPLE_FLOAT32NE
            rate: 48_000,
            channels: 2,
        };
        const BYTES_PER_MS: u32 = 48 * 2 * 4;
        let attr = BufferAttr {
            maxlength: 60 * BYTES_PER_MS,
            tlength: 20 * BYTES_PER_MS,
            prebuf: 1,
            minreq: 5 * BYTES_PER_MS,
            fragsize: u32::MAX,
        };
        let mut error = 0;
        // Pulse copies the spec and attributes. The sink string stays alive until pa_simple_new returns.
        let ptr = unsafe {
            pa_simple_new(
                null(),
                c"FaderQ Soundpad".as_ptr(),
                1,
                if sink.is_empty() {
                    null()
                } else {
                    device.as_ptr()
                },
                c"Soundpad".as_ptr(),
                &spec,
                null(),
                &attr,
                &mut error,
            )
        };
        NonNull::new(ptr).map(Self).ok_or(error)
    }

    fn write(&self, pcm: &[f32]) -> Result<(), c_int> {
        if pcm.is_empty() {
            return Ok(());
        }
        let mut error = 0;
        // The worker owns the stream and the slice outlives this blocking call.
        let result = unsafe {
            pa_simple_write(
                self.0.as_ptr(),
                pcm.as_ptr().cast(),
                size_of_val(pcm),
                &mut error,
            )
        };
        if result < 0 { Err(error) } else { Ok(()) }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe { pa_simple_free(self.0.as_ptr()) }
    }
}
