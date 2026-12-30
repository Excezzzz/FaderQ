use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Bridge(Option<Child>);
impl Bridge {
    pub fn start() -> Self {
        // A separate graph owner can put back the original links even when
        // the UI exits unexpectedly. Never inherit its stdin in other children.
        match std::env::current_exe().and_then(|path| {
            Command::new(path)
                .arg("--jack-worker")
                .stdin(Stdio::piped())
                .spawn()
        }) {
            Ok(child) => Self(Some(child)),
            Err(e) => {
                eprintln!("JACK routing unavailable: {e}");
                Self(None)
            }
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            drop(child.stdin.take());
            let deadline = Instant::now() + Duration::from_secs(2);
            while matches!(child.try_wait(), Ok(None)) {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    unsafe extern "C" {
        fn fq_jack_worker() -> i32;
    }
    // SAFETY: single-use entry point, isolated PipeWire main loop.
    if unsafe { fq_jack_worker() } == 0 {
        Ok(())
    } else {
        Err("JACK routing unavailable".into())
    }
}
