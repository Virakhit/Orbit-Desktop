//! Clean-profile route. Never attach to a running Notepad, never send a path
//! or a user/model argument to the launcher, and never save or close the tab.
use super::{
    control::Window,
    native::*,
    worker::{Decision, JobUi},
    Fallible,
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, SystemInformation::GetSystemWindowsDirectoryW},
};

const BUSY: &str =
    "Notepad is already running or its state is unknown. Existing documents are out of scope.";
fn absent() -> Fallible<()> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map_err(|_| BUSY)?;
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as _,
            ..Default::default()
        };
        let mut idle = false;
        if Process32FirstW(snapshot, &mut e).is_ok() {
            loop {
                let name = String::from_utf16_lossy(&e.szExeFile);
                if name
                    .trim_end_matches('\0')
                    .eq_ignore_ascii_case("notepad.exe")
                {
                    break;
                }
                if Process32NextW(snapshot, &mut e).is_err() {
                    idle = GetLastError() == ERROR_NO_MORE_FILES;
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        idle.then_some(()).ok_or(BUSY)
    }
}
pub fn requested(goal: &str) -> bool {
    let head = goal.split(':').next().unwrap_or_default().to_lowercase();
    head.contains("notepad")
        && (head.contains("new ") || head.contains("ใหม่") || head.contains("blank"))
}
fn clean_profile() -> Fallible<()> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or(BUSY)?;
    let tabs = std::path::PathBuf::from(base)
        .join(r"Packages\Microsoft.WindowsNotepad_8wekyb3d8bbwe\LocalState\TabState");
    match std::fs::read_dir(tabs) {
        Ok(mut entries) => entries
            .next()
            .is_none()
            .then_some(())
            .ok_or("Notepad session data present. Use a clean test profile."),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err("Notepad session data present or inaccessible. Use a clean test profile."),
    }
}
pub fn launch(ui: &JobUi) -> Fallible<Window> {
    clean_profile()?;
    absent()?;
    if !matches!(ui.ask("Open a fresh Notepad window? Only approve in an empty test profile with session restore off. If any prior tabs appear, Stop immediately. No save.".into(),None,None)?,Decision::Allow(None)){return Err("Launch declined")}
    focused(ui.orbit)?;
    clean_profile()?;
    absent()?;
    let mut buf = [0u16; 1024];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(BUSY);
    }
    let exe = std::path::PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_| BUSY)?)
        .join("System32")
        .join("notepad.exe");
    ui.stop.check()?;
    let mut child = std::process::Command::new(exe)
        .spawn()
        .map_err(|_| "Windows could not launch Notepad")?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        ui.stop.check()?;
        let _ = child.try_wait();
        if foreground() != ui.orbit && foreground().0 != 0 {
            std::thread::sleep(Duration::from_millis(250));
            let w = Window::bind()?;
            if !w.path.ends_with("\\notepad.exe") {
                return Err(BUSY);
            }
            ui.stop.check()?;
            return Ok(w);
        }
        std::thread::sleep(Duration::from_millis(80))
    }
    Err("Timeout opening Notepad. No automatic retry.")
}
#[cfg(test)]
#[test]
fn explicit_new_only() {
    assert!(requested("Open a new Notepad and type: abc"));
    assert!(requested("เปิด Notepad ใหม่แล้วพิมพ์: สวัสดี"));
    assert!(!requested("Type: new Notepad"));
    assert!(!requested("Read existing Notepad"));
}
