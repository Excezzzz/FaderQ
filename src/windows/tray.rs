use crate::i18n::t;
use std::{cell::RefCell, collections::VecDeque, rc::Rc, thread, time::Duration};

use eframe::egui::Context;
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
            },
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const CLASS: PCWSTR = w!("FaderQ.Tray.3694b635-24fa-4828-a3ad-e78fcd5e0bb6");
const MUTEX: PCWSTR = w!("Local\\FaderQ.3694b635-24fa-4828-a3ad-e78fcd5e0bb6");
const CALLBACK: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;

// The generated CreateMutexW wrapper requires Win32_Security even for null attributes.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attributes: *const std::ffi::c_void, owner: i32, name: PCWSTR) -> HANDLE;
}

pub struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Keep the returned guard alive until the UI event loop exits.
pub fn single_instance() -> Result<Option<Instance>, String> {
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, MUTEX);
        let status = GetLastError();
        if handle.is_invalid() {
            return Err(status.to_hresult().message().to_string());
        }
        let guard = Instance(handle);
        if status != ERROR_ALREADY_EXISTS {
            return Ok(Some(guard));
        }

        // A simultaneous launch can reach the mutex before eframe creates the tray.
        for _ in 0..60 {
            if let Ok(hwnd) = FindWindowW(CLASS, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                PostMessageW(Some(hwnd), SHOW, WPARAM(0), LPARAM(0)).map_err(|e| e.to_string())?;
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    Err(t(
        "FaderQ is running but its tray window is unavailable.",
        "FaderQ уже запущен, но окно трея недоступно.",
    )
    .into())
}

pub enum Action {
    Show,
    Hotkey(u16),
    Quit,
}

struct WindowClass(HINSTANCE);

impl Drop for WindowClass {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterClassW(CLASS, Some(self.0));
        }
    }
}

struct State {
    _class: WindowClass,
    ctx: Context,
    actions: RefCell<VecDeque<Action>>,
    icon: NOTIFYICONDATAW,
    taskbar_created: u32,
}

// eframe dispatches messages on the creating thread. Clone the Rc before
// entering a native menu loop, which can dispatch nested window messages.
thread_local! {
    static ACTIVE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

pub struct Tray(Rc<State>);

impl Tray {
    pub fn new(ctx: Context) -> Result<Self, String> {
        unsafe {
            let module = HINSTANCE(GetModuleHandleW(None).map_err(|e| e.to_string())?.0);
            let class = WNDCLASSW {
                hInstance: module,
                lpszClassName: CLASS,
                lpfnWndProc: Some(window_proc),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread().to_string());
            }
            let registration = WindowClass(module);
            // Message-only windows don't receive the TaskbarCreated broadcast.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("FaderQ"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module),
                None,
            )
            .map_err(|e| e.to_string())?;
            let mut bgra = crate::identity::tray_argb();
            for pixel in bgra.as_chunks_mut::<4>().0 {
                pixel.reverse();
            }
            assert_eq!(bgra.len(), 32 * 32 * 4);
            let mask = [0u8; 32 * 32 / 8];
            let hicon = CreateIcon(Some(module), 32, 32, 1, 32, mask.as_ptr(), bgra.as_ptr())
                .map_err(|e| {
                    let _ = DestroyWindow(hwnd);
                    e.to_string()
                })?;
            let mut icon = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: CALLBACK,
                hIcon: hicon,
                ..Default::default()
            };
            icon.szTip[..6].copy_from_slice(w!("FaderQ").as_wide());
            let tray = Self(Rc::new(State {
                _class: registration,
                ctx,
                actions: RefCell::default(),
                icon,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            }));
            ACTIVE.set(Some(tray.0.clone()));
            if !Shell_NotifyIconW(NIM_ADD, &tray.0.icon).as_bool() {
                return Err(t(
                    "Could not add the FaderQ tray icon.",
                    "Не удалось добавить значок FaderQ в трей.",
                )
                .into());
            }
            Ok(tray)
        }
    }

    // A chord packs the modifier mask above its virtual key. It is also
    // a stable, window-local registration ID below the Win32 0xC000 limit.
    pub fn register(&self, chord: u16) -> Result<(), String> {
        unsafe {
            RegisterHotKey(
                Some(self.0.icon.hWnd),
                chord.into(),
                HOT_KEY_MODIFIERS(u32::from(chord >> 8)) | MOD_NOREPEAT,
                u32::from(chord & 0xff),
            )
        }
        .map_err(|e| e.to_string())
    }

    pub fn unregister(&self, chord: u16) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.0.icon.hWnd), chord.into());
        }
    }

    pub fn poll(&self) -> Option<Action> {
        self.0.actions.borrow_mut().pop_front()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        ACTIVE.set(None);
        unsafe {
            let icon = &self.0.icon;
            let _ = Shell_NotifyIconW(NIM_DELETE, icon);
            let _ = DestroyWindow(icon.hWnd);
            let _ = DestroyIcon(icon.hIcon);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(state) = ACTIVE
            .with_borrow(Clone::clone)
            .filter(|s| s.icon.hWnd == hwnd)
        else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        let action = match msg {
            WM_HOTKEY => Some(Action::Hotkey(wp.0 as u16)),
            SHOW => Some(Action::Show),
            CALLBACK => match lp.0 as u32 {
                WM_LBUTTONUP => Some(Action::Show),
                WM_RBUTTONUP => popup(hwnd),
                _ => None,
            },
            WM_CLOSE => None,
            _ if msg != 0 && msg == state.taskbar_created => {
                let _ = Shell_NotifyIconW(NIM_ADD, &state.icon);
                None
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        };
        if let Some(action) = action {
            state.actions.borrow_mut().push_back(action);
            state.ctx.request_repaint();
        }
        LRESULT(0)
    }
}

fn popup(hwnd: HWND) -> Option<Action> {
    unsafe {
        let mut pos = POINT::default();
        GetCursorPos(&mut pos).ok()?;
        let menu = CreatePopupMenu().ok()?;
        let mut action = None;
        if AppendMenuW(menu, MF_STRING, 1, &HSTRING::from(t("Open", "Открыть"))).is_ok()
            && AppendMenuW(menu, MF_STRING, 2, &HSTRING::from(t("Quit", "Выйти"))).is_ok()
        {
            let _ = SetForegroundWindow(hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pos.x,
                pos.y,
                None,
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            action = match selected.0 {
                1 => Some(Action::Show),
                2 => Some(Action::Quit),
                _ => None,
            };
        }
        let _ = DestroyMenu(menu);
        action
    }
}
