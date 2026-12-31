fn main() {
    engines();
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "linux" {
        println!("cargo:rustc-link-lib=dylib:+verbatim=libhidapi-hidraw.so.0");
    } else {
        println!("cargo:rustc-link-lib=hidapi");
    }
    println!("cargo:rustc-link-lib=portaudio");
}
use std::{env, process::Command};
fn engines() {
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
    assert!(make.arg("-j4").status().unwrap().success());
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=decoders");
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
