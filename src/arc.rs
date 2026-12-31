//! Intel's "Endurance Gaming": the graphics driver holds back the frame rate of games to save
//! power. Set through Intel's control library (IGCL), which comes with the driver; no admin needed.
//! Layouts follow igcl_api.h, https://github.com/intel/drivers.gpu.control-library
use std::ffi::c_void;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{PCSTR, s, w};

/// (0 off, 1 on, 2 auto: only on battery; 0 up to 60 frames, 1 up to 40, 2 up to 30)
pub type Endurance = (i32, i32);
/// Auto: the driver limits games on battery and lets go with the charger.
/// `level`: 0 up to 60 frames, 1 up to 40, 2 up to 30.
pub fn on_battery(level: i32) -> Endurance {
    (2, level.clamp(0, 2))
}
pub const OFF: Endurance = (0, 0);

#[repr(C)]
#[derive(Default)]
struct InitArgs {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported: u32,
    uid: [u32; 4],
}

#[repr(C)]
struct Feature {
    size: u32,
    version: u8,
    feature: i32,
    app_name: *const u8,
    app_name_len: i8,
    set: u8,
    value_type: i32,
    value: [u32; 2],
    custom_size: i32,
    custom: *mut c_void,
}
const _: () = assert!(size_of::<InitArgs>() == 36 && size_of::<Feature>() == 56);

const API_1_1: u32 = 0x0001_0001;
const ENDURANCE_GAMING: i32 = 1;
const CUSTOM: i32 = 5;

type Init = unsafe extern "C" fn(*mut InitArgs, *mut *mut c_void) -> u32;
type Close = unsafe extern "C" fn(*mut c_void) -> u32;
type Enumerate = unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> u32;
type GetSet = unsafe extern "C" fn(*mut c_void, *mut Feature) -> u32;

struct Lib(HMODULE);

impl Lib {
    fn open() -> Option<Lib> {
        unsafe { LoadLibraryExW(w!("ControlLib.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(Lib) }
    }

    /// `T` has to be the function's type.
    unsafe fn get<T: Copy>(&self, name: PCSTR) -> Option<T> {
        const { assert!(size_of::<T>() == size_of::<usize>()) };
        unsafe { GetProcAddress(self.0, name).map(|f| std::mem::transmute_copy(&f)) }
    }
}

impl Drop for Lib {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

/// Read the global setting, or write it when `new` is given. None: no Intel driver or not supported.
fn call(new: Option<Endurance>) -> Option<Endurance> {
    unsafe {
        let lib = Lib::open()?;
        let init: Init = lib.get(s!("ctlInit"))?;
        let close: Close = lib.get(s!("ctlClose"))?;
        let enumerate: Enumerate = lib.get(s!("ctlEnumerateDevices"))?;
        let get_set: GetSet = lib.get(s!("ctlGetSet3DFeature"))?;
        let mut args = InitArgs { size: size_of::<InitArgs>() as u32, app_version: API_1_1, ..Default::default() };
        let mut api = std::ptr::null_mut();
        if init(&mut args, &mut api) != 0 {
            return None;
        }
        // the first call only counts; without it the second one gives nothing
        let mut n = 0u32;
        enumerate(api, &mut n, std::ptr::null_mut());
        let mut gpus = vec![std::ptr::null_mut(); n as usize];
        let mut out = None;
        if n > 0 && enumerate(api, &mut n, gpus.as_mut_ptr()) == 0 {
            let mut v = new.map(|v| [v.0, v.1]).unwrap_or_default();
            let mut f = Feature {
                size: size_of::<Feature>() as u32,
                version: 0,
                feature: ENDURANCE_GAMING,
                app_name: c"".as_ptr().cast(),
                app_name_len: 0,
                set: new.is_some() as u8,
                value_type: CUSTOM,
                value: [0; 2],
                custom_size: size_of_val(&v) as i32,
                custom: v.as_mut_ptr().cast(),
            };
            let r = get_set(gpus[0], &mut f);
            // written by the driver through `custom`
            let v = std::ptr::read_volatile(&v);
            out = (r == 0).then_some((v[0], v[1]));
        }
        close(api);
        out
    }
}

pub fn endurance() -> Option<Endurance> {
    call(None)
}

pub fn set_endurance(v: Endurance) -> bool {
    call(Some(v)).is_some()
}
