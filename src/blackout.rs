//! "Do not sleep, but darken the screen": a black window over all monitors after a while without
//! input. The display is never really turned off: with Modern Standby that would stop all work.
use std::sync::Once;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Time without mouse and keyboard before the screen goes black.
const IDLE_SECS: u64 = 15 * 60;

/// ZC_IDLE_SECS shortens the wait, to check the mode by hand.
fn limit_ms() -> u64 {
    std::env::var("ZC_IDLE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(IDLE_SECS) * 1000
}

/// Tick of the last key press or mouse move, and how long ago it was, ms.
pub fn last_input() -> Option<(u32, u64)> {
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut i).as_bool().then(|| (i.dwTime, GetTickCount().wrapping_sub(i.dwTime) as u64)) }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_SETCURSOR {
            SetCursor(None);
            return LRESULT(1);
        }
        // Alt+F4 only wakes the screen, the window is closed by `Blackout`
        if msg == WM_CLOSE {
            return LRESULT(0);
        }
        DefWindowProcW(h, msg, w, l)
    }
}

/// One window over the whole virtual screen. Made on the UI thread, whose message loop serves it.
fn open() -> Option<HWND> {
    static CLASS: Once = Once::new();
    let class = w!("ZenbookControl.Blackout");
    unsafe {
        CLASS.call_once(|| {
            let c = WNDCLASSW { lpfnWndProc: Some(wndproc), lpszClassName: class, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
            RegisterClassW(&c);
        });
        let m = |i| GetSystemMetrics(i);
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP | WS_VISIBLE,
            m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN),
            None, None, None, None,
        ).ok()?;
        // so the key that wakes the screen is not typed into another program; Windows may refuse
        let _ = SetForegroundWindow(h);
        // makes Windows ask for the cursor again, so it is hidden without waiting for the mouse
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() {
            let _ = SetCursorPos(p.x, p.y);
        }
        Some(h)
    }
}

pub enum Change {
    Dark,
    Woke,
}

/// The black window while it is shown: the window, the one that was in front, the last input then.
#[derive(Default)]
pub struct Blackout(Option<(HWND, HWND, u32)>);

impl Blackout {
    pub fn dark(&self) -> bool {
        self.0.is_some()
    }

    /// Called often. `on`: the mode is chosen.
    pub fn tick(&mut self, on: bool) -> Option<Change> {
        let input = last_input();
        if let Some((h, _, then)) = self.0 {
            if on && input.is_some_and(|(t, _)| t == then) {
                unsafe {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                return None;
            }
            self.close();
            return Some(Change::Woke);
        }
        let (then, idle) = input?;
        if !on || idle < limit_ms() {
            return None;
        }
        let front = unsafe { GetForegroundWindow() };
        self.0 = Some((open()?, front, then));
        Some(Change::Dark)
    }

    pub fn close(&mut self) {
        if let Some((h, front, _)) = self.0.take() {
            unsafe {
                let ours = GetForegroundWindow() == h;
                let _ = DestroyWindow(h);
                if ours && !front.is_invalid() {
                    let _ = SetForegroundWindow(front);
                }
            }
        }
    }
}
