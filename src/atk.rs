//! ASUS ATKACPI interface (the same driver MyASUS uses: "ASUS System Control Interface").
//! DSTS = read a device value, DEVS = set a device value.
use windows::Win32::Foundation::{CloseHandle, HANDLE, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::w;

const IOCTL: u32 = 0x0022_240C;
const DSTS: u32 = 0x5354_5344;
const DEVS: u32 = 0x5356_4544;

pub const DEV_MODE: u32 = 0x0011_0019; // Vivobook/Zenbook performance (fan) mode
pub const DEV_FAN_CPU: u32 = 0x0011_0013; // fan speed, value * 100 = RPM
pub const DEV_BATTERY_LIMIT: u32 = 0x0012_0057; // charge limit, percent

pub const DEV_KEY_LIGHT: u32 = 0x0005_0021; // keyboard light: 0x80 + level 0..3 to set

pub struct Atk(HANDLE);

impl Atk {
    pub fn open() -> Option<Self> {
        unsafe {
            CreateFileW(
                w!("\\\\.\\ATKACPI"),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .ok()
            .map(Atk)
        }
    }

    fn call(&self, method: u32, args: &[u32]) -> Option<u32> {
        let mut inb = Vec::with_capacity(8 + args.len() * 4);
        inb.extend_from_slice(&method.to_le_bytes());
        inb.extend_from_slice(&((args.len() * 4) as u32).to_le_bytes());
        for a in args {
            inb.extend_from_slice(&a.to_le_bytes());
        }
        let mut out = [0u8; 16];
        let mut ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                self.0,
                IOCTL,
                Some(inb.as_ptr() as *const _),
                inb.len() as u32,
                Some(out.as_mut_ptr() as *mut _),
                out.len() as u32,
                Some(&mut ret),
                None,
            )
        };
        ok.ok().map(|_| u32::from_le_bytes([out[0], out[1], out[2], out[3]]))
    }

    /// Returns the raw DSTS value, or None if the device id is not present.
    pub fn get_raw(&self, dev: u32) -> Option<u32> {
        let v = self.call(DSTS, &[dev, 0])?;
        if v & 0x0001_0000 == 0 { None } else { Some(v) }
    }

    /// Value part of a DSTS read (low 16 bits).
    pub fn get(&self, dev: u32) -> Option<u32> {
        self.get_raw(dev).map(|v| v & 0xFFFF)
    }

    pub fn set(&self, dev: u32, value: u32) -> bool {
        self.call(DEVS, &[dev, value]).is_some()
    }

    /// Keyboard light level 0..3, or None if the laptop has no such light.
    pub fn key_light(&self) -> Option<u32> {
        self.get(DEV_KEY_LIGHT).map(|v| v & 3)
    }

    pub fn set_key_light(&self, level: u32) -> bool {
        self.set(DEV_KEY_LIGHT, 0x80 | level.min(3))
    }

    pub fn fan_rpm(&self) -> Option<u32> {
        self.get(DEV_FAN_CPU).map(|v| v * 100)
    }
}

impl Drop for Atk {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
