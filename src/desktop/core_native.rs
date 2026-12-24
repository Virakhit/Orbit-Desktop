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
        // A maximized Win11 frame extends past the desktop by its invisible
        // resize border. Keep the original rect for PrintWindow/crop and
        // t.check(), and restrict actionable points to the visible work area.
        rect: if unsafe { IsZoomed(super::native::handle(t.window)) }.as_bool()
            && t.rect.contains_rect(t.layout.primary().work_area)
        {
            t.layout.primary().work_area
        } else {
            t.rect
        },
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

use super::{
    agent::{Op, Step},
    control::Driver,
    core_live::{coordinator, Stamp},
};
use orbit_desktop::{
    input::{DeliveryStatus, DesktopAction, DispatchBlock, DispatchReport},
    screen::{ObservationRevision, ScreenFrame},
};

pub(super) fn confirmed(s: Stamp, r: DispatchReport) -> bool {
    r.dispatched
        && r.status == DeliveryStatus::Confirmed
        && r.observation == ObservationRevision(s.observation)
        && r.block.is_none()
}

pub(super) fn input(
    d: &mut Driver<'_>,
    s: Stamp,
    p: &Step,
    goal: &str,
    activity: u32,
) -> Fallible<()> {
    // Keep the original goal check. Driver::perform knows the typed action,
    // but has no access to the user's literal command.
    if p.operation != Op::Type {
        return d.input(p, goal, activity);
    }
    if !goal.replace("\r\n", "\n").contains(&p.text) || p.text.contains('\r') {
        return Err("Text must match your command verbatim.");
    }
    let report = d.perform(
        ObservationRevision(s.observation),
        activity,
        &DesktopAction::TypeText {
            text: p.text.clone(),
        },
    );
    if matches!(
        report.block,
        Some(DispatchBlock::UserActivity | DispatchBlock::FocusChanged)
    ) {
        coordinator().takeover()
    }
    if !confirmed(s, report) {
        return Err("Editor delivery unconfirmed. Check partial edits. No retry.");
    }
    Ok(())
}

pub(super) fn observe_window(w: &Window, stop: &StopToken) -> Fallible<ScreenFrame> {
    use super::native::{
        issue_message,
        observe::{DesktopObserver, ObservationChannels},
    };
    use orbit_desktop::screen::{validate_frame, CaptureTarget, ChannelState, ObservationOutcome};
    // Preserve the original UIA password and keyboard focus gate.
    w.inspect(stop)?;
    // The existing opt-in test owns its synthetic editor in this process.
    // DesktopObserver rejects Orbit's own executable, including that fixture.
    #[cfg(test)]
    if w.pid == unsafe { GetCurrentProcessId() } {
        return w.capture(stop);
    }
    let scope = w.scope();
    let expected = CaptureTarget::Window(scope.window);
    let mut observer = DesktopObserver::new(stop.clone());
    let record = match observer.observe(&expected, ObservationChannels::PIXELS) {
        ObservationOutcome::Observed(record) => record,
        ObservationOutcome::Unknown(reason)
        | ObservationOutcome::Denied(reason)
        | ObservationOutcome::Unsupported(reason) => return Err(issue_message(reason)),
    };
    let m = record.meta;
    let ChannelState::Observed(pixels) = record.pixels else {
        return Err("Window pixels unavailable.");
    };
    if m.target != expected
        || m.window != Some(scope.identity())
        || m.monitor != Some(scope.monitor)
        || m.bounds != scope.bounds
        || pixels.bounds != scope.bounds
        || m.topology_revision != scope.topology
        || m.scale != w.layout.display(scope.monitor).map(|d| d.scale)
        || pixels.frame.media_type != "image/bgra"
    {
        return Err("Observation identity or display geometry changed.");
    }
    validate_frame(&pixels.frame, scope.bounds).map_err(issue_message)?;
    w.preview_frame(pixels.frame, stop)
}
