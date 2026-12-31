// Only the documented prefixes of HIDAPI and PortAudio's borrowed structs are read.
use std::{
    ffi::{CStr, c_char, c_ulong, c_void},
    ptr,
};
type Handle = *mut c_void;
#[cfg(windows)]
type Wide = u16;
#[cfg(not(windows))]
type Wide = i32;
#[repr(C)]
struct Device {
    path: *const c_char,
    vid: u16,
    pid: u16,
    serial: *const Wide,
    release: u16,
    maker: *const Wide,
    product: *const Wide,
    page: u16,
    usage: u16,
    interface: i32,
    next: *const Device,
}
#[repr(C)]
struct Info {
    version: i32,
    name: *const c_char,
    host: i32,
    inputs: i32,
    outputs: i32,
    low: f64,
}
#[repr(C)]
struct Input {
    device: i32,
    channels: i32,
    format: c_ulong,
    latency: f64,
    extra: Handle,
}
unsafe extern "C" {
    fn hid_enumerate(vid: u16, pid: u16) -> *const Device;
    fn hid_free_enumeration(d: *const Device);
    fn hid_open_path(p: *const c_char) -> Handle;
    fn hid_close(h: Handle);
    fn hid_write(h: Handle, b: *const u8, n: usize) -> i32;
    fn hid_read_timeout(h: Handle, b: *mut u8, n: usize, ms: i32) -> i32;
    fn Pa_Initialize() -> i32;
    fn Pa_Terminate() -> i32;
    fn Pa_GetDeviceCount() -> i32;
    #[cfg(windows)]
    fn Pa_HostApiTypeIdToHostApiIndex(ty: i32) -> i32;
    fn Pa_GetDeviceInfo(i: i32) -> *const Info;
    fn Pa_OpenStream(
        s: *mut Handle,
        input: *const Input,
        out: *const Input,
        rate: f64,
        frames: c_ulong,
        flags: c_ulong,
        callback: Handle,
        data: Handle,
    ) -> i32;
    fn Pa_StartStream(s: Handle) -> i32;
    fn Pa_ReadStream(s: Handle, b: Handle, frames: c_ulong) -> i32;
    fn Pa_CloseStream(s: Handle) -> i32;
}

pub struct Hid(Handle);
pub enum Radio {
    Hid(Hid),
    #[cfg(target_os = "linux")]
    Serial(std::fs::File),
}
impl Drop for Hid {
    fn drop(&mut self) {
        unsafe { hid_close(self.0) }
    }
}
pub type Result<T> = std::result::Result<T, &'static str>;
impl Radio {
    pub fn find() -> Result<Option<Self>> {
        #[cfg(target_os = "linux")]
        if let Some(file) = serial()? {
            return Ok(Some(Self::Serial(file)));
        }
        // HIDAPI owns the list and the NUL-terminated strings until free_enumeration.
        unsafe {
            let list = hid_enumerate(0xcafe, 0x4015);
            let mut p = list;
            let mut path = ptr::null();
            let mut count = 0;
            while let Some(d) = p.as_ref() {
                // HIDAPI on Windows returns the composite interface name.
                let matches = |name: &[u8]| {
                    !d.product.is_null()
                        && name
                            .iter()
                            .enumerate()
                            .all(|(i, &b)| *d.product.add(i) == b as Wide)
                };
                if matches(b"SimpSDR v7\0") || (cfg!(windows) && matches(b"SimpSDR Control\0")) {
                    count += 1;
                    path = d.path;
                }
                p = d.next;
            }
            let h = if count == 1 && !path.is_null() {
                hid_open_path(path)
            } else {
                ptr::null_mut()
            };
            hid_free_enumeration(list);
            match count {
                0 => Ok(None),
                1 if !h.is_null() => Ok(Some(Self::Hid(Hid(h)))),
                1 => Err("Allow USB HID access to SimpSDR v7. Retrying…"),
                _ => Err("Connect just one SimpSDR v7."),
            }
        }
    }
    pub fn ask(&self, cmd: &str) -> Result<String> {
        let handle = match self {
            Self::Hid(h) => h.0,
            #[cfg(target_os = "linux")]
            Self::Serial(f) => return serial_command(f, cmd),
        };
        let mut out = [0u8; 65]; // report ID zero, then 64 bytes including terminal NUL
        out[1..=cmd.len()].copy_from_slice(cmd.as_bytes());
        let mut b = [0; 64];
        let n = unsafe {
            if hid_write(handle, out.as_ptr(), 65) != 65 {
                return Err("USB control disconnected. Retrying…");
            }
            hid_read_timeout(handle, b.as_mut_ptr(), 64, 750)
        };
        if n <= 0 {
            return Err("No USB reply. Reconnecting…");
        }
        let s = String::from_utf8_lossy(&b[..n as usize]);
        if s.starts_with("ERR LO") {
            return Err(crate::pll::LO_FAILED);
        }
        if !s.starts_with("OK ") {
            return Err("Receiver rejected command. Retrying…");
        }
        Ok(s.trim_end_matches(['\0', '\r', '\n']).to_owned())
    }
}
// Windows exposes the USB audio interface string inside a localized
// endpoint name, sometimes with a numeric prefix after changing USB ports.
#[cfg(windows)]
fn iq_capture(name: &str) -> bool {
    let label = name
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once('('))
        .map_or(name, |(_, label)| label);
    label == "iq capture"
        || label.split_once("- ").is_some_and(|(n, rest)| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && rest == "iq capture"
        })
}

#[cfg(windows)]
#[test]
fn windows_audio_names() {
    assert!(iq_capture("麦克风 (2- iq capture)"));
    assert!(iq_capture("microphone (iq capture)"));
    assert!(iq_capture("iq capture"));
    assert!(!iq_capture("microphone (other iq capture)"));
    assert!(!iq_capture("microphone (realtek audio)"));
}

pub struct InputStream(Handle);
impl Drop for InputStream {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                Pa_CloseStream(self.0);
            }
            Pa_Terminate();
        }
    }
}
impl InputStream {
    pub fn open(rate: u32) -> Result<Self> {
        // Reinitialize after unplug so the device list includes newly attached inputs.
        unsafe {
            if Pa_Initialize() != 0 {
                return Err("Cannot start audio service.");
            }
            let mut stream = Self(ptr::null_mut());
            #[cfg(windows)]
            let wasapi = Pa_HostApiTypeIdToHostApiIndex(13); // paWASAPI
            for i in 0..Pa_GetDeviceCount() {
                let Some(info) = Pa_GetDeviceInfo(i).as_ref() else {
                    continue;
                };
                if info.inputs < 2 || info.name.is_null() {
                    continue;
                }
                let name = CStr::from_ptr(info.name).to_string_lossy().to_lowercase();
                #[cfg(windows)]
                if info.host != wasapi || !(iq_capture(&name) || name.contains("simpsdr v7")) {
                    continue;
                }
                #[cfg(not(windows))]
                if !name.contains("simpsdr v7") {
                    continue;
                }
                let input = Input {
                    device: i,
                    channels: 2,
                    format: 1,
                    latency: info.low.max(0.04),
                    extra: ptr::null_mut(),
                };
                let mut handle = ptr::null_mut();
                if Pa_OpenStream(
                    &mut handle,
                    &input,
                    ptr::null(),
                    rate as f64,
                    0,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                ) == 0
                {
                    if Pa_StartStream(handle) == 0 {
                        stream.0 = handle;
                        return Ok(stream);
                    }
                    Pa_CloseStream(handle);
                }
            }
            Err(
                "Waiting for V7 stereo audio. Close other SDR apps and check microphone permission.",
            )
        }
    }
    pub fn read(&self, b: &mut [f32]) -> Result<bool> {
        // paFloat32, interleaved stereo. An overflow still supplies a complete buffer.
        match unsafe { Pa_ReadStream(self.0, b.as_mut_ptr().cast(), (b.len() / 2) as c_ulong) } {
            0 => Ok(false),
            -9981 => Ok(true),
            _ => Err("Audio stopped. Reconnecting…"),
        }
    }
}

// Linux exposes CDC to desktop users even when hidraw requires a udev rule.
#[cfg(target_os = "linux")]
fn serial() -> Result<Option<std::fs::File>> {
    use std::{
        fs,
        os::unix::{fs::OpenOptionsExt, io::AsRawFd},
    };
    let mut paths = vec![];
    for entry in fs::read_dir("/sys/class/tty")
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name();
        if !name.as_encoded_bytes().starts_with(b"ttyACM") {
            continue;
        }
        let usb = entry.path().join("device/..");
        let attr = |key: &str| {
            fs::read_to_string(usb.join(key))
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        if attr("product") == "SimpSDR v7"
            && attr("idVendor") == "cafe"
            && attr("idProduct") == "4015"
        {
            paths.push(std::path::Path::new("/dev").join(name));
        }
    }
    if paths.len() > 1 {
        return Err("Connect just one SimpSDR v7.");
    }
    let Some(path) = paths.first() else {
        return Ok(None);
    };
    let Ok(file) = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open(path)
    else {
        return Ok(None);
    };
    let fd = file.as_raw_fd();
    // Hold the advisory lock for the lifetime of this descriptor.
    unsafe {
        if libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) != 0 {
            return Err("V7 serial port is busy. Close other SDR apps.");
        }
        let mut t = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) != 0 {
            return Ok(None);
        }
        libc::cfmakeraw(&mut t);
        libc::cfsetspeed(&mut t, libc::B115200);
        t.c_cc[libc::VMIN] = 0;
        t.c_cc[libc::VTIME] = 8;
        if libc::tcsetattr(fd, libc::TCSAFLUSH, &t) != 0 {
            return Ok(None);
        }
    }
    Ok(Some(file))
}
#[cfg(target_os = "linux")]
fn serial_command(mut f: &std::fs::File, cmd: &str) -> Result<String> {
    use std::io::{Read, Write};
    let err = "No serial reply. Reconnecting…";
    f.write_all(format!("{cmd}\n").as_bytes())
        .map_err(|_| err)?;
    let mut b = [0u8; 64];
    let mut offset = 0;
    while offset < b.len() {
        let n = f.read(&mut b[offset..]).map_err(|_| err)?;
        if n == 0 {
            return Err(err);
        }
        offset += n;
        if b[..offset].contains(&b'\n') {
            let reply = String::from_utf8_lossy(&b[..offset]).trim().to_owned();
            if reply == "ERR LO" {
                return Err(crate::pll::LO_FAILED);
            }
            if reply.starts_with("OK ") {
                return Ok(reply);
            }
            return Err("V7 rejected the command. Retrying…");
        }
    }
    Err(err)
}
