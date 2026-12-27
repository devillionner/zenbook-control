//! One copy of the program: a named mutex, and an event a second copy uses to show the first one's window.
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::w;

/// Held until the program ends; Windows closes the handles then.
pub struct Single {
    show: Option<HANDLE>,
}

impl Single {
    /// None: another copy already runs. `show`: ask it to open its window.
    pub fn take(show: bool) -> Option<Single> {
        unsafe {
            // the event first, so it exists by the time a second copy sees the mutex
            let event = CreateEventW(None, false, false, w!("Local\\ZenbookControl.Show")).ok();
            let running = match CreateMutexW(None, false, w!("Local\\ZenbookControl.Single")) {
                Ok(_) => GetLastError() == ERROR_ALREADY_EXISTS,
                // the other copy runs as administrator
                Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
            };
            if !running {
                return Some(Single { show: event });
            }
            if let Some(e) = event.filter(|_| show) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = SetEvent(e);
            }
            None
        }
    }

    /// A second copy was started since the last call.
    pub fn asked(&self) -> bool {
        self.show.is_some_and(|e| unsafe { WaitForSingleObject(e, 0) } == WAIT_OBJECT_0)
    }
}
