//! Test-only Win32 control on a non-input desktop. Never switch desktops,
//! set global focus, sample the host framebuffer, or inject system events.
use super::super::{control::drag_path, native::id};
use super::*;

fn selection() -> Step {
    Step {
        version: 1,
        job: 1,
        observation: 1,
        target: "fixture".into(),
        operation: Op::Drag,
        x: 36,
        y: 36,
        end_x: 290,
        end_y: 36,
        text: String::new(),
        precondition: "current".into(),
        evidence: "changed".into(),
    }
}
#[test]
fn path_uses_physical_pixels_and_never_moves_after_cancel() {
    let mut p = selection();
    p.y = 91;
    p.end_y = 3;
    let path = drag_path(&p).unwrap();
    assert_eq!(path.last(), Some(&(290, 3)));
    assert!(path
        .windows(2)
        .all(|pair| pair[0].0 < pair[1].0 && pair[0].1 > pair[1].1));
    let rect = Rect {
        x: -1536,
        y: -500,
        width: 800,
        height: 600,
    };
    assert_eq!(marker_tip(rect, 290, 3), Some((-1246, -497)));
    let stop = StopToken::default();
    let mut sent = Vec::new();
    for point in path {
        if sent.len() == 4 {
            stop.request_stop()
        }
        if stop.check().is_err() {
            break;
        }
        sent.push(point);
    }
    assert_eq!(sent.len(), 4);
    assert_ne!(sent.last(), Some(&(290, 3)));
}
#[test]
#[ignore = "Requires standard integrity. Creates an isolated non-input desktop with one disposable EDIT and a layered cursor"]
fn isolated_drag() {
    exercise_drag(true);
}
#[test]
#[ignore = "Requires a standard integrity isolated desktop, no screenshot output"]
fn isolated_selection_contract() {
    exercise_drag(false);
}
fn exercise_drag(record: bool) {
    crate::desktop::interactive::isolated(move || unsafe {
        let root = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!("Orbit isolated fixture"),
            WS_POPUP,
            80,
            80,
            560,
            162,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!("Orbit Desktop   /   Drag to select this sample text"),
            WS_VISIBLE | WS_CHILD | WINDOW_STYLE(ES_MULTILINE as u32),
            0,
            0,
            560,
            162,
            Some(root),
            None,
            None,
            None,
        )
        .unwrap();
        let _ = ShowWindow(root, SW_SHOWNOACTIVATE);
        let font = CreateFontW(
            -22,
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            0,
            w!("Segoe UI"),
        );
        SendMessageW(
            edit,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
        let r = RECT {
            left: 24,
            top: 24,
            right: 540,
            bottom: 148,
        };
        SendMessageW(edit, 0xb3, None, Some(LPARAM(&r as *const _ as isize)));
        let mut sprite = Sprite::new(116, 116, 96, "Drag start").unwrap();
        let p = selection();
        let path = drag_path(&p).unwrap();
        let emit = |msg, x, y| {
            super::super::control::send(
                id(edit),
                msg,
                usize::from(msg != WM_LBUTTONUP),
                (x | (y << 16)) as isize,
            )
            .unwrap()
        };
        let expected = super::super::control::selection_range(
            &p,
            "drag across the editor",
            "Orbit Desktop   /   Drag to select this sample text",
            0,
            |x, y| Some(emit(0xd7, x, y) & 0xffff),
        )
        .unwrap();
        let mut evidence = Vec::new();
        emit(WM_LBUTTONDOWN, p.x, p.y);
        let mut previous = 0;
        for (i, (x, y)) in std::iter::once((p.x, p.y))
            .chain(path.iter().copied())
            .enumerate()
        {
            if i > 0 {
                emit(WM_MOUSEMOVE, x, y);
            }
            if i == path.len() {
                emit(WM_LBUTTONUP, x, y);
            }
            sprite.x = x + 80;
            sprite.y = y + 80;
            sprite.label = if i == 0 {
                "Orbit  ·  Drag start"
            } else if i == path.len() {
                "Orbit  ·  Drop"
            } else {
                "Orbit  ·  Dragging"
            }
            .into();
            sprite.paint(true).unwrap();
            let mut bounds = RECT::default();
            GetWindowRect(sprite.hwnd, &mut bounds).unwrap();
            assert_eq!((bounds.left + 24, bounds.top + 24), (sprite.x, sprite.y));
            let sel = SendMessageW(edit, 0xb0, None, None).0;
            let length = (sel >> 16) - (sel & 65535);
            assert!(length >= previous);
            previous = length;
            if i == path.len() / 2 || i == path.len() {
                assert_eq!(
                    ((sel as usize & 0xffff), sel as usize >> 16) == expected,
                    i == path.len()
                );
            }
            if record && (i == 0 || i == path.len() / 2 || i == path.len()) {
                eprintln!("native EDIT x={x} y={y} selected={length}");
                evidence.push(snapshot(edit, &sprite, x, y));
            }
        }
        assert!(previous > 10);
        super::super::control::v2_control_tests::check_cancelled_capture(root, edit);
        let interrupted = emit(0xb0, 0, 0);
        assert_ne!((interrupted & 0xffff, interrupted >> 16), expected);
        let hwnd = sprite.hwnd;
        drop(sprite);
        assert!(!IsWindow(Some(hwnd)).as_bool());
        assert!(super::super::core_native::overlay_cleared());
        DestroyWindow(root).unwrap();
        let _ = DeleteObject(font.into());

        if !record {
            return;
        }
        let mut bytes = Vec::new();
        for frame in evidence {
            bytes.extend(frame);
            bytes.extend(vec![210; 560 * 4 * 2]);
        }
        let image = ScreenFrame {
            width: 560,
            height: 492,
            media_type: "image/bgra".into(),
            bytes,
        };
        let png = super::super::model::encode(&image).unwrap();
        std::fs::create_dir_all("docs/evidence/perf").unwrap();
        std::fs::write("docs/evidence/perf/isolated-drag.png", png.bytes).unwrap();
    })
}
/// The cursor is excluded from capture. Composite its actual GDI renderer
/// into the isolated control's WM_PRINTCLIENT DIB at the checked hotspot.
unsafe fn snapshot(edit: HWND, sprite: &Sprite, x: i32, y: i32) -> Vec<u8> {
    let dc = CreateCompatibleDC(None);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: 560,
            biHeight: -162,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut ptr = std::ptr::null_mut();
    let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut ptr, None, 0).unwrap();
    let old = SelectObject(dc, bitmap.into());
    FillRect(
        dc,
        &RECT {
            left: 0,
            top: 0,
            right: 560,
            bottom: 162,
        },
        HBRUSH(GetStockObject(WHITE_BRUSH).0),
    );
    SendMessageW(
        edit,
        WM_PRINTCLIENT,
        Some(WPARAM(dc.0 as usize)),
        Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as _)),
    );
    assert!(SetViewportOrgEx(dc, x - 24, y - 24, None).as_bool());
    sprite.render(dc, true, false).unwrap();
    let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), 560 * 162 * 4).to_vec();
    SelectObject(dc, old);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(dc);
    bytes
}

#[test]
fn selection_contract_endpoints_keys_and_partial_drag() {
    use super::super::control::selection_range;
    let mut p = selection();
    let full = "Drag to select the entire line";
    let expected = |p: &Step, end| {
        selection_range(p, full, "abcdef", 0, |x, _| {
            Some(if x == p.x { 0 } else { end })
        })
    };
    assert_eq!(expected(&p, 6), Some((0, 6)));
    assert_eq!(expected(&p, 3), None);
    assert_eq!(expected(&p, 7), None);
    assert_eq!(
        selection_range(
            &p,
            "Drag to select the third word",
            "abc def ghi",
            0,
            |x, _| Some(if x == p.x { 0 } else { 3 })
        ),
        None
    );
    assert_eq!(
        selection_range(
            &p,
            "Drag to select the entire first line",
            "abc\r\ndef",
            0,
            |x, _| Some(if x == p.x { 0 } else { 3 })
        ),
        Some((0, 3))
    );
    p.operation = Op::Click;
    assert_eq!(
        selection_range(&p, "click here", "abcdef", 0, |_, _| Some(3)),
        Some((3, 3))
    );
    assert_eq!(expected(&p, 6), None);
    p.operation = Op::Key;
    for (key, range) in [
        ("Ctrl+A", Some((0, 6))),
        ("End", Some((6, 6))),
        ("Shift+Left", Some((1, 2))),
        ("Right", Some((3, 3))),
        ("Down", None),
    ] {
        p.text = key.into();
        assert_eq!(
            selection_range(&p, "press key", "abcdef", 2 | (2 << 16), |_, _| None),
            range
        );
    }
}
