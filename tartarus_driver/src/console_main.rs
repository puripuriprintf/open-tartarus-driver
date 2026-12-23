// tartarus_driver_console.exe: the same program as tartarus_driver.exe, built
// as a console application, so the input log shows in a terminal as it always
// has. Started with no argument it runs the driver in that terminal.
fn main() {
    tartarus_core::run(false);
}
