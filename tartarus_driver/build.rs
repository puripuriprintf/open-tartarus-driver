// v1.1.0: tartarus_driver.exe (the tray build) is linked as a Windows GUI
// application, so starting it opens no console window; it goes straight to
// the tray. tartarus_driver_console.exe is built from the same code as a
// console application and keeps showing the input log in a terminal.
//
// The per-binary linker arguments do what `#![windows_subsystem = "windows"]`
// would, but for one of the two binaries only (both share src/main.rs).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // The icon (assets/icon.ico, the configui logo) in tartarus_driver.exe
    // only (the console build needs none); the tray icon loads it from there.
    println!("cargo:rerun-if-changed=assets/icon.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    embed_resource::compile_for("assets/icon.rc", ["tartarus_driver"], embed_resource::NONE)
        .manifest_optional()
        .expect("couldn't compile assets/icon.rc");
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => {
            println!("cargo:rustc-link-arg-bin=tartarus_driver=/SUBSYSTEM:WINDOWS");
            println!("cargo:rustc-link-arg-bin=tartarus_driver=/ENTRY:mainCRTStartup");
        }
        Ok("gnu") => println!("cargo:rustc-link-arg-bin=tartarus_driver=-mwindows"),
        _ => {}
    }
}
