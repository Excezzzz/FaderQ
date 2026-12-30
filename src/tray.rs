use crate::i18n::t;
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
        .map_err(|e| {
            report(format!(
                "{}: {e}",
                t("Tray unavailable", "Системный трей недоступен")
            ))
        })
        .ok()
        .map(Registration)
}
fn report(message: String) {
    eprintln!("{message}");
    crate::notices::post(message, true);
}
fn send(command: &str) {
    match crate::runtime::forward(command) {
        Ok(true) => (),
        Ok(false) => report(
            t(
                "Tray: control socket unavailable",
                "Трей: сокет управления недоступен",
            )
            .to_string(),
        ),
        Err(e) => report(format!("{}: {e}", t("Tray", "Трей"))),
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
    // Overriding this hook makes ksni rebuild cached labels on menu open.
    fn menu_about_to_show(&mut self) {}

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
            item(t("Open FaderQ", "Открыть FaderQ"), "show"),
            MenuItem::Separator,
            item(t("Equalizer", "Эквалайзер"), "eq"),
            item(t("Mixer", "Микшер"), "--mixer"),
            item(t("Microphone", "Микрофон"), "--mic"),
            item(t("Effects", "Эффекты"), "--effects"),
            item(t("Settings", "Настройки"), "settings"),
            MenuItem::Separator,
            item(t("Quit", "Выйти"), "quit"),
        ]
    }
}
