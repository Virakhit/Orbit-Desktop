//! OS-derived identity, independent of the model's opaque window label.
use super::{
    control::Window, core_live::TargetIdentity, native::process_integrity, settings::Target,
    Fallible,
};
use orbit_desktop::runtime::StopToken;
use windows::{
    core::BOOL,
    Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*},
};

fn creation(pid: u32) -> Fallible<u64> {
    const ERROR: &str = "Cannot verify process lifetime. No permission carried forward.";
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|_| ERROR)?;
        let mut t = [FILETIME::default(); 4];
        let valid = process_integrity(h).is_ok()
            && GetProcessTimes(h, &mut t[0], &mut t[1], &mut t[2], &mut t[3]).is_ok();
        let _ = CloseHandle(h);
        if !valid {
            return Err(ERROR);
        }
        Ok((u64::from(t[0].dwHighDateTime) << 32) | u64::from(t[0].dwLowDateTime))
    }
}

pub fn desktop(w: &Window, stop: &StopToken) -> Fallible<TargetIdentity> {
    stop.check()?;
    let born = creation(w.pid)?;
    w.current(stop)?;
    Ok(TargetIdentity {
        root: w.root,
        focus: w.edit,
        pid: w.pid,
        born,
        monitor: w.monitor,
        rect: w.rect,
        layout: w.layout.clone(),
    })
}
pub fn display(t: &Target, stop: &StopToken) -> Fallible<TargetIdentity> {
    stop.check()?;
    let born = creation(t.pid)?;
    t.check()?;
    stop.check()?;
    Ok(TargetIdentity {
        root: t.window,
        focus: t.core,
        pid: t.pid,
        born,
        monitor: t.layout.primary().id,
        rect: t.rect,
        layout: t.layout.clone(),
    })
}

// The baseline marks adapter destroys its layered HWND on Drop without
// returning a status. Verify disappearance before reporting cleanup.
unsafe extern "system" fn inspect_overlay(hwnd: HWND, data: LPARAM) -> BOOL {
    if GetWindowThreadProcessId(hwnd, None) == GetCurrentThreadId()
        && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0
    {
        *(data.0 as *mut bool) = true;
    }
    BOOL(1)
}
pub fn overlay_cleared() -> bool {
    let mut present = false;
    unsafe {
        EnumWindows(
            Some(inspect_overlay),
            LPARAM(&mut present as *mut bool as isize),
        )
        .is_ok()
            && !present
    }
}
