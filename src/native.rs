use std::ffi::{CString, c_char, c_int};

unsafe extern "C" {
    fn simpsdr_cw(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn simpsdr_ft8(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn simpsdr_ft4(argc: c_int, argv: *mut *mut c_char) -> c_int;
    fn simpsdr_wspr(argc: c_int, argv: *mut *mut c_char) -> c_int;
}

pub fn dispatch() {
    let mut args = std::env::args();
    let exe = args.next().unwrap();
    let entry = match args.next().as_deref() {
        Some("--decoder") => match args.next().as_deref() {
            Some("CW") => simpsdr_cw,
            Some("FT8") => simpsdr_ft8,
            Some("FT4") => simpsdr_ft4,
            Some("WSPR") => simpsdr_wspr,
            _ => std::process::exit(2),
        },
        _ => return,
    };
    let mut strings: Vec<_> = std::iter::once(exe)
        .chain(args)
        .map(|s| CString::new(s).unwrap().into_bytes_with_nul())
        .collect();
    let mut argv: Vec<_> = strings.iter_mut().map(|s| s.as_mut_ptr().cast()).collect();
    let argc = argv.len() as c_int;
    argv.push(std::ptr::null_mut());
    // C may edit argv. Keep its backing buffers alive through return.
    std::process::exit(unsafe { entry(argc, argv.as_mut_ptr()) });
}
