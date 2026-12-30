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
    for key in ["CC", "CXX", "AR", "WX_CONFIG", "PKG_CONFIG_PATH"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let out = env::var("OUT_DIR").unwrap();
    let mut make = Command::new("make");
    make.current_dir("engines").arg(format!("OUT={out}"));
    assert!(make.arg("-j4").status().unwrap().success());
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=engines");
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
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos" {
        println!("cargo:rustc-link-lib=c++");
    } else {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
