// tartarus_driver.exe: no console window (linked as a Windows application,
// see build.rs). Started with no argument it goes straight to the tray.
fn main() {
    tartarus_core::run(true);
}
