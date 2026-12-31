// libFLAC calls back synchronously on the recorder thread. The boxed file
// keeps a stable address through finish, including STREAMINFO rewrites.
use std::{
    ffi::c_void,
    fs::File,
    io::{self, Seek, SeekFrom, Write},
};
type Ptr = *mut c_void;
#[cfg_attr(not(all(windows, feature = "windows-portable")), link(name = "FLAC"))]
unsafe extern "C" {
    fn FLAC__stream_encoder_new() -> Ptr;
    fn FLAC__stream_encoder_delete(p: Ptr);
    fn FLAC__stream_encoder_set_channels(p: Ptr, n: u32) -> i32;
    fn FLAC__stream_encoder_set_bits_per_sample(p: Ptr, n: u32) -> i32;
    fn FLAC__stream_encoder_set_sample_rate(p: Ptr, n: u32) -> i32;
    fn FLAC__stream_encoder_set_compression_level(p: Ptr, n: u32) -> i32;
    fn FLAC__stream_encoder_init_stream(
        p: Ptr,
        write: unsafe extern "C" fn(Ptr, *const u8, usize, u32, u32, Ptr) -> i32,
        seek: unsafe extern "C" fn(Ptr, u64, Ptr) -> i32,
        tell: unsafe extern "C" fn(Ptr, *mut u64, Ptr) -> i32,
        metadata: Option<unsafe extern "C" fn(Ptr, Ptr, Ptr)>,
        data: Ptr,
    ) -> i32;
    fn FLAC__stream_encoder_process_interleaved(p: Ptr, buf: *const i32, frames: u32) -> i32;
    fn FLAC__stream_encoder_finish(p: Ptr) -> i32;
}
unsafe extern "C" fn write(_: Ptr, b: *const u8, n: usize, _: u32, _: u32, file: Ptr) -> i32 {
    let f = unsafe { &mut *file.cast::<File>() };
    i32::from(
        f.write_all(unsafe { std::slice::from_raw_parts(b, n) })
            .is_err(),
    )
}
unsafe extern "C" fn seek(_: Ptr, n: u64, file: Ptr) -> i32 {
    let f = unsafe { &mut *file.cast::<File>() };
    i32::from(f.seek(SeekFrom::Start(n)).is_err())
}
unsafe extern "C" fn tell(_: Ptr, n: *mut u64, file: Ptr) -> i32 {
    let f = unsafe { &mut *file.cast::<File>() };
    match f.stream_position() {
        Ok(pos) => {
            unsafe { *n = pos };
            0
        }
        Err(_) => 1,
    }
}
pub struct Encoder {
    handle: Ptr,
    file: Box<File>,
    pcm: Vec<i32>,
}
impl Encoder {
    pub fn new(file: File, rate: u32) -> io::Result<Self> {
        let mut file = Box::new(file);
        unsafe {
            let p = FLAC__stream_encoder_new();
            if p.is_null() {
                return Err(io::Error::other("FLAC allocation failed"));
            }
            if FLAC__stream_encoder_set_channels(p, 2) == 0
                || FLAC__stream_encoder_set_bits_per_sample(p, 24) == 0
                || FLAC__stream_encoder_set_sample_rate(p, rate) == 0
                || FLAC__stream_encoder_set_compression_level(p, 3) == 0
                || FLAC__stream_encoder_init_stream(
                    p,
                    write,
                    seek,
                    tell,
                    None,
                    (&raw mut *file).cast(),
                ) != 0
            {
                FLAC__stream_encoder_delete(p);
                return Err(io::Error::other("FLAC initialization failed"));
            }
            Ok(Self {
                handle: p,
                file,
                pcm: Vec::new(),
            })
        }
    }
    pub fn push(&mut self, iq: &[f32]) -> io::Result<()> {
        self.pcm.clear();
        self.pcm.extend(
            iq.iter()
                .map(|x| (x * 8388608.).round().clamp(-8388608., 8388607.) as i32),
        );
        if unsafe {
            FLAC__stream_encoder_process_interleaved(
                self.handle,
                self.pcm.as_ptr(),
                (iq.len() / 2) as u32,
            )
        } == 0
        {
            return Err(io::Error::other("FLAC write failed"));
        }
        Ok(())
    }
    pub fn finish(&mut self) -> io::Result<()> {
        if unsafe { FLAC__stream_encoder_finish(self.handle) } == 0 {
            return Err(io::Error::other("FLAC finalization failed"));
        }
        self.file.sync_data()
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { FLAC__stream_encoder_delete(self.handle) }
    }
}
