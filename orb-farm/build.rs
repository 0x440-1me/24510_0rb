mod mark;
use std::{env, fs, path::PathBuf, process::Command};

fn embed_mark() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=mark.rs");
    println!("cargo:rerun-if-changed=mark.svg");
    println!("cargo:rerun-if-changed=assets/OrbFarm.ico");
    println!("cargo:rerun-if-changed=assets/OrbFarm.png");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("ribbon.rgba"), mark::rgba(64)).unwrap();
    // The executable icon is the ORB FARM tile icon (family style, shared with
    // the Ribbon Home tile); the RIBBON bowline mark stays as the fallback.
    match fs::read("assets/OrbFarm.ico") {
        Ok(ico) if ico.len() > 22 => fs::write(out.join("ribbon.ico"), ico).unwrap(),
        _ => fs::write(out.join("ribbon.ico"), mark::ico()).unwrap(),
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    fs::write(out.join("ribbon.rc"), "1 ICON \"ribbon.ico\"\n").unwrap();
    let (tool, args, obj) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        (
            "rc.exe",
            &["/nologo", "/fo", "ribbon.res", "ribbon.rc"][..],
            "ribbon.res",
        )
    } else {
        (
            "windres",
            &["-i", "ribbon.rc", "-O", "coff", "-o", "ribbon.o"][..],
            "ribbon.o",
        )
    };
    let status = Command::new(tool)
        .args(args)
        .current_dir(&out)
        .status()
        .expect("Windows resource compiler");
    assert!(status.success(), "RIBBON icon resource did not compile");
    println!("cargo:rustc-link-arg={}", out.join(obj).display());
}

fn main() {
    embed_mark();
    println!("cargo:rerun-if-env-changed=RIBBON_PREVIEW_WINPTHREAD");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return;
    }
    // Keep one coherent static pthread runtime. The existing MinGW headers
    // and matching archive both support nanosleep64; rustup's older one does not.
    if let Some(path) = std::env::var_os("RIBBON_PREVIEW_WINPTHREAD") {
        let path = std::path::PathBuf::from(path);
        assert!(
            path.is_absolute()
                && path.file_name().and_then(|n| n.to_str()) == Some("libpthread.a")
                && path.is_file(),
            "expected local static pthread archive",
        );
        println!("cargo:rerun-if-changed={}", path.display());
        println!(
            "cargo:rustc-link-search=native={}",
            path.parent().expect("archive directory").display()
        );
    }
}
