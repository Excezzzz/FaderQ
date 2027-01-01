// Output chains belong to this process. No policy files or default-device changes.
use crate::{
    App,
    eq::Settings,
    i18n::t,
    output::{Mirror, Output},
    pulse::{self, Change},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::{self, SyncSender, TrySendError},
    thread::JoinHandle,
    time::{Duration, Instant},
};

type Sends = BTreeMap<String, BTreeSet<String>>;
#[derive(Default, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Matrix {
    pub sends: Sends,
    pub inputs: BTreeMap<String, String>,
    pub profiles: BTreeMap<String, String>,
    pub labels: BTreeMap<String, String>,
}
pub fn internal(name: &str) -> bool {
    name.starts_with("faderq.bus.") || name.starts_with("faderq.mirror.")
}

#[derive(Default, Clone, PartialEq)]
struct Plan {
    automatic: bool,
    primary: Option<(String, String)>,
    sends: Sends,
    outputs: BTreeMap<String, Settings>,
    existing: BTreeMap<String, String>,
    inputs: BTreeMap<String, String>,
    inspect: bool,
}
pub type Ports = Vec<(String, String)>;
#[derive(Default)]
pub struct Manager {
    pub capture: std::sync::Arc<std::sync::Mutex<(Ports, Ports)>>,
    worker: Option<(SyncSender<Plan>, JoinHandle<()>)>,
    last: Plan,
    saved: BTreeMap<String, Settings>,
    next: Option<Instant>,
}
impl Manager {
    pub fn master_settings(
        &self,
        device: &str,
        config: &Matrix,
        active: &str,
    ) -> Option<&Settings> {
        let name = config.profiles.get(device)?;
        if name == active || name.is_empty() {
            return None;
        }
        self.saved.get(name)
    }

    pub fn stop(&mut self) {
        if let Some((tx, job)) = self.worker.take() {
            drop(tx);
            let _ = job.join();
        }
        self.last = Plan::default();
        self.saved.clear();
        self.next = None;
    }
    fn submit(&mut self, plan: Plan) -> Result<(), String> {
        if self.last == plan
            && self
                .worker
                .as_ref()
                .is_some_and(|(_, job)| !job.is_finished())
        {
            return Ok(());
        }
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            let capture = self.capture.clone();
            let job = std::thread::Builder::new()
                .name("output-matrix".into())
                .spawn(move || {
                    let mut graph = Graph::default();
                    let mut recording = crate::capture_routes::CaptureRoutes::default();
                    let mut routed = false;
                    let mut read_at = Instant::now();
                    let mut plan = Plan::default();
                    let mut error = None;
                    loop {
                        match rx.recv_timeout(Duration::from_millis(450)) {
                            Ok(next) => plan = next,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                        let mut failure = graph.sync(&plan).err();
                        if routed || !plan.inputs.is_empty() {
                            let result = recording.sync(&plan.inputs);
                            routed = !plan.inputs.is_empty() || result.is_err();
                            failure = failure.or(result.err());
                        }
                        if plan.inspect && Instant::now() >= read_at {
                            read_at = Instant::now() + Duration::from_millis(400);
                            match crate::capture_routes::snapshot() {
                                Ok(ports) => *capture.lock().unwrap() = ports,
                                Err(e) => failure = Some(e),
                            }
                        }
                        if failure != error
                            && let Some(e) = &failure
                        {
                            crate::notices::post(format!("I/O · {e}"), true);
                        }
                        error = failure;
                    }
                    recording.restore();
                    graph.restore();
                })
                .map_err(|e| e.to_string())?;
            self.worker = Some((tx, job));
        }
        match self.worker.as_ref().unwrap().0.try_send(plan.clone()) {
            Ok(()) => self.last = plan,
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => {
                self.stop();
                return Err("I/O worker stopped".into());
            }
        }
        Ok(())
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        self.stop();
    }
}

impl App {
    pub(crate) fn sync_matrix(&mut self) {
        let now = Instant::now();
        if self.session.matrix.next.is_some_and(|at| at > now) {
            return;
        }
        let config = &self.mix.state.matrix;
        let inspect = self.mode == crate::Mode::Io && !self.session.settings_open;
        if !inspect
            && !self.session.prefs.auto_eq
            && config.inputs.is_empty()
            && config.sends.is_empty()
            && self.session.matrix.worker.is_none()
        {
            return;
        }
        self.session.matrix.next = Some(now + Duration::from_millis(60));
        let mut plan = Plan {
            // Do not claim fallback streams while the main EQ is reconnecting.
            automatic: self.session.prefs.auto_eq && self.output.is_some(),
            primary: self.output.as_ref().and_then(|eq| {
                eq.routes
                    .as_ref()
                    .map(|r| (eq.node_name().to_owned(), r.original().to_owned()))
            }),
            inputs: config.inputs.clone(),
            inspect,
            ..Default::default()
        };
        for (key, outputs) in &config.sends {
            let actual = self
                .mix
                .apps
                .iter()
                .find(|c| &c.key == key)
                .map_or(key.as_str(), |c| c.endpoint_key());
            plan.sends.insert(actual.to_owned(), outputs.clone());
        }
        let mut destinations: BTreeSet<_> = config.sends.values().flatten().collect();
        if plan.automatic {
            destinations.extend(self.mix.sinks.iter().map(|s| &s.key));
        }
        for output in destinations {
            if !crate::routing::external(output) {
                continue;
            }
            let settings = match config.profiles.get(output) {
                Some(name) if name.is_empty() => {
                    plan.existing.insert(output.clone(), output.clone());
                    continue;
                }
                Some(name) if name != &self.session.active => {
                    if !self.session.matrix.saved.contains_key(name) {
                        match self.output_profile(name) {
                            Ok(s) => {
                                self.session.matrix.saved.insert(name.clone(), s);
                            }
                            Err(e) => {
                                self.session
                                    .notices
                                    .track_warning("output-profile", &format!("{name} · {e}"));
                                continue;
                            }
                        }
                    }
                    self.session.matrix.saved[name].clone()
                }
                _ => {
                    let mut s = self.eq.settings.clone();
                    if !self.session.prefs.auto_eq {
                        s.bypass = true;
                        s.master = 1.;
                    }
                    s
                }
            };
            // The main filter already feeds this device. Apply its saved profile
            // there instead of creating a second selectable sink for the same card.
            if let Some((eq, primary)) = &plan.primary
                && primary == output
            {
                plan.existing.insert(output.clone(), eq.clone());
            } else {
                plan.outputs.insert(output.clone(), settings);
            }
        }
        if let Err(e) = self.session.matrix.submit(plan) {
            self.error = e
        }
    }
}

#[derive(Default)]
struct Graph {
    mirrors: BTreeMap<Vec<String>, Mirror>,
    buses: BTreeMap<String, Output>,
    // Stream serial -> original sink and last destination set by this graph.
    moves: BTreeMap<u64, (String, String)>,
    id: u64,
}
impl Graph {
    fn sync(&mut self, plan: &Plan) -> Result<(), String> {
        if !plan.automatic
            && plan.sends.is_empty()
            && self.moves.is_empty()
            && self.buses.is_empty()
        {
            return Ok(());
        }
        let sinks = pulse::sinks()?;
        let streams = pulse::playback()?;
        let destination = |id| sinks.iter().find(|s| s.index == id).map(|s| s.key.as_str());
        let present = |key: &str| sinks.iter().find(|s| s.key == key);
        let mut used = BTreeSet::new();
        let mut copies = BTreeSet::new();
        let mut failure = None;
        let mut targets = BTreeMap::new();
        for ch in &streams {
            // The same app may have two streams pinned to different devices.
            // Follow the physical sink behind our last move until the user moves it.
            let Some(current) = destination(ch.sink) else {
                continue;
            };
            let before = self
                .moves
                .get(&ch.serial)
                .filter(|(_, last)| last == current)
                .map_or(current, |(name, _)| name.as_str());
            let physical = plan
                .primary
                .as_ref()
                .filter(|(eq, _)| eq == before)
                .map_or(before, |(_, device)| device.as_str());
            let automatic;
            let outputs = if let Some(explicit) = plan.sends.get(&ch.key) {
                explicit
            } else if plan.automatic
                && (plan.outputs.contains_key(physical)
                    || plan.existing.contains_key(physical)
                    || self.buses.contains_key(physical))
            {
                automatic = BTreeSet::from([physical.to_owned()]);
                &automatic
            } else {
                continue;
            };
            let mut names = vec![];
            for key in outputs {
                if present(key).is_none() {
                    if let Some(bus) = self.buses.get(key) {
                        names.push(bus.node_name().to_owned());
                        used.insert(key.clone());
                    }
                    failure = Some(format!("{} · {key}", t("Output offline", "Выход отключён")));
                    continue;
                };
                if let Some(target) = plan.existing.get(key) {
                    if present(target).is_some() {
                        names.push(target.clone());
                    }
                    continue;
                }
                let Some(settings) = plan.outputs.get(key) else {
                    continue;
                };
                if !used.contains(key) {
                    if !self.buses.contains_key(key) {
                        self.id += 1;
                        match Output::bus(settings, key, self.id) {
                            Ok(bus) => {
                                self.buses.insert(key.clone(), bus);
                            }
                            Err(e) => {
                                failure = Some(e);
                                continue;
                            }
                        }
                    }
                    let bus = self.buses.get_mut(key).unwrap();
                    if let Err(e) = bus.update(settings) {
                        failure = Some(e);
                        continue;
                    }
                    used.insert(key.clone());
                }
                names.push(self.buses[key].node_name().to_owned());
            }
            let target = match names.len() {
                0 => continue,
                1 => names.pop().unwrap(),
                _ => {
                    if !self.mirrors.contains_key(&names) {
                        self.id += 1;
                        match Mirror::new(&names, self.id) {
                            Ok(m) => {
                                self.mirrors.insert(names.clone(), m);
                            }
                            Err(e) => {
                                failure = Some(e);
                                continue;
                            }
                        }
                    }
                    let target = self.mirrors[&names].node_name().to_owned();
                    copies.insert(names);
                    target
                }
            };
            targets.insert(ch.serial, target);
        }
        self.moves
            .retain(|serial, _| streams.iter().any(|ch| ch.serial == *serial));
        for ch in &streams {
            let Some(current) = destination(ch.sink) else {
                continue;
            };
            if self
                .moves
                .get(&ch.serial)
                .is_some_and(|(_, last)| last != current)
            {
                self.moves.remove(&ch.serial);
            }
            if let Some(target) = targets.get(&ch.serial) {
                // Registration in pipewire-pulse can lag the native registry by a tick.
                if current == target || present(target).is_none() {
                    continue;
                }
                if let Err(e) = pulse::change(None, Change::Move(ch.index, target)) {
                    failure = Some(e);
                    continue;
                }
                let before = self
                    .moves
                    .get(&ch.serial)
                    .map_or(current, |v| &v.0)
                    .to_owned();
                self.moves.insert(ch.serial, (before, target.clone()));
            } else if let Some((before, last)) = self.moves.get(&ch.serial) {
                if current == last {
                    let to = if present(before).is_some() {
                        before.clone()
                    } else {
                        pulse::default_sink()?
                    };
                    if !internal(&to)
                        && let Err(e) = pulse::change(None, Change::Move(ch.index, &to))
                    {
                        failure = Some(e);
                        continue;
                    }
                }
                self.moves.remove(&ch.serial);
            }
        }
        // Keep the old chain until the replacement has been registered and linked.
        self.mirrors.retain(|names, m| {
            copies.contains(names) || self.moves.values().any(|v| v.1 == m.node_name())
        });
        self.buses.retain(|key, bus| {
            used.contains(key)
                || self.moves.values().any(|v| v.1 == bus.node_name())
                || self.mirrors.keys().flatten().any(|n| n == bus.node_name())
        });
        failure.map_or(Ok(()), Err)
    }
    fn restore(&mut self) {
        let _ = self.sync(&Plan::default());
    }
}
