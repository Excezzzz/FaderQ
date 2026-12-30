use crate::i18n::t as tr;
// Only called by a worker after the user presses the eyedropper.
#[cfg(target_os = "linux")]
fn rgb(values: [f64; 3]) -> Result<[u8; 3], String> {
    if values.iter().all(|v| (0.0..=1.0).contains(v)) {
        Ok(values.map(|v| (v * 255.).round() as u8))
    } else {
        Err(tr("Invalid screen color", "Недопустимый цвет пикселя").into())
    }
}

#[cfg(target_os = "linux")]
pub fn pick() -> Result<[u8; 3], String> {
    // Niri provides a dedicated picker, including on systems without a screenshot portal.
    if std::env::var_os("NIRI_SOCKET").is_some() {
        let out = std::process::Command::new("niri")
            .args(["msg", "-j", "pick-color"])
            .output();
        if let Ok(out) = out
            && out.status.success()
        {
            let color: serde_json::Value = serde_json::from_slice(&out.stdout)
                .map_err(|_| tr("Invalid color response", "Не удалось распознать цвет"))?;
            let values = serde_json::from_value(color["rgb"].clone())
                .map_err(|_| tr("Selection cancelled", "Выбор отменён"))?;
            return rgb(values);
        }
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let request = ashpd::desktop::Color::pick().send().await.map_err(|_| {
            tr(
                "Screen color picker unavailable",
                "Экранная пипетка недоступна",
            )
        })?;
        let c = request
            .response()
            .map_err(|_| tr("Selection cancelled", "Выбор отменён"))?;
        rgb([c.red(), c.green(), c.blue()])
    })
}

#[cfg(windows)]
pub fn pick() -> Result<[u8; 3], String> {
    use std::time::{Duration, Instant};
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetDC, GetPixel, ReleaseDC},
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON},
            WindowsAndMessaging::GetCursorPos,
        },
    };
    let start = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(12));
        unsafe {
            if GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 || start.elapsed() > Duration::from_secs(45)
            {
                return Err(tr("Selection cancelled", "Выбор отменён").into());
            }
            if GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 {
                continue;
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point).map_err(|e| e.to_string())?;
            let dc = GetDC(None);
            if dc.is_invalid() {
                return Err(tr("Screen unavailable", "Экран недоступен").into());
            }
            let pixel = GetPixel(dc, point.x, point.y).0;
            ReleaseDC(None, dc);
            if pixel == u32::MAX {
                return Err(tr(
                    "Cannot read this pixel",
                    "Не удалось определить цвет пикселя",
                )
                .into());
            }
            return Ok([pixel as u8, (pixel >> 8) as u8, (pixel >> 16) as u8]);
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn normalized_colors() {
    assert_eq!(rgb([0., 0.5, 1.]).unwrap(), [0, 128, 255]);
    assert!(rgb([f64::NAN, 0., 0.]).is_err());
}
