use ksni::{MenuItem, blocking::TrayMethods, menu::StandardItem};

pub struct Tray;
pub struct Registration(ksni::blocking::Handle<Tray>);

impl Drop for Registration {
    fn drop(&mut self) {
        // Close the D-Bus service before its event stream and handle disappear.
        self.0.shutdown().wait();
    }
}

pub fn start() -> Option<Registration> {
    // At login the panel may appear after FaderQ. Keep the item registered
    // on D-Bus and let ksni follow the watcher's owner changes.
    Tray.assume_sni_available(true)
        .spawn()
        .map_err(|e| eprintln!("Tray unavailable: {e}"))
        .ok()
        .map(Registration)
}
fn send(command: &str) {
    match crate::runtime::forward(command) {
        Ok(true) => (),
        Ok(false) => eprintln!("Tray: control socket unavailable"),
        Err(e) => eprintln!("Tray: {e}"),
    }
}
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "FaderQ".into()
    }
    fn title(&self) -> String {
        crate::TITLE.into()
    }
    fn activate(&mut self, _: i32, _: i32) {
        send("show");
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data: crate::identity::tray_argb(),
        }]
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |title: &str, command: &'static str| {
            StandardItem {
                label: title.into(),
                activate: Box::new(move |_| send(command)),
                ..Default::default()
            }
            .into()
        };
        vec![
            item("Open FaderQ", "show"),
            MenuItem::Separator,
            item("Equalizer", "eq"),
            item("Mixer", "--mixer"),
            item("Microphone", "--mic"),
            item("Effects", "--effects"),
            item("Settings", "settings"),
            MenuItem::Separator,
            item("Quit", "quit"),
        ]
    }
}
