// Windows: embed assets/icon.ico so Explorer and the taskbar show it.
// Uses llvm-rc (present on Linux cross-builds and in LLVM on Windows); without
// it the exe still builds, just with the default icon.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = std::fs::canonicalize("assets/icon.ico").unwrap();
    let rc = out.join("icon.rc");
    std::fs::write(&rc, format!("1 ICON \"{}\"\n", ico.display().to_string().replace('\\', "/"))).unwrap();
    let res = out.join("icon.res");
    let ok = std::process::Command::new("llvm-rc")
        .arg("/fo")
        .arg(&res)
        .arg(&rc)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=llvm-rc not found: the exe gets no embedded icon");
    }
}
