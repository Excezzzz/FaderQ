//! Keyboard actions are independent of MIDI ports, pickup and the current view.
use crate::{
    App, Mode, eq,
    i18n::t,
    pads::Action,
    scale,
    soundpad::{SLOTS, TOTAL},
    zoom,
};

#[derive(Clone, Copy)]
enum Command {
    Button(Action),
    View(Mode),
    Settings,
    StopSounds,
    SoundPage(usize),
    FaderPage(usize),
    SelectPan(u8),
    Jog(i8),
    Fine,
    MicGain(f32),
    AutoLevel,
    Declick(f32),
    Mix(usize, Strip),
    Eq(bool, EqAction),
}

#[derive(Clone, Copy)]
enum Strip {
    Mute,
    Volume(f32),
    Pan(f32),
    Center,
}

#[derive(Clone, Copy)]
enum EqAction {
    Mute,
    Bypass,
    Level(f32),
    Gain(usize, f32),
    Toggle(usize),
    Select(usize),
    Preset(Option<usize>),
}

// Keep IDs, labels and dispatch together. Only the UI needs to format labels.
fn visit(app: &App, mut add: impl FnMut(&str, &dyn Fn() -> String, Command)) {
    use Command::*;
    for (id, en, ru, cmd) in [
        (
            "media.play",
            "Play / Pause",
            "Пуск / пауза",
            Button(Action::PlayPause),
        ),
        (
            "sounds.stop",
            "Stop all pads",
            "Остановить все пэды",
            StopSounds,
        ),
        ("media.stop", "Stop", "Стоп", Button(Action::Stop)),
        (
            "media.previous",
            "Previous track",
            "Предыдущий трек",
            Button(Action::Previous),
        ),
        (
            "media.next",
            "Next track",
            "Следующий трек",
            Button(Action::Next),
        ),
        ("view.mix", "Show mixer", "Открыть микшер", View(Mode::Mix)),
        (
            "view.eq",
            "Show equalizer",
            "Открыть эквалайзер",
            View(Mode::Eq),
        ),
        (
            "view.mic",
            "Show microphone",
            "Открыть микрофон",
            View(Mode::Mic),
        ),
        (
            "view.effects",
            "Show effects",
            "Открыть эффекты",
            View(Mode::Effects),
        ),
        (
            "view.io",
            "Show inputs / outputs",
            "Открыть входы и выходы",
            View(Mode::Io),
        ),
        (
            "view.soundpad",
            "Show Soundpad",
            "Открыть саундпад",
            View(Mode::Soundpad),
        ),
        (
            "view.bindings",
            "Show bindings",
            "Открыть назначения",
            View(Mode::Bindings),
        ),
        (
            "view.settings",
            "Show settings",
            "Открыть настройки",
            Settings,
        ),
        (
            "faders.previous",
            "Previous fader page",
            "Предыдущая страница фейдеров",
            Button(Action::PrevFaders),
        ),
        (
            "faders.next",
            "Next fader page",
            "Следующая страница фейдеров",
            Button(Action::NextFaders),
        ),
        (
            "sounds.previous",
            "Previous sound page",
            "Предыдущая страница звуков",
            Button(Action::PrevSounds),
        ),
        (
            "sounds.next",
            "Next sound page",
            "Следующая страница звуков",
            Button(Action::NextSounds),
        ),
        (
            "pads.toggle",
            "Switch pad mode",
            "Сменить режим пэдов",
            Button(Action::TogglePads),
        ),
        (
            "pan.previous",
            "Select previous channel",
            "Выбрать предыдущий канал",
            SelectPan(2),
        ),
        (
            "pan.next",
            "Select next channel",
            "Выбрать следующий канал",
            SelectPan(3),
        ),
        (
            "pan.master",
            "Select master",
            "Выбрать мастер",
            SelectPan(1),
        ),
        (
            "pan.center",
            "Center selected pan",
            "Панорама выбранного канала по центру",
            SelectPan(0),
        ),
        (
            "pan.left",
            "Pan selected left",
            "Панорама выбранного канала влево",
            Jog(-1),
        ),
        (
            "pan.right",
            "Pan selected right",
            "Панорама выбранного канала вправо",
            Jog(1),
        ),
        (
            "mic.auto",
            "Microphone · Auto level",
            "Микрофон · Автоуровень",
            AutoLevel,
        ),
        (
            "mic.gain.up",
            "Microphone · Input gain +",
            "Микрофон · Усиление входа +",
            MicGain(1.),
        ),
        (
            "mic.gain.down",
            "Microphone · Input gain −",
            "Микрофон · Усиление входа −",
            MicGain(-1.),
        ),
        (
            "mic.declick.up",
            "Microphone · De-click +",
            "Микрофон · Подавление щелчков +",
            Declick(1.),
        ),
        (
            "mic.declick.down",
            "Microphone · De-click −",
            "Микрофон · Подавление щелчков −",
            Declick(-1.),
        ),
        (
            "pan.fine",
            "Toggle fine adjustment",
            "Переключить точную настройку",
            Fine,
        ),
    ] {
        add(id, &|| t(en, ru).into(), cmd);
    }

    for page in 0..=app
        .last_fader_page()
        .max(app.eq.last_page(app.bank_width()))
        .max(app.mic.last_page(app.bank_width()))
    {
        let n = page + 1;
        add(
            &format!("faders.page.{n}"),
            &|| format!("{} {n}", t("Fader page", "Страница фейдеров")),
            FaderPage(page),
        );
    }
    for page in 0..TOTAL / SLOTS {
        let n = page + 1;
        add(
            &format!("sounds.page.{n}"),
            &|| format!("{} {n}", t("Sound page", "Страница звуков")),
            SoundPage(page),
        );
    }
    let board = &app.session.soundpad;
    for slot in 0..SLOTS {
        let n = slot + 1;
        add(
            &format!("pad.current.{n}"),
            &|| format!("{} {n}", t("Current page · Pad", "Текущая страница · Пэд")),
            Button(Action::Soundpad(board.page() * SLOTS + slot)),
        );
    }
    for i in 0..TOTAL {
        let page = i / SLOTS + 1;
        let slot = i % SLOTS + 1;
        add(
            &format!("pad.{page}.{slot}"),
            &|| {
                format!(
                    "{} {page} / {slot} · {}",
                    t("Soundpad", "Саундпад"),
                    board.name(i)
                )
            },
            Button(Action::Soundpad(i)),
        );
    }

    let master = app.mix.channel_count();
    let offset = app.fader_page() * app.bank_width();
    let fixed = (0..=master).map(|i| (i, None));
    let current = (0..app.bank_width())
        .take_while(|slot| offset + slot < master)
        .map(|slot| (offset + slot, Some(slot + 1)));
    for (i, slot) in fixed.chain(current) {
        let prefix = match slot {
            Some(n) => format!("mix.current.{n}"),
            None if i == master => "mix.master".into(),
            None => format!("mix.{}", i + 1),
        };
        let name = || match slot {
            Some(n) => format!(
                "{} {n}",
                t("Current page · Fader", "Текущая страница · Фейдер")
            ),
            None if i == master => t("Master", "Мастер").into(),
            None => format!("{} {}", t("Channel", "Канал"), i + 1),
        };
        for (suffix, en, ru, op) in [
            ("mute", "Mute", "Мьют", Strip::Mute),
            ("up", "Volume +", "Громкость +", Strip::Volume(1.)),
            ("down", "Volume −", "Громкость −", Strip::Volume(-1.)),
            ("left", "Pan left", "Панорама влево", Strip::Pan(-1.)),
            ("right", "Pan right", "Панорама вправо", Strip::Pan(1.)),
            ("center", "Center pan", "Панорама по центру", Strip::Center),
        ] {
            add(
                &format!("{prefix}.{suffix}"),
                &|| format!("{} · {}", name(), t(en, ru)),
                Mix(i, op),
            );
        }
    }

    for (mic, prefix, eq) in [(false, "eq", &app.eq), (true, "mic", &app.mic)] {
        let name = if mic {
            t("Microphone", "Микрофон")
        } else {
            t("Output EQ", "Эквалайзер выхода")
        };
        for (suffix, en, ru, op) in [
            ("mute", "Mute", "Мьют", EqAction::Mute),
            ("bypass", "Bypass", "Обход", EqAction::Bypass),
            ("up", "Level +", "Уровень +", EqAction::Level(1.)),
            ("down", "Level −", "Уровень −", EqAction::Level(-1.)),
            (
                "selected.up",
                "Selected band +",
                "Выбранная полоса +",
                EqAction::Gain(eq.selected, 1.),
            ),
            (
                "selected.down",
                "Selected band −",
                "Выбранная полоса −",
                EqAction::Gain(eq.selected, -1.),
            ),
            (
                "custom",
                "Custom EQ",
                "Свой эквалайзер",
                EqAction::Preset(None),
            ),
        ] {
            add(
                &format!("{prefix}.{suffix}"),
                &|| format!("{name} · {}", t(en, ru)),
                Eq(mic, op),
            );
        }
        for (i, &(label, _, _)) in presets(mic).iter().enumerate() {
            add(
                &format!("{prefix}.preset.{}", i + 1),
                &|| {
                    format!(
                        "{name} · {}",
                        if i == 0 {
                            t("Reset EQ", "Сбросить эквалайзер")
                        } else {
                            eq::preset_label(label)
                        }
                    )
                },
                Eq(mic, EqAction::Preset(Some(i))),
            );
        }
        for (i, band) in eq.settings.bands.iter().enumerate() {
            for (suffix, en, ru, op) in [
                ("select", "Select", "Выбрать", EqAction::Select(i)),
                ("toggle", "On / off", "Вкл. / выкл.", EqAction::Toggle(i)),
                ("up", "Gain +", "Усиление +", EqAction::Gain(i, 1.)),
                ("down", "Gain −", "Усиление −", EqAction::Gain(i, -1.)),
            ] {
                add(
                    &format!("{prefix}.band.{}.{suffix}", i + 1),
                    &|| {
                        format!(
                            "{name} · {} · {:.0} {} · {}",
                            i + 1,
                            band.hz,
                            t("Hz", "Гц"),
                            t(en, ru)
                        )
                    },
                    Eq(mic, op),
                );
            }
        }
    }
}

fn presets(mic: bool) -> &'static [(&'static str, &'static [f32], f32)] {
    if mic {
        &zoom::MIC_PRESETS
    } else {
        &zoom::PRESETS
    }
}

pub fn actions(app: &App) -> Vec<(String, String)> {
    let mut list = Vec::new();
    visit(app, |id, label, _| list.push((id.into(), label())));
    list
}

pub fn run(app: &mut App, id: &str) {
    let mut command = None;
    visit(app, |key, _, cmd| {
        if id == key {
            command = Some(cmd)
        }
    });
    let Some(command) = command else { return };
    let step = if app.session.prefs.fine { 0.005 } else { 0.02 };
    match command {
        Command::Button(action) => app.button_action(action),
        Command::View(mode) => app.switch(mode),
        Command::StopSounds => app.session.soundpad.stop_all(),
        Command::Settings => crate::panel::open_settings(app, 0),
        Command::SoundPage(page) => app.session.soundpad.set_page(page),
        Command::FaderPage(page) => app.select_bank(page),
        Command::SelectPan(arrow) => app.mix.select_pan(arrow),
        Command::Jog(dir) => app.mix.jog(dir, app.session.prefs.fine),
        Command::AutoLevel => app.mic.settings.fx.auto_level ^= true,
        Command::MicGain(dir) => {
            let gain = &mut app.mic.settings.fx.mic_gain;
            *gain = (*gain + dir).clamp(100., 400.);
        }
        Command::Declick(dir) => {
            let amount = &mut app.mic.settings.fx.declick;
            *amount = (*amount + dir).clamp(0., 100.);
        }
        Command::Fine => app.session.prefs.fine ^= true,
        Command::Mix(i, op) => {
            let mix = &mut app.mix;
            let ch = &mix.strips[i];
            match op {
                Strip::Mute => mix.mute(i),
                Strip::Volume(dir) => {
                    let master = i == mix.channel_count();
                    let pos = scale::position(ch.level, master) + dir * step;
                    mix.volume(i, scale::level(pos, master), None, true);
                }
                Strip::Pan(dir) => {
                    let next = ch.pan + dir * step;
                    mix.pan(
                        i,
                        if next * ch.pan < 0. || next.abs() < 0.0001 {
                            0.
                        } else {
                            next
                        },
                    );
                }
                Strip::Center => mix.pan(i, 0.),
            }
        }
        Command::Eq(mic, op) => {
            let eq = if mic { &mut app.mic } else { &mut app.eq };
            match op {
                EqAction::Mute => eq.settings.muted ^= true,
                EqAction::Bypass => eq.settings.bypass ^= true,
                EqAction::Level(dir) => {
                    let i = eq.settings.bands.len();
                    eq.set(i, eq.target(i) + dir * step);
                    eq.picked[i] = false;
                }
                EqAction::Gain(i, dir) if i < eq.settings.bands.len() => {
                    eq.set(i, eq.target(i) + dir * 0.1 / 24.);
                    eq.picked[i] = false;
                }
                EqAction::Gain(..) => {}
                EqAction::Toggle(i) => eq.settings.bands[i].enabled ^= true,
                EqAction::Select(i) => {
                    eq.selected = i;
                    eq.reveal_selected();
                }
                EqAction::Preset(index) => eq.select_preset(presets(mic), index),
            }
        }
    }
}
