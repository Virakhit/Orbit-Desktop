//! Opt-in Windows-only evidence. The foreground target is created and
//! destroyed by this harness. No provider, system-wide input or file writes.
use super::{agent::*, control::Window, marks::Layer, native::*, session::Request, worker::*};
use orbit_desktop::{runtime::StopToken, screen::WindowId};
use std::{
    sync::mpsc::channel,
    time::{Duration, Instant},
};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};
unsafe fn pump() {
    let mut m = MSG::default();
    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    std::thread::sleep(Duration::from_millis(2));
}
unsafe fn read(w: HWND) -> String {
    let mut buf = [0; 500];
    let n = GetWindowTextW(w, &mut buf);
    String::from_utf16_lossy(&buf[..n as usize]).replace("\r\n", "\n")
}
#[test]
#[ignore = "Requires an interactive desktop. Focus the Orbit fixture only."]
fn editor_fixture() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut client = RECT {
            right: 800,
            bottom: 600,
            ..Default::default()
        };
        AdjustWindowRect(&mut client, WS_OVERLAPPEDWINDOW, false).unwrap();
        let root = CreateWindowExW(
            WS_EX_TOPMOST,
            w!("STATIC"),
            w!("Orbit fixture - click the editor"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            150,
            90,
            client.right - client.left,
            client.bottom - client.top,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let child = |kind, title, x, y, a, b, styles| {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                kind,
                title,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(styles),
                x,
                y,
                a,
                b,
                Some(root),
                None,
                None,
                None,
            )
            .unwrap()
        };
        child(
            w!("STATIC"),
            w!("Orbit arithmetic fixture"),
            20,
            30,
            300,
            30,
            0,
        );
        child(w!("STATIC"), w!("2+3?"), 330, 30, 100, 30, 0);
        let done = child(w!("STATIC"), w!("Waiting"), 440, 30, 160, 30, 0);
        let edit = child(
            w!("EDIT"),
            w!(""),
            30,
            435,
            720,
            120,
            WS_BORDER.0 | (ES_MULTILINE | ES_WANTRETURN) as u32,
        );
        for (x, y, name) in [(100, 100, w!("A")), (500, 300, w!("B"))] {
            child(w!("BUTTON"), name, x, y, 200, 100, 0);
        }
        let _ = SetForegroundWindow(root);
        let _ = SetFocus(Some(edit));
        let start = Instant::now();
        while foreground() != id(root) && start.elapsed().as_secs() < 60 {
            pump()
        }
        assert_eq!(foreground(), id(root));
        let _ = SetFocus(Some(edit));
        for _ in 0..180 {
            pump()
        }
        assert_eq!(GetFocus(), edit);
        let _ = HideCaret(Some(edit));
        let target = Window::bind().unwrap();
        eprintln!(
            "{} · {} x {}",
            target.name(),
            target.rect.width,
            target.rect.height
        );
        let origin = bounds(id(edit)).unwrap();
        for (x, y) in [(200, 150), (600, 350)] {
            let mut at = POINT { x, y };
            assert!(ClientToScreen(root, &mut at).as_bool());
            let a = at.x - target.rect.x;
            let b = at.y - target.rect.y;
            assert_eq!(
                GetAncestor(WindowFromPoint(at), GA_ROOT),
                root,
                "target must be hittable before drawing"
            );
            let step = Step {
                version: 1,
                job: 1,
                observation: 1,
                target: "fixture".into(),
                operation: Op::Rectangle,
                x: a,
                y: b,
                end_x: a + 25,
                end_y: b + 25,
                text: String::new(),
                precondition: "current".into(),
                evidence: "mark".into(),
            };
            let mark = Layer::draw(&target, &step).unwrap();
            for _ in 0..65 {
                pump()
            }
            let dc = GetDC(None);
            let color = GetPixel(dc, at.x + 10, at.y).0;
            ReleaseDC(None, dc);
            eprintln!("Overlay ({x},{y}) composited pixel {color:X}");
            assert!(color & 255 > 190 && (color >> 16) & 255 < 100);
            assert_eq!(GetAncestor(WindowFromPoint(at), GA_ROOT), root);
            assert_eq!(
                WindowFromPoint(POINT {
                    x: origin.x + 10,
                    y: origin.y + 10
                }),
                edit
            );
            drop(mark);
            assert_eq!(GetFocus(), edit);
        }
        for op in [Op::Stroke, Op::Arrow, Op::Highlight, Op::Circle, Op::Label] {
            let mut at = POINT { x: 160, y: 130 };
            assert!(ClientToScreen(root, &mut at).as_bool());
            let x = at.x - target.rect.x;
            let y = at.y - target.rect.y;
            let label = op == Op::Label;
            let step = Step {
                version: 1,
                job: 2,
                observation: 1,
                target: "fixture".into(),
                operation: op,
                x,
                y,
                end_x: if label { 0 } else { x + 40 },
                end_y: if label { 0 } else { y + 40 },
                text: if label { "Orbit".into() } else { String::new() },
                precondition: "current".into(),
                evidence: "mark".into(),
            };
            let (dx, dy) = match op {
                Op::Circle | Op::Highlight => (20, 0),
                Op::Label => (0, 0),
                _ => (10, 10),
            };
            let sample = || {
                let dc = GetDC(None);
                let pixel = GetPixel(dc, at.x + dx, at.y + dy).0;
                ReleaseDC(None, dc);
                pixel
            };
            let before = sample();
            let layer = Layer::draw(&target, &step).unwrap();
            for _ in 0..55 {
                pump()
            }
            let pixel = sample();
            eprintln!("{op:?} pixel {before:X} -> {pixel:X}");
            assert_ne!(pixel, before);
            if label {
                assert!(pixel & 255 < 110)
            } else {
                assert!(pixel & 255 > 190 && (pixel >> 16) & 255 < 100)
            }
            assert_eq!(GetAncestor(WindowFromPoint(at), GA_ROOT), root);
            assert_eq!(GetFocus(), edit);
            drop(layer);
            for _ in 0..45 {
                pump()
            }
            assert_eq!(sample(), before);
        }
        let cases = [
 ("Type: Orbit Test 123","Orbit Test 123"),
 ("พิมพ์: ทดสอบ Orbit ไทย 123\nOrbit line 2","ทดสอบ Orbit ไทย 123\nOrbit line 2"),
 ("coordinate with the arithmetic fixture","5"),
 ("Type: This command is deliberately long to test interruption while typing and late results","stop"),
 ("Type: No text after a focus switch is permitted in the other field","focus"),
 ("Type: Denied","deny"),
 ("ประสานงานกับแอปตัวอย่าง","wait-focus"),
 ("Point to A","mark-a"),
 ("ชี้ B","mark-b"),
 ];
        for (i, (goal, expected)) in cases.into_iter().enumerate() {
            SetWindowTextW(done, w!("Waiting")).unwrap();
            SetWindowTextW(edit, w!("")).unwrap();
            let _ = SetFocus(Some(edit));
            // Focus restoration creates a new blinking caret in the test EDIT.
            let _ = HideCaret(Some(edit));
            for _ in 0..60 {
                pump()
            }
            let (out, rx) = channel();
            let stop = StopToken::default();
            let ui = JobUi {
                orbit: WindowId(0),
                number: i as u64 + 1,

                stop: stop.clone(),
                out,
                request: Request {
                    origin: None,
                    mode: Mode::Local,
                    choice: Default::default(),
                    ready: Default::default(),
                    previous: None,
                },
            };
            let thread = std::thread::spawn(move || work(ui, goal.to_owned()));
            let mut waiting = false;
            let mut marked = false;
            let mut decoy = None;
            let mut typed = None;
            let mut partial = None;
            let began = Instant::now();
            while !thread.is_finished() {
                pump();
                if began.elapsed().as_secs() > 15 {
                    stop.request_stop();
                }
                if !read(edit).is_empty() && typed.is_none() {
                    typed = Some(Instant::now());
                    if expected == "stop" {
                        stop.request_stop();
                        partial = Some(read(edit))
                    }
                    if expected == "focus" {
                        let _ = SetFocus(Some(root));
                        partial = Some(read(edit))
                    }
                }
                if expected == "5"
                    && typed.is_some_and(|t| t.elapsed() > Duration::from_millis(450))
                {
                    SetWindowTextW(done, w!("เสร็จ")).unwrap();
                }
                for msg in rx.try_iter() {
                    if let Message::Status(ref status) = msg {
                        if expected == "wait-focus" && status.contains("waiting for the fixture") {
                            assert_eq!(read(edit), "5");
                            waiting = true;
                            let other = CreateWindowExW(
                                WS_EX_TOPMOST,
                                w!("STATIC"),
                                w!("Orbit wait decoy"),
                                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                                100,
                                100,
                                300,
                                120,
                                None,
                                None,
                                None,
                                None,
                            )
                            .unwrap();
                            let _ = SetForegroundWindow(other);
                            let _ = SetFocus(Some(other));
                            assert_eq!(foreground(), id(other));
                            decoy = Some(other);
                            SetWindowTextW(done, w!("เสร็จ")).unwrap();
                        }
                        if expected.starts_with("mark-") && status.contains("Pointing") {
                            let mut at = if expected == "mark-a" {
                                POINT { x: 150, y: 100 }
                            } else {
                                POINT { x: 550, y: 300 }
                            };
                            assert!(ClientToScreen(root, &mut at).as_bool());
                            let sample = || {
                                let dc = GetDC(None);
                                let pixel = GetPixel(dc, at.x, at.y).0;
                                ReleaseDC(None, dc);
                                pixel & 255 > 190 && (pixel >> 16) & 255 < 100
                            };
                            let start = Instant::now();
                            while !sample() && start.elapsed() < Duration::from_secs(3) {
                                pump()
                            }
                            marked = sample();
                            stop.request_stop();
                            assert!(marked, "expected outline at client edge");
                            for _ in 0..160 {
                                pump()
                            }
                            assert!(!sample(), "Stop must clear the visible mark");
                        }
                    }
                    if let Message::Ask {
                        reply,
                        preview,
                        prompt,
                    } = msg
                    {
                        assert_eq!(foreground(), id(root));
                        assert!(preview.is_none());
                        assert!(
                            prompt.contains("local observation") || prompt.contains("NEW blank")
                        );
                        let _ = reply.send(if expected == "deny" {
                            Decision::Deny
                        } else {
                            Decision::Allow(None)
                        });
                    }
                }
            }
            let result = thread.join().unwrap();
            eprintln!("case {} · {}", i + 1, result.text);
            assert!(result.safe);
            match expected {
                "stop" | "focus" => {
                    assert_eq!(partial.as_deref(), Some(read(edit).as_str()));
                    assert!(read(edit).len() < goal.len() - 6);
                    assert!(!result.text.contains("verified."))
                }
                "wait-focus" => {
                    assert!(waiting && result.text.contains("focus changed"));
                    let other = decoy.unwrap();
                    assert_eq!(foreground(), id(other));
                    assert_eq!(read(edit), "5");
                    DestroyWindow(other).unwrap();
                    let _ = SetForegroundWindow(root);
                    let _ = SetFocus(Some(edit));
                }
                "mark-a" | "mark-b" => {
                    assert!(marked && result.text.contains("Stop requested"));
                    assert_eq!(read(edit), "");
                    assert_eq!(GetFocus(), edit);
                }
                "deny" => assert!(read(edit).is_empty() && result.text.contains("Declined")),
                _ => {
                    assert_eq!(read(edit), expected);
                    assert!(result.text.contains("verified"));
                    if expected == "5" {
                        assert_eq!(read(done), "เสร็จ")
                    }
                }
            }
        }
        // Cross-module scripted provider, actual UIA/capture/input. Each
        // iteration is driven by a fresh scoped observation and UI reply.
        SetWindowTextW(edit, w!("")).unwrap();
        let _ = SetFocus(Some(edit));
        let _ = HideCaret(Some(edit));
        for _ in 0..70 {
            pump()
        }
        let (out, rx) = channel();
        let choice = super::services::Choice {
            fast: false,
            low: false,
            service: super::services::Service::Ollama,
            model: "fixture".into(),
        };
        let ui = JobUi {
            orbit: WindowId(0),
            number: 20,
            stop: StopToken::default(),
            out,
            request: Request {
                origin: None,
                mode: Mode::Navigate,
                choice: choice.clone(),
                ready: super::session::Ready {
                    text: None,
                    visual: Some(choice),
                },
                previous: None,
            },
        };
        let thread = std::thread::spawn(move || {
            use windows::Win32::System::Com::*;
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let w = Window::bind().unwrap();
            let mut d = super::control::Driver::new(&w, &ui.stop);
            let response = super::session::visual(
                &ui,
                &mut d,
                "Write Orbit 57",
                &ui.request,
                |_, img, s, _| {
                    assert!(img.bytes[..12].iter().all(|x| *x == 0));
                    let wait = s.revision == 1;
                    let step = Step {
                        version: 1,
                        job: s.job,
                        observation: s.revision,
                        target: s.target.clone(),
                        operation: if wait { Op::Wait } else { Op::Type },
                        x: 0,
                        y: 0,
                        end_x: 0,
                        end_y: 0,
                        text: if wait { "" } else { "Orbit 57" }.into(),
                        precondition: "current".into(),
                        evidence: if wait { "refresh" } else { "exact_text" }.into(),
                    };
                    Ok((serde_json::to_string(&step).unwrap(), false))
                },
                Instant::now(),
            );
            d.release().unwrap();
            CoUninitialize();
            response
        });
        let mut checks = 0;
        while !thread.is_finished() {
            pump();
            if let Ok(Message::Ask { reply, preview, .. }) = rx.try_recv() {
                checks += 1;
                assert_eq!(foreground(), id(root));
                assert_eq!(preview.is_some(), checks <= 2);
                let mut image = preview;
                if let Some(f) = &mut image {
                    super::ui::mask(f, (0, 0), (2, 2))
                }
                reply
                    .send(Decision::Allow(image))
                    .unwrap_or_else(|_| panic!("consent expired"));
            }
        }
        let report = thread.join().unwrap().unwrap();
        assert!(report.contains("matched exactly"));
        assert_eq!(checks, 3);
        assert_eq!(read(edit), "Orbit 57");
        eprintln!("scripted wait, two redacted frames, one approval and exact read-back");
        DestroyWindow(root).unwrap();
    }
}

#[test]
#[ignore = "Only after starting fixtures/windows-lab.mjs. Reads UIA of the named synthetic folder or loopback page."]
fn external_fixture() {
    let name = std::env::var("ORBIT_LAB").unwrap();
    assert!(name.starts_with("OrbitLab-") && name.len() > 9);
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let start = Instant::now();
    let root = loop {
        let w = foreground();
        let mut b = [0; 256];
        let len = unsafe { GetWindowTextW(handle(w), &mut b) };
        let title = String::from_utf16_lossy(&b[..len as usize]);
        if title == name || title.starts_with(&format!("{name} - ")) {
            break w;
        }
        assert!(start.elapsed().as_secs() < 45, "Activate the lab fixture.");
        std::thread::sleep(Duration::from_millis(100));
    };
    let web = matches!(name.as_str(), "OrbitLab-Source" | "OrbitLab-Unavailable");
    let phrases = if web {
        [
            "Report the price and date",
            "ดูราคาและวันที่",
            "Price with source",
        ]
    } else {
        [
            "Count visible PDF files",
            "นับไฟล์ PDF",
            "How many PDFs are in view?",
        ]
    };
    for (i, goal) in phrases.into_iter().enumerate() {
        let (out, rx) = channel();
        let ui = JobUi {
            orbit: WindowId(0),
            number: i as u64 + 1,

            stop: StopToken::default(),
            out,
            request: Request {
                origin: None,
                mode: Mode::Local,
                choice: Default::default(),
                ready: Default::default(),
                previous: None,
            },
        };
        let thread = std::thread::spawn(move || work(ui, goal.into()));
        while !thread.is_finished() {
            if let Ok(Message::Ask {
                reply,
                preview,
                prompt,
            }) = rx.recv_timeout(Duration::from_millis(25))
            {
                assert_eq!(foreground(), root);
                assert!(preview.is_none() && prompt.contains("local observation"));
                assert!(prompt.contains(if web { "chrome.exe" } else { "explorer.exe" }));
                reply.send(Decision::Allow(None)).unwrap();
            }
        }
        let result = thread.join().unwrap();
        assert!(result.safe);
        eprintln!("round {} · {}", i + 1, result.text);
        if name == "OrbitLab-Unavailable" {
            assert!(result.text.contains("Source unavailable") && !result.text.contains("42 USD"))
        } else if web {
            assert!(
                result.text.contains("2026-01-01 · 42 USD")
                    && result.text.contains("http://127.0.0.1:")
            )
        } else {
            assert!(result.text.contains("3 PDF names among 5 visible"))
        }
    }
}

/// Dedicated Win32 desktop without DESKTOP_SWITCHDESKTOP access.
pub(super) fn isolated(run: impl FnOnce() + Send + 'static) {
    use windows::Win32::System::StationsAndDesktops::*;
    std::thread::spawn(move || unsafe {
        let name = format!(
            "OrbitDrag-{}-{}",
            std::process::id(),
            windows::Win32::System::Threading::GetCurrentThreadId()
        )
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
        let desk = CreateDesktopW(
            windows::core::PCWSTR(name.as_ptr()),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_CREATEWINDOW.0 | DESKTOP_READOBJECTS.0 | DESKTOP_WRITEOBJECTS.0,
            None,
        )
        .unwrap();
        let old =
            GetThreadDesktop(windows::Win32::System::Threading::GetCurrentThreadId()).unwrap();
        SetThreadDesktop(desk).unwrap();
        run();
        SetThreadDesktop(old).unwrap();
        CloseDesktop(desk).unwrap();
    })
    .join()
    .unwrap()
}
