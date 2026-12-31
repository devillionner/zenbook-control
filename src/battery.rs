//! Battery charge/discharge rate through the battery driver (no admin needed).
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::{GUID, PCWSTR};

const GUID_DEVICE_BATTERY: GUID = GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);
const IOCTL_BATTERY_QUERY_TAG: u32 = 0x0029_4040;
const IOCTL_BATTERY_QUERY_STATUS: u32 = 0x0029_404C;

#[repr(C)]
#[derive(Default)]
struct WaitStatus {
    tag: u32,
    timeout: u32,
    power_state: u32,
    low: u32,
    high: u32,
}

#[repr(C)]
#[derive(Default)]
struct Status {
    power_state: u32,
    capacity: u32,
    voltage: u32,
    rate: i32,
}

pub struct Battery {
    h: HANDLE,
    tag: u32,
}

impl Battery {
    pub fn open() -> Option<Self> {
        unsafe {
            let set = SetupDiGetClassDevsW(Some(&GUID_DEVICE_BATTERY), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
            let mut d = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            let found = SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVICE_BATTERY, 0, &mut d).is_ok();
            let mut path: Option<Vec<u16>> = None;
            if found {
                let mut need = 0u32;
                let _ = SetupDiGetDeviceInterfaceDetailW(set, &d, None, 0, Some(&mut need), None);
                if need > 0 {
                    let mut buf = vec![0u8; need as usize];
                    let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                    (*det).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                    if SetupDiGetDeviceInterfaceDetailW(set, &d, Some(det), need, None, None).is_ok() {
                        let p = std::ptr::addr_of!((*det).DevicePath) as *const u16;
                        let mut v = Vec::new();
                        let mut i = 0;
                        while *p.add(i) != 0 {
                            v.push(*p.add(i));
                            i += 1;
                        }
                        v.push(0);
                        path = Some(v);
                    }
                }
            }
            let _ = SetupDiDestroyDeviceInfoList(set);
            let path = path?;
            let h = CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()?;
            let wait = 0u32;
            let mut tag = 0u32;
            let mut ret = 0u32;
            DeviceIoControl(
                h,
                IOCTL_BATTERY_QUERY_TAG,
                Some(&wait as *const u32 as *const _),
                4,
                Some(&mut tag as *mut u32 as *mut _),
                4,
                Some(&mut ret),
                None,
            )
            .ok()?;
            Some(Battery { h, tag })
        }
    }

    /// Driver power-state flags (1 on charger, 2 discharging, 4 charging) watts out of the battery, Wh left in it.
    pub fn status(&self) -> Option<(u32, Option<f64>, Option<f64>)> {
        let ws = WaitStatus { tag: self.tag, ..Default::default() };
        let mut st = Status::default();
        let mut ret = 0u32;
        unsafe {
            DeviceIoControl(
                self.h,
                IOCTL_BATTERY_QUERY_STATUS,
                Some(&ws as *const WaitStatus as *const _),
                size_of::<WaitStatus>() as u32,
                Some(&mut st as *mut Status as *mut _),
                size_of::<Status>() as u32,
                Some(&mut ret),
                None,
            )
            .ok()?;
        }
        let w = if st.rate == i32::MIN { None } else { Some(-(st.rate as f64) / 1000.0) };
        // u32::MAX: not known
        let left = (st.capacity != u32::MAX && st.capacity > 0).then(|| st.capacity as f64 / 1000.0);
        Some((st.power_state, w, left))
    }
}

impl Drop for Battery {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.h);
        }
    }
}
