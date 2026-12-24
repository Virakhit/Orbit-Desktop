//! Clean-profile route. Never attach to a running Notepad, never send a path
//! or a user/model argument to the launcher, and never save or close the tab.
use super::Fallible;
use windows::Win32::{Foundation::*, System::Diagnostics::ToolHelp::*};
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
pub fn require_clean_profile() -> Fallible<()> {
    clean_profile()?;
    absent()
}
#[cfg(test)]
#[test]
fn explicit_new_only() {
    assert!(requested("Open a new Notepad and type: abc"));
    assert!(requested("เปิด Notepad ใหม่แล้วพิมพ์: สวัสดี"));
    assert!(!requested("Type: new Notepad"));
    assert!(!requested("Read existing Notepad"));
}
