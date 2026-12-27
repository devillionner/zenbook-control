//! Real see-through glass on Windows 11: the system blurs whatever is behind the window
//! (desktop, other windows, a game) and the app paints its glass cards on top.
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::UI::Controls::MARGINS;

/// Turn the blurred backdrop (Acrylic) on or off. Returns false if Windows refused it
/// (older than Windows 11 22H2), so the app paints its own background instead.
pub fn set(hwnd: isize, on: bool) -> bool {
    if hwnd == 0 {
        return false;
    }
    let h = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const i32 as _, 4);
        let m = if on { -1 } else { 0 };
        let margins = MARGINS { cxLeftWidth: m, cxRightWidth: m, cyTopHeight: m, cyBottomHeight: m };
        let ext = DwmExtendFrameIntoClientArea(h, &margins);
        let kind = if on { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
        let r = DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &kind as *const _ as _, 4);
        on && ext.is_ok() && r.is_ok()
    }
}
