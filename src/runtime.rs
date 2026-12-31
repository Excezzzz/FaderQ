// Keep one audio engine alive while native windows open and close on Wayland.
use crate::{App, Mode, Source};
use eframe::{UserEvent, egui};
use std::{
    cell::RefCell,
    fs, io,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, PermissionsExt},
        net::UnixDatagram,
    },
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    platform::wayland::ActiveEventLoopExtWayland,
    window::WindowId,
};

pub fn root() -> io::Result<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| io::Error::other("No configuration directory"))
}
fn session_busy(dir: &Path) -> io::Result<bool> {
    let lock = match fs::File::open(dir.join("session.lock")) {
        Ok(lock) => lock,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    match lock.try_lock() {
        Ok(()) => Ok(false),
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}
pub fn forward(command: &str) -> io::Result<bool> {
    send_to(&root()?.join("FaderQ"), command)
}
fn send_to(dir: &Path, command: &str) -> io::Result<bool> {
    let path = dir.join("control.sock");
    let socket = UnixDatagram::unbound()?;
    socket.set_write_timeout(Some(Duration::from_secs(1)))?;
    // Autostart can hold session.lock while it is still loading the profile.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match socket.send_to(command.as_bytes(), &path) {
            Ok(_) => return Ok(true),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) => {}
            Err(e) => return Err(e),
        }
        if !session_busy(dir)? {
            return Ok(false);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other("FaderQ control socket unavailable"));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
pub fn quit() -> io::Result<()> {
    let dir = root()?.join("FaderQ");
    if !send_to(&dir, "quit")? {
        return Ok(());
    }
    for _ in 0..200 {
        if !session_busy(&dir)? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(io::Error::other("FaderQ is still closing"))
}

// Only the session lock owner may replace a stale endpoint.
struct Control {
    socket: UnixDatagram,
    path: PathBuf,
    inode: u64,
}
impl Control {
    fn bind(path: PathBuf) -> io::Result<Self> {
        let socket = match UnixDatagram::bind(&path) {
            Ok(socket) => socket,
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                if !fs::symlink_metadata(&path)?.file_type().is_socket()
                    || !UnixDatagram::unbound()?
                        .connect(&path)
                        .is_err_and(|e| e.kind() == io::ErrorKind::ConnectionRefused)
                {
                    return Err(e);
                }
                fs::remove_file(&path)?;
                UnixDatagram::bind(&path)?
            }
            Err(e) => return Err(e),
        };
        let inode = fs::symlink_metadata(&path)?.ino();
        let control = Self {
            socket,
            path,
            inode,
        };
        fs::set_permissions(&control.path, fs::Permissions::from_mode(0o600))?;
        control.socket.set_nonblocking(true)?;
        Ok(control)
    }
}
impl Drop for Control {
    fn drop(&mut self) {
        if let Ok(meta) = fs::symlink_metadata(&self.path)
            && meta.file_type().is_socket()
            && meta.ino() == self.inode
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}
pub fn purge(root: &Path) -> io::Result<()> {
    let dir = root.join("FaderQ");
    if dir.is_symlink() {
        return Err(io::Error::other("Refusing to purge a linked directory"));
    }
    if dir.is_dir() {
        let lock = fs::File::create_new(dir.join("session.lock")).or_else(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                fs::File::open(dir.join("session.lock"))
            } else {
                Err(e)
            }
        })?;
        lock.try_lock()
            .map_err(|_| io::Error::other("Quit FaderQ before removing profiles"))?;
        let socket = dir.join("control.sock");
        if fs::symlink_metadata(&socket).is_ok_and(|m| m.file_type().is_socket()) {
            fs::remove_file(socket)?;
        }
        for file in [
            "sound.db",
            "sound.db-shm",
            "sound.db-wal",
            "sound.db-journal",
            "session.json",
            "mixer.json",
            "session.lock",
        ] {
            match fs::remove_file(dir.join(file)) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e),
            }
        }
        if fs::read_dir(&dir)?.next().is_none() {
            fs::remove_dir(dir)?;
        }
    }
    let file = root.join("autostart/faderq.desktop");
    if file.exists()
        && fs::read_to_string(&file)?
            .lines()
            .any(|line| matches!(line, "Name=FaderQ" | "Name=FaderQ by Maltronic"))
    {
        fs::remove_file(file)?;
    }
    Ok(())
}
pub fn clear_profiles() -> io::Result<()> {
    purge(&root()?)
}
pub struct Engine {
    bridge: Option<crate::jack::Bridge>,
    control: Option<Control>,
    pub app: App,
    stop: Arc<AtomicBool>,
    pub background: bool,
    viewport: Option<egui::Context>,
    reopen: bool,
}
impl Engine {
    pub fn new(mut app: App, background: bool) -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let control = if matches!(app.source, Source::Device(_)) {
            for signal in [
                signal_hook::consts::SIGTERM,
                signal_hook::consts::SIGINT,
                signal_hook::consts::SIGHUP,
            ] {
                signal_hook::flag::register(signal, stop.clone())?;
            }
            // Route to the mixer until the compositor actually grants focus.
            app.focused(false);
            Some(Control::bind(root()?.join("FaderQ/control.sock"))?)
        } else {
            None
        };
        Ok(Self {
            bridge: control.is_some().then(crate::jack::Bridge::start),
            app,
            control,
            stop,
            background,
            viewport: None,
            reopen: false,
        })
    }
    fn commands(&mut self, wayland: bool) {
        if let Some(b) = &mut self.bridge {
            b.poll();
        }
        self.app.session.quit |= self.stop.load(Ordering::Relaxed);
        let Some(control) = &self.control else { return };
        let mut bytes = [0; 32];
        let mut show = false;
        // Bound each batch so a burst of launcher requests cannot starve MIDI.
        for _ in 0..32 {
            if self.app.session.quit {
                return;
            }
            let Ok(n) = control.socket.recv(&mut bytes) else {
                break;
            };
            match &bytes[..n] {
                b"quit" => {
                    self.app.session.quit = true;
                    return;
                }
                b"show" => (),
                b"eq" => self.app.switch(Mode::Eq),
                b"--mic" => self.app.switch(Mode::Mic),
                b"--mixer" => self.app.switch(Mode::Mix),
                b"--effects" => self.app.switch(Mode::Effects),
                b"settings" => crate::panel::open_settings(&mut self.app, 0),
                _ => continue, // Includes the --background startup ping.
            }
            show = true;
        }
        if !show {
            return;
        }
        self.background = false;
        if let Some(ctx) = &self.viewport {
            // winit cannot focus or unminimize a Wayland surface. Replace the
            // inactive window via the existing event loop, keeping this engine.
            if wayland && self.app.session.unfocused {
                self.reopen = true;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }
    }
    fn update(&mut self, ctx: &egui::Context) -> Duration {
        if self.background || self.app.session.unfocused {
            self.app.session.notices.poll(ctx);
            if self.app.session.notices.restart.is_some() {
                self.app.finish_update();
            }
            self.app.tick(ctx);
            self.app.sync_audio(ctx);
            Duration::from_millis(20)
        } else {
            // The focused window drives the mixer in App::draw.
            Duration::from_millis(50)
        }
    }
    pub fn closed(&mut self) {
        self.viewport = None;
        self.app.focused(false);
        if std::mem::take(&mut self.reopen) {
            return;
        }
        self.app.session.preview.stop();
        self.app.session.settings_open = false;
        self.app.session.meters = Default::default();
        self.app.session.analyzer = Default::default();
        self.app.session.quit |= self.control.is_none() || !self.app.session.prefs.background;
        if self.app.session.notices.restart.is_none() {
            self.background = !self.app.session.quit;
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        // Stop accepting launches while restoring routes, still under session.lock.
        self.control.take();
        self.bridge.take();
        self.app.save_session(true);
        self.app.session.preview.stop();
        self.app.session.matrix.stop();
        self.app.mix.release();
        self.app.stop_output();
        self.app.mic_output.take();
    }
}
pub struct Window(pub Rc<RefCell<Engine>>);
impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let mut engine = self.0.borrow_mut();
        engine.viewport.get_or_insert_with(|| ctx.clone());
        engine.app.draw(ctx);
        if engine.app.session.quit
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Q))
        {
            engine.app.session.quit = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
// Wayland destroys dropped windows on the next event-loop iteration. Continue
// dispatching events in tray mode, even while there is no renderer.
pub struct Host {
    engine: Rc<RefCell<Engine>>,
    gui: Option<eframe::EframeWinitApplication<'static>>,
    ctx: egui::Context,
    next: Instant,
    last_frame: Instant,
    occluded: bool,
    focused: bool,
}
impl Host {
    pub fn new(
        engine: Rc<RefCell<Engine>>,
        gui: Option<eframe::EframeWinitApplication<'static>>,
    ) -> Self {
        let focused = !engine.borrow().app.session.unfocused;
        Self {
            engine,
            gui,
            ctx: Default::default(),
            next: Instant::now(),
            last_frame: Instant::now(),
            occluded: false,
            focused,
        }
    }
    fn sync_focus(&mut self) {
        let mut engine = self.engine.borrow_mut();
        engine.app.focused(self.focused && !self.occluded);
        if !self.occluded
            && let Some(ctx) = &engine.viewport
        {
            ctx.request_repaint();
        }
        self.next = Instant::now();
    }
}

impl ApplicationHandler<UserEvent> for Host {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Some(gui) = &mut self.gui {
            gui.resumed(events);
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.gui.is_none() {
            return;
        }
        match event {
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.sync_focus();
            }
            WindowEvent::Occluded(hidden) => {
                self.occluded = hidden;
                self.sync_focus();
            }
            WindowEvent::RedrawRequested => {
                if self.occluded {
                    return;
                }
                self.last_frame = Instant::now();
            }
            // A hidden surface may not get the redraw eframe waits for.
            WindowEvent::CloseRequested => {
                events.exit();
                return;
            }
            _ => (),
        }
        if let Some(gui) = &mut self.gui {
            gui.window_event(events, id, event);
        }
    }
    fn user_event(&mut self, e: &ActiveEventLoop, mut v: UserEvent) {
        if let Some(gui) = &mut self.gui {
            // Vsync is disabled on Wayland: swapping can otherwise wait forever
            // on a hidden workspace. Pace animation requests independently of MIDI.
            if e.is_wayland() {
                let UserEvent::RequestRepaint { when, .. } = &mut v;
                // Short bursts only. Keep the existing cadence for meters and inactive windows.
                let fast = self.focused
                    && self.engine.borrow().viewport.as_ref().is_some_and(|ctx| {
                        ctx.requested_repaint_last_pass() || ctx.dragged_id().is_some()
                    });
                let interval = Duration::from_millis(if !self.focused {
                    50
                } else if fast {
                    8
                } else {
                    16
                });
                *when = (*when).max(self.last_frame + interval);
            }
            gui.user_event(e, v);
        }
    }
    fn new_events(&mut self, e: &ActiveEventLoop, cause: StartCause) {
        // Recompute the wait every iteration. Leftover Poll or expired timers
        // otherwise spin indefinitely when the compositor withholds frames.
        e.set_control_flow(ControlFlow::Wait);
        if let Some(gui) = &mut self.gui {
            gui.new_events(e, cause);
        }
    }
    fn exiting(&mut self, e: &ActiveEventLoop) {
        if let Some(gui) = &mut self.gui {
            gui.exiting(e);
        }
    }
    fn about_to_wait(&mut self, e: &ActiveEventLoop) {
        if let Some(gui) = &mut self.gui {
            gui.about_to_wait(e);
        }
        if e.exiting() {
            return;
        }
        let now = Instant::now();
        if now >= self.next {
            let mut engine = self.engine.borrow_mut();
            engine.commands(e.is_wayland());
            if engine.app.session.quit || engine.reopen || engine.background != self.gui.is_none() {
                e.exit();
                return;
            }
            let delay = engine.update(&self.ctx);
            self.next = Instant::now() + delay;
        }
        match e.control_flow() {
            ControlFlow::Poll if self.gui.is_some() => (),
            ControlFlow::WaitUntil(t) if t <= self.next => (),
            _ => e.set_control_flow(ControlFlow::WaitUntil(self.next)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purge_preserves_unrelated_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("FaderQ");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("sound.db"), "profile").unwrap();
        fs::write(dir.join("notes"), "mine").unwrap();
        let lock = fs::File::create(dir.join("session.lock")).unwrap();
        lock.lock().unwrap();
        assert!(purge(tmp.path()).is_err());
        lock.unlock().unwrap(); // A simultaneous fork can keep the descriptor alive until exec.
        drop(lock);
        purge(tmp.path()).unwrap();
        assert!(dir.join("notes").exists() && !dir.join("sound.db").exists());
    }

    #[test]
    fn only_stale_datagrams_are_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("control.sock");
        fs::write(&path, "mine").unwrap();
        assert!(Control::bind(path.clone()).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
        fs::remove_file(&path).unwrap();

        let socket = UnixDatagram::bind(&path).unwrap();
        assert!(Control::bind(path.clone()).is_err());
        drop(socket);
        // Parallel tests can briefly inherit the socket between fork and exec.
        let deadline = Instant::now() + Duration::from_secs(1);
        while UnixDatagram::unbound().unwrap().connect(&path).is_ok() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!send_to(tmp.path(), "show").unwrap());
        let control = Control::bind(path.clone()).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        fs::remove_file(&path).unwrap();
        fs::write(&path, "replacement").unwrap();
        drop(control);
        assert!(path.is_file());
    }

    #[test]
    fn launch_during_autostart_reaches_the_lock_owner() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = fs::File::create(tmp.path().join("session.lock")).unwrap();
        lock.lock().unwrap();
        std::thread::scope(|scope| {
            let client = scope.spawn(|| send_to(tmp.path(), "--effects").unwrap());
            std::thread::sleep(Duration::from_millis(50));
            let control = Control::bind(tmp.path().join("control.sock")).unwrap();
            assert!(client.join().unwrap());
            let mut buf = [0; 32];
            let n = control.socket.recv(&mut buf).unwrap();
            assert_eq!(&buf[..n], b"--effects");
        });
        assert!(!tmp.path().join("control.sock").exists());
    }

    #[test]
    fn unfocused_and_closed_mix_without_a_renderer() {
        use crate::{Monitor, eq::Eq, midi, mixer::Mixer, zoom};
        let profile = zoom::profile();
        let packets = midi::recording();
        let app = App {
            transport: Default::default(),
            session: Default::default(),
            eq: Eq::new(&zoom::FREQ),
            mic: Eq::new(&zoom::MIC_FREQ),
            output: None,
            mic_output: None,
            error: String::new(),
            mode: Mode::Eq,
            mix: Mixer::new(zoom::FREQ.len(), false),
            journal: false,
            state: Monitor::new(&profile),
            profile,
            source: Source::Replay(Default::default()),
            status: String::new(),
            next: Instant::now(),
        };
        let mut engine = Engine::new(app, false).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        engine.control = Some(Control::bind(tmp.path().join("control.sock")).unwrap());
        let eq = engine.app.eq.settings.clone();
        let ctx = egui::Context::default();
        for closed in [false, true] {
            engine.app.focused(true);
            if closed {
                engine.closed();
                assert!(engine.background && !engine.app.session.quit);
                assert!(send_to(tmp.path(), "ping").unwrap());
                engine.commands(true);
                assert!(engine.background);
            } else {
                engine.app.focused(false);
            }
            assert!(engine.app.session.unfocused);
            engine.app.source = Source::Replay(packets.clone().into());
            engine.app.state = Monitor::new(&engine.app.profile);
            engine.app.mix = Mixer::new(zoom::FREQ.len(), false);
            engine.app.mix.demo();
            let original = engine.app.mix.strips[0].level;
            for _ in &packets {
                engine.app.next = Instant::now();
                engine.update(&ctx);
            }
            assert_eq!(engine.app.state.count, packets.len());
            assert_ne!(engine.app.mix.strips[0].level, original);
            assert_eq!(engine.app.eq.settings, eq);
        }
        assert!(send_to(tmp.path(), "--effects").unwrap());
        engine.commands(true);
        assert!(!engine.background);
        assert_eq!(engine.app.mode, Mode::Effects);
        engine.closed();
        assert!(send_to(tmp.path(), "quit").unwrap());
        engine.commands(true);
        assert!(engine.app.session.quit);
    }
}
