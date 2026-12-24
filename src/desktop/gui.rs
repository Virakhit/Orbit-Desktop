//! Only fixed, visible Windows shortcuts. No command line or OS file operations.
use super::{
    control::{interaction, Window},
    native::*,
    settings::Automation,
    worker::JobUi,
    Fallible,
};
use std::time::Duration;
use windows::{
    core::w,
    Win32::{
        Foundation::POINT,
        UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
const FAILED: &str =
    "Unexpected foreground or user intervention. Verify any partial action. No retry.";

// One job watcher plus a short receipt for a tagged shortcut batch.
// Hooks never suppress input. Approval UI suspends only the job watcher.
pub(super) mod receipt {
    use super::*;
    use std::{cell::Cell, sync::mpsc, thread, time::Instant};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    thread_local! {static FOREIGN:Cell<bool>=const{Cell::new(false)};
        static OURS:Cell<usize>=const{Cell::new(0)};
        static TAG:Cell<usize>=const{Cell::new(0)};
    }
    use orbit_desktop::runtime::StopToken;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    thread_local! {
        // Hook thread only. No key codes, coordinates or text are retained.
        static WATCH:std::cell::RefCell<Option<(StopToken,Arc<AtomicBool>)>>=const{std::cell::RefCell::new(None)};
        // Job owner only. Approval responses are expected interactions.
        static OWNER:std::cell::RefCell<Option<Arc<AtomicBool>>>=const{std::cell::RefCell::new(None)};
        static ENTER_HELD:Cell<bool>=const{Cell::new(false)};
        // First intervention only. Publish after unhooking, never lock in a callback.
        static CUTOFF:Cell<Option<(&'static str,Instant,Instant)>>=const{Cell::new(None)};
    }
    pub struct Approval(Option<Arc<AtomicBool>>);
    impl Drop for Approval {
        fn drop(&mut self) {
            if let Some(flag) = &self.0 {
                flag.store(false, Ordering::Release)
            }
        }
    }
    pub fn approval() -> Approval {
        let flag = OWNER.with_borrow(Clone::clone);
        if let Some(f) = &flag {
            f.store(true, Ordering::Release)
        }
        Approval(flag)
    }
    fn own(injected: bool, extra: usize, tag: usize) -> bool {
        injected && tag != 0 && extra == tag
    }
    fn foreign(origin: &'static str) {
        WATCH.with_borrow(|watch| {
            if let Some((token, paused)) = watch {
                if paused.load(Ordering::Acquire) {
                    return;
                }
                let entered = Instant::now();
                token.request_stop();
                if !FOREIGN.get() {
                    CUTOFF.set(Some((origin, entered, Instant::now())));
                }
            }
            FOREIGN.set(true)
        })
    }
    pub fn tag(seed: u32) -> usize {
        if TAG.get() != 0 {
            return TAG.get();
        }
        (std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), seed)
            as usize)
            .max(1)
    }
    pub struct Guard(Option<Monitor>);
    impl Guard {
        pub fn start(stop: &StopToken) -> Fallible<Self> {
            let paused = Arc::new(AtomicBool::new(false));
            let tag = tag(interaction()?);
            let monitor = Monitor::watch(tag, Some((stop.clone(), paused.clone())))?;
            super::super::perf::event("watch armed");
            OWNER.replace(Some(paused));
            TAG.set(tag);
            Ok(Self(Some(monitor)))
        }
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            OWNER.take();
            TAG.set(0);
            if let Some(mut monitor) = self.0.take() {
                let _ = monitor.end.send(());
                if !matches!(monitor.join.take().unwrap().join(), Ok((false, _))) {
                    super::super::core_live::coordinator().takeover();
                }
                super::super::perf::event("watch retired");
            }
        }
    }
    #[test]
    fn hardware_and_foreign_injection_always_interrupt() {
        assert!(own(true, 17, 17));
        assert!(!own(false, 17, 17));
        assert!(!own(true, 18, 17));
        assert!(!own(true, 0, 0));
        let stop = StopToken::default();
        let paused = Arc::new(AtomicBool::new(true));
        WATCH.replace(Some((stop.clone(), paused.clone())));
        foreign("test");
        assert!(!stop.cancelled());
        assert!(CUTOFF.get().is_none());
        paused.store(false, Ordering::Release);
        foreign("test");
        assert!(stop.cancelled());
        let (kind, start, end) = CUTOFF.take().unwrap();
        assert_eq!(kind, "test");
        assert!(start <= end);
        FOREIGN.set(false);
        WATCH.take();
    }
    unsafe extern "system" fn key(n: i32, k: WPARAM, l: LPARAM) -> LRESULT {
        if n >= 0 {
            let e = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if own(e.flags.contains(LLKHF_INJECTED), e.dwExtraInfo, TAG.get()) {
                OURS.set(OURS.get() + 1)
            } else {
                // Ignore only the release of the Enter that submitted the task.
                if !(e.vkCode == VK_RETURN.0 as u32
                    && e.flags.contains(LLKHF_UP)
                    && ENTER_HELD.replace(false))
                {
                    foreign(if e.flags.contains(LLKHF_INJECTED) {
                        "foreign injected keyboard"
                    } else {
                        "unflagged keyboard"
                    })
                }
            }
        }
        CallNextHookEx(None, n, k, l)
    }
    unsafe extern "system" fn mouse(n: i32, k: WPARAM, l: LPARAM) -> LRESULT {
        if n >= 0 {
            // Current Orbit pointer operations are HWND messages, never global injection.
            let e = &*(l.0 as *const MSLLHOOKSTRUCT);
            foreign(if e.flags & LLMHF_INJECTED != 0 {
                "foreign injected pointer"
            } else {
                "unflagged pointer"
            })
        }
        CallNextHookEx(None, n, k, l)
    }
    pub struct Monitor {
        end: mpsc::Sender<()>,
        join: Option<thread::JoinHandle<(bool, usize)>>,
    }
    impl Monitor {
        pub fn start(tag: usize) -> Fallible<Self> {
            Self::watch(tag, None)
        }
        fn watch(tag: usize, watch: Option<(StopToken, Arc<AtomicBool>)>) -> Fallible<Self> {
            let (tx, rx) = mpsc::channel();
            let (end, done) = mpsc::channel();
            let join = thread::spawn(move || unsafe {
                TAG.set(tag);
                ENTER_HELD.set(watch.is_some() && GetAsyncKeyState(VK_RETURN.0.into()) < 0);
                WATCH.replace(watch);
                let Ok(keyboard) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key), None, 0) else {
                    return (true, 0);
                };
                let Ok(pointer) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0) else {
                    let _ = UnhookWindowsHookEx(keyboard);
                    return (true, 0);
                };
                let _ = tx.send(());
                let mut msg = MSG::default();
                while matches!(done.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE);
                    thread::sleep(Duration::from_millis(1));
                }
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE);
                let _ = UnhookWindowsHookEx(pointer);
                let _ = UnhookWindowsHookEx(keyboard);
                if let Some((origin, enter, stop)) = CUTOFF.take() {
                    super::super::perf::event_at(origin, enter);
                    super::super::perf::event_at("hook gate closed", stop);
                }
                (FOREIGN.get(), OURS.get())
            });
            let guard = Self {
                end,
                join: Some(join),
            };
            rx.recv_timeout(Duration::from_millis(400))
                .map_err(|_| "Shortcut guard unavailable.")?;
            Ok(guard)
        }
        pub fn finish(mut self, n: usize) -> Fallible<()> {
            let _ = self.end.send(());
            if self.join.take().unwrap().join().ok() == Some((false, n)) {
                Ok(())
            } else {
                super::super::core_live::coordinator().takeover();
                Err(FAILED)
            }
        }
    }
    impl Drop for Monitor {
        fn drop(&mut self) {
            let _ = self.end.send(());
            if let Some(handle) = self.join.take() {
                let _ = handle.join();
            }
        }
    }
}

pub fn shortcut(w: &Window, ui: &JobUi, activity: u32, keys: &[VIRTUAL_KEY]) -> Fallible<u32> {
    if !matches!(
        keys,
        [VK_LWIN, VK_E] | [VK_LWIN, VK_I] | [VK_CONTROL, VK_SHIFT, VK_N]
    ) {
        return Err(FAILED);
    }
    let mut inputs = Vec::new();
    unsafe {
        for k in [
            VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON,
        ]
        .iter()
        .chain(keys)
        {
            if GetAsyncKeyState(k.0.into()) < 0 {
                return Err("Release held modifiers and mouse buttons first.");
            }
        }
        w.current(&ui.stop)?;
        if interaction()? != activity {
            return Err("Intervention before the shortcut. No input sent.");
        }
        let tag = receipt::tag(activity);
        let monitor = receipt::Monitor::start(tag)?;
        w.current(&ui.stop)?;
        if interaction()? != activity {
            return Err(FAILED);
        }
        let time = windows::Win32::System::SystemInformation::GetTickCount();
        for (key, up) in keys
            .iter()
            .map(|k| (k, false))
            .chain(keys.iter().rev().map(|k| (k, true)))
        {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: *key,
                        dwFlags: if up {
                            KEYEVENTF_KEYUP
                        } else {
                            KEYBD_EVENT_FLAGS(0)
                        },
                        time,
                        dwExtraInfo: tag,
                        ..Default::default()
                    },
                },
            });
        }
        ui.stop.check()?;
        let sent = SendInput(&inputs, size_of::<INPUT>() as i32) as usize;
        if sent != inputs.len() {
            if sent > 0 {
                let held = sent.min(inputs.len() - sent);
                let releases = &inputs[inputs.len() - held..];
                if SendInput(releases, size_of::<INPUT>() as i32) as usize != held {
                    super::core_live::coordinator().cleanup_failure();
                }
            }
            return Err(FAILED);
        }
        let after = interaction()?;
        monitor.finish(inputs.len())?;
        if interaction()? != after || after == activity {
            return Err(FAILED);
        }
        Ok(after)
    }
}

fn pinned_notepad(w: &Window, ui: &JobUi, activity: u32) -> Fallible<()> {
    const PIN: &str = "Pin Notepad to the visible Windows taskbar in an empty test profile.";
    super::notepad::require_clean_profile()?;
    unsafe {
        let bar = FindWindowW(w!("Shell_TrayWnd"), None).map_err(|_| PIN)?;
        if owner(id(bar)) != owner(id(GetShellWindow())) {
            return Err(PIN);
        }
        let api = Automation::new()?.0;
        let nodes = api
            .ElementFromHandle(bar)
            .and_then(|e| e.FindAll(TreeScope_Descendants, &api.CreateTrueCondition()?))
            .map_err(|_| PIN)?;
        let mut button = None;
        for i in 0..nodes.Length().map_err(|_| PIN)? {
            ui.stop.check()?;
            let e = nodes.GetElement(i).map_err(|_| PIN)?;
            if e.CurrentControlType() == Ok(UIA_ButtonControlTypeId)
                && e.CurrentName().is_ok_and(|n| n == "Notepad")
                && e.CurrentAutomationId()
                    .is_ok_and(|v| v.to_string().to_lowercase().contains("windowsnotepad"))
                && !e.CurrentIsOffscreen().map_err(|_| PIN)?.as_bool()
                && e.CurrentIsEnabled().map_err(|_| PIN)?.as_bool()
            {
                if button.is_some() {
                    return Err(PIN);
                }
                button = Some(e);
            }
        }
        let e = button.ok_or(PIN)?;
        let r = e.CurrentBoundingRectangle().map_err(|_| PIN)?;
        if GetAncestor(
            WindowFromPoint(POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            }),
            GA_ROOT,
        ) != bar
        {
            return Err(PIN);
        }
        let invoke = e
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .map_err(|_| PIN)?;
        super::notepad::require_clean_profile()?;
        w.current(&ui.stop)?;
        if interaction()? != activity {
            return Err("Intervention before the shortcut. No input sent.");
        }
        ui.stop.check()?;
        invoke.Invoke().map_err(|_| FAILED)
    }
}

pub fn open(w: &Window, ui: &JobUi, activity: u32, app: &str) -> Fallible<(Window, u32)> {
    let baseline = match app {
        "settings" => shortcut(w, ui, activity, &[VK_LWIN, VK_I])?,
        "explorer" => shortcut(w, ui, activity, &[VK_LWIN, VK_E])?,
        "notepad" => {
            pinned_notepad(w, ui, activity)?;
            activity
        }
        _ => return Err(FAILED),
    };
    for _ in 0..60 {
        ui.stop.check()?;
        std::thread::sleep(Duration::from_millis(75));
        if interaction()? != baseline {
            return Err(FAILED);
        }
        if foreground() == w.root || foreground().0 == 0 {
            continue;
        }
        if let Ok(next) = Window::bind() {
            if !next.app_matches(app) {
                return Err(FAILED);
            }
            if next.inspect(&ui.stop).is_err() {
                continue;
            }
            next.current(&ui.stop)?;
            if app == "notepad" {
                next.blank(&ui.stop)?
            }
            if interaction()? != baseline {
                return Err(FAILED);
            }
            return Ok((next, baseline));
        }
    }
    Err(FAILED)
}
