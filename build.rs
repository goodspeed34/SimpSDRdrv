fn main() {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let portable = os == "windows" && cfg!(feature = "windows-portable");
    engines(portable);
    if portable {
        // Keep the native archives in dependency order for MinGW.
        for lib in ["hidapi", "portaudio", "FLAC", "ogg", "winpthread"] {
            println!("cargo:rustc-link-lib=static={lib}");
        }
        for lib in ["setupapi", "winmm", "ole32", "uuid", "ksuser"] {
            println!("cargo:rustc-link-lib={lib}");
        }
        return;
    }
    if os == "linux" {
        println!("cargo:rustc-link-lib=dylib:+verbatim=libhidapi-hidraw.so.0");
    } else {
        println!("cargo:rustc-link-lib=hidapi");
    }
    println!("cargo:rustc-link-lib=portaudio");
}
use std::{env, process::Command};
fn engines(portable: bool) {
    println!("cargo:rerun-if-changed=engines");
    for key in ["CC", "AR", "PKG_CONFIG_PATH"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let out = env::var("OUT_DIR").unwrap();
    let mut make = Command::new("make");
    // MSYS make interprets a Windows drive colon as a rule separator.
    // Prefer a relative path so spaces in the checkout don't split targets.
    let make_out = if cfg!(windows) {
        let path = std::path::Path::new(&out);
        if let Ok(rel) = path.strip_prefix(env::var_os("CARGO_MANIFEST_DIR").unwrap()) {
            format!("../{}", rel.display()).replace('\\', "/")
        } else {
            let posix = Command::new("cygpath")
                .arg("-u")
                .arg(path)
                .output()
                .unwrap();
            assert!(posix.status.success());
            String::from_utf8(posix.stdout).unwrap().trim().to_owned()
        }
    } else {
        out.clone()
    };
    make.current_dir("engines").arg(format!("OUT={make_out}"));
    if portable {
        make.arg("WSPR_KISS=1");
    }
    assert!(make.arg("-j4").status().unwrap().success());
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=decoders");
    if portable {
        let libdir = Command::new("pkg-config")
            .args(["--variable=libdir", "portaudio-2.0"])
            .output()
            .unwrap();
        assert!(libdir.status.success());
        println!(
            "cargo:rustc-link-search=native={}",
            String::from_utf8(libdir.stdout).unwrap().trim()
        );
        return;
    }
    let libs = make.args(["-s", "libs"]).output().unwrap();
    assert!(libs.status.success());
    for flag in String::from_utf8(libs.stdout).unwrap().split_whitespace() {
        if let Some(name) = flag.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={name}");
        } else if let Some(path) = flag.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={path}");
        } else {
            println!("cargo:rustc-link-arg={flag}");
        }
    }
}
