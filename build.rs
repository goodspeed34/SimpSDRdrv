fn main() {
    engines();
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "linux" {
        println!("cargo:rustc-link-lib=dylib:+verbatim=libhidapi-hidraw.so.0");
    } else {
        println!("cargo:rustc-link-lib=hidapi");
    }
    println!("cargo:rustc-link-lib=portaudio");
}
use std::{env, fs, path::PathBuf, process::Command};
fn engines() {
    println!("cargo:rerun-if-changed=engines");
    println!("cargo:rerun-if-env-changed=CC");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let dir = out.ancestors().nth(3).unwrap();
    for (name, dirs) in [
        ("morse", vec!["vail/src"]),
        ("ft8", vec!["ft8_lib/common", "ft8_lib/fft", "ft8_lib/ft8"]),
        ("ft4", vec!["ft8_lib/common", "ft8_lib/fft", "ft8_lib/ft8"]),
        ("wspr", vec!["wsprd"]),
    ] {
        let mut c = Command::new(env::var_os("CC").unwrap_or_else(|| "cc".into()));
        c.current_dir("engines").args([
            "-Isrc",
            "-O3",
            "-std=gnu11",
            "-pthread",
            "-Ivendor/vail/src",
            "-Ivendor/ft8_lib",
            "src/decoders/input.c",
        ]);
        if name != "morse" {
            c.arg("src/decoders/audio.c");
        }
        if name.starts_with("ft") {
            c.arg(format!("-DFT4_MODE={}", (name == "ft4") as u8))
                .arg("src/decoders/ftx.c");
        } else {
            c.arg(format!("src/decoders/{name}.c"));
        }
        for d in dirs {
            for entry in fs::read_dir(format!("engines/vendor/{d}")).unwrap() {
                let p = entry.unwrap().path();
                if p.extension().is_some_and(|e| e == "c") && !p.ends_with("metric_tables.c") {
                    c.arg(p.strip_prefix("engines").unwrap());
                }
            }
        }
        if name == "wspr" {
            c.arg("-lfftw3f");
        }
        let file = format!("{name}dec{}", env::consts::EXE_SUFFIX);
        assert!(
            c.args(["-lm", "-o"])
                .arg(dir.join(file))
                .status()
                .unwrap()
                .success()
        );
    }
}
