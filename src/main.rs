#![cfg_attr(all(windows, target_arch = "x86_64"), windows_subsystem = "windows")]

#[cfg(all(windows, target_arch = "x86_64"))]
pub mod desktop;

#[cfg(all(windows, target_arch = "x86_64"))]
fn main() {
    desktop::run();
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!("Orbit requires Windows 11 x64. No work started.");
    std::process::exit(1)
}
