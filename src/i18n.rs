// The interface language belongs to the installation, not an audio profile.
use rusqlite::Connection;
use std::sync::atomic::{AtomicBool, Ordering};
static RU: AtomicBool = AtomicBool::new(false);
static TEMPORARY: AtomicBool = AtomicBool::new(false);

pub fn ru() -> bool {
    RU.load(Ordering::Relaxed)
}
pub fn t(en: &'static str, russian: &'static str) -> &'static str {
    if ru() { russian } else { en }
}

fn database() -> Result<Connection, String> {
    #[cfg(target_os = "linux")]
    let root = crate::runtime::root().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let root = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?);
    let dir = root.join("FaderQ");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Connection::open(dir.join("sound.db")).map_err(|e| e.to_string())
}
pub fn init(temporary: bool) {
    TEMPORARY.store(temporary, Ordering::Relaxed);
    let saved = if temporary {
        None
    } else {
        database().ok().and_then(|db| {
            db.query_row("SELECT russian FROM interface WHERE id=1", [], |row| {
                row.get(0)
            })
            .ok()
        })
    };
    let russian = saved.unwrap_or_else(|| {
        #[cfg(windows)]
        {
            unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x19 }
        }
        #[cfg(target_os = "linux")]
        {
            ["LC_ALL", "LC_MESSAGES", "LANG"]
                .into_iter()
                .filter_map(|k| std::env::var(k).ok())
                .find(|s| !s.is_empty())
                .is_some_and(|s| s.split(['_', '.', '-']).next() == Some("ru"))
        }
    });
    RU.store(russian, Ordering::Relaxed);
}
#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn set_ru(value: bool) {
    if !TEMPORARY.load(Ordering::Relaxed) {
        let result=database().and_then(|db|{
            db.execute_batch("CREATE TABLE IF NOT EXISTS interface (id INTEGER PRIMARY KEY CHECK(id=1), russian INTEGER NOT NULL)").map_err(|e|e.to_string())?;
            db.execute("INSERT OR REPLACE INTO interface VALUES (1,?1)",[value]).map_err(|e|e.to_string())
        });
        if let Err(e) = result {
            crate::notices::post(
                format!(
                    "{} · {e}",
                    t("Cannot save language", "Не удалось сохранить язык")
                ),
                true,
            );
        }
    }
    RU.store(value, Ordering::Relaxed);
}

// Backend diagnostics can carry a route or operation prefix. Preserve that
// context and pass through native OS/driver messages unchanged.
pub fn diagnostic(mut message: String) -> String {
    if !ru() {
        return message;
    }
    let offset = message.rfind(" · ").map_or(0, |i| i + " · ".len());
    let localized = match &message[offset..] {
        "Access denied" => "Доступ запрещён",
        "Connection refused" => "Соединение отклонено",
        "Connection terminated" => "Соединение закрыто",
        "No such entity" => "Объект не найден",
        "Timeout" => "Время ожидания истекло",
        "Audio loop unavailable" => "Аудиоцикл недоступен",
        "Audio context unavailable" => "Аудиоконтекст недоступен",
        "Audio server timed out" => "Аудиосервер не ответил вовремя",
        "Audio server disconnected" => "Соединение с аудиосервером потеряно",
        "Audio loop stopped" => "Аудиоцикл остановлен",
        "Audio request cancelled" => "Запрос к аудиосерверу отменён",
        "Could not read audio devices" => "Не удалось получить список аудиоустройств",
        "Missing channel" => "Канал не найден",
        "Volume unavailable" => "Регулировка громкости недоступна",
        "Audio server rejected change" => "Аудиосервер отклонил изменение",
        "Profiles unavailable" => "Профили недоступны",
        "Saved microphone unavailable. No other input was selected." => {
            "Сохранённый микрофон недоступен. Другой вход не выбран."
        }
        "Use 1–40 characters." => "Введите от 1 до 40 символов.",
        "Switch profiles before deleting this one." => "Перед удалением выберите другой профиль.",
        "Invalid profile data" => "Повреждены данные профиля",
        "Missing profile" => "Профиль не найден",
        "Unsupported device name" => "Неподдерживаемое имя устройства",
        "PipeWire DSP unavailable. Check filter-chain and RNNoise." => {
            "Обработка PipeWire недоступна. Проверьте filter-chain и RNNoise."
        }
        "Output device changed. Reconnecting…" => {
            "Устройство вывода изменилось. Переподключение…"
        }
        "No supported graphical package manager found. Update FaderQ manually." => {
            "Не найден графический менеджер пакетов. Установите пакет с GitHub вручную."
        }
        "Unsupported installation. Update FaderQ manually from GitHub Releases." => {
            "Для этой установки скачайте обновление на странице релизов GitHub."
        }
        "Installation changed. Restart FaderQ and check again." => {
            "Установка изменилась. Перезапустите FaderQ и повторите проверку."
        }
        "No matching FaderQ update package." => "В релизе нет подходящего пакета.",
        "Invalid portable FaderQ archive." => "Неверный формат архива FaderQ.",
        "Update size or SHA-256 mismatch." => "Размер или контрольная сумма SHA-256 не совпадает.",
        "GitHub request failed or exceeded its size limit." => {
            "Не удалось получить ответ от GitHub или превышен лимит размера."
        }
        "Missing or invalid GitHub SHA-256 digest." => {
            "Не удалось получить контрольную сумму SHA-256 от GitHub."
        }
        "Invalid release version."
        | "Invalid release tag."
        | "Unexpected GitHub release."
        | "Release version mismatch."
        | "Invalid or ambiguous GitHub asset."
        | "Invalid GitHub release data." => "Некорректные данные релиза GitHub.",
        _ => return message,
    };
    message.replace_range(offset.., localized);
    message
}
