//! Optional read-only Explorer shortcut. Only the user supplies a local path.
//! No model text, shell command, UNC paths, shortcuts or implicit directories.
use super::{control::Window, worker::JobUi, Fallible};
use std::path::Path;
use windows::Win32::UI::Accessibility::UIA_TabItemControlTypeId;
pub fn requested(goal: &str) -> Option<&str> {
    let (head, tail) = goal.split_once(':')?;
    let head = head.to_lowercase();
    (head.contains("pdf") && (head.contains("folder") || head.contains("โฟลเดอร์")))
        .then_some(tail.trim().trim_matches('"'))
}
pub fn verify(w: &Window, ui: &JobUi, path: &str) -> Fallible<()> {
    if address(w, ui)? != Path::new(path) {
        return Err("Explorer address mismatch.");
    }
    Ok(())
}
pub fn address(w: &Window, ui: &JobUi) -> Fallible<std::path::PathBuf> {
    use windows::{
        core::Interface,
        Win32::{
            System::{
                Com::{CoCreateInstance, CLSCTX_ALL},
                Variant::VARIANT,
            },
            UI::Shell::{IShellWindows, IWebBrowser2, ShellWindows},
        },
    };
    const CHANGED: &str = "Explorer address changed. No verified inventory.";
    // Win11 breadcrumbs may omit parent directories. Resolve the address only
    // after matching the foreground HWND. Never read another window's URL.
    if w.items(&ui.stop, UIA_TabItemControlTypeId)?.len() != 1 {
        return Err(CHANGED);
    }
    unsafe {
        let shell: IShellWindows =
            CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).map_err(|_| CHANGED)?;
        let count = shell.Count().map_err(|_| CHANGED)?;
        if !(1..=128).contains(&count) {
            return Err(CHANGED);
        }
        let mut matched = None;
        for i in 0..count {
            ui.stop.check()?;
            let Ok(browser) = shell
                .Item(&VARIANT::from(i))
                .and_then(|d| d.cast::<IWebBrowser2>())
            else {
                continue;
            };
            if browser.HWND().map(|id| id.0 as u64) != Ok(w.root.0) {
                continue;
            }
            w.current(&ui.stop)?;
            if matched.is_some() {
                return Err(CHANGED);
            }
            let location = browser.LocationURL().map_err(|_| CHANGED)?.to_string();
            let url = reqwest::Url::parse(&location).map_err(|_| CHANGED)?;
            if url.scheme() != "file" || url.host_str().is_some() {
                return Err(CHANGED);
            }
            let dir = url.to_file_path().map_err(|_| CHANGED)?;
            if !dir.is_absolute() || dir.starts_with(r"\\") || dir.parent().is_none() {
                return Err(CHANGED);
            }
            matched = Some(dir);
        }
        w.current(&ui.stop)?;
        matched.ok_or(CHANGED)
    }
}

pub fn safe_name(s: &str) -> bool {
    let lower = s.to_lowercase();
    !s.is_empty()
        && s.trim() == s
        && s.len() <= 100
        && s.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') || ('ก'..='๙').contains(&c)
        })
        && !matches!(lower.as_str(), "aux" | "prn" | "nul" | "con")
        && !lower.starts_with("com")
        && !lower.starts_with("lpt")
}

// Ctrl+Shift+N is the Explorer New Folder accelerator. Only type into the
// resulting in-place rename edit after checking its identity and selection.
pub fn create(
    w: &Window,
    ui: &JobUi,
    activity: u32,
    dir: &Path,
    name: &str,
) -> Fallible<(Window, u32)> {
    use super::control::{class, interaction, send};
    use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    const BAD:&str="New folder unconfirmed. A default or partial folder may exist. Inspect Explorer before retrying.";
    if !w.app_matches("explorer") || !safe_name(name) || address(w, ui)? != dir {
        return Err(BAD);
    }
    let list = w.inventory(&ui.stop, false, 512)?;
    if !list.complete || list.items.iter().any(|n| n.name.eq_ignore_ascii_case(name)) {
        return Err(BAD);
    }
    let base = super::gui::shortcut(w, ui, activity, &[VK_CONTROL, VK_SHIFT, VK_N])?;
    let mut typed = false;
    for _ in 0..40 {
        ui.stop.check()?;
        std::thread::sleep(std::time::Duration::from_millis(90));
        if interaction()? != base {
            return Err("User activity during new folder creation. Check Explorer.");
        }
        let now = Window::bind()?;
        if now.root != w.root || now.pid != w.pid || now.rect != w.rect || now.layout != w.layout {
            return Err("Unexpected window after requesting a folder.");
        }
        if !typed && now.edit != w.edit && class(now.edit) == "edit" {
            now.inspect(&ui.stop)?;
            let original = now.read()?;
            if !(original.starts_with("New folder") || original.starts_with("โฟลเดอร์ใหม่"))
                || send(now.edit, 0xb0, 0, 0)? != original.encode_utf16().count() << 16
                || address(&now, ui)? != dir
            {
                return Err("New folder rename selection or address not confirmed.");
            }
            let cursor = super::marks::Cursor::typing(&now, &ui.stop, base)?;
            cursor.pulse()?;
            if now.read()? != original
                || send(now.edit, 0xb0, 0, 0)? != original.encode_utf16().count() << 16
            {
                return Err(BAD);
            }
            for code in name.encode_utf16() {
                now.current(&ui.stop)?;
                if interaction()? != base {
                    return Err("User activity during new folder creation. Check Explorer.");
                }
                send(now.edit, WM_CHAR, code.into(), 1)?;
            }
            now.current(&ui.stop)?;
            if now.read()? != name || interaction()? != base {
                return Err(BAD);
            }
            now.current(&ui.stop)?;
            let sent = unsafe {
                PostMessageW(
                    Some(super::native::handle(now.edit)),
                    WM_KEYDOWN,
                    windows::Win32::Foundation::WPARAM(13),
                    windows::Win32::Foundation::LPARAM(1),
                )
            };
            sent.map_err(|_| BAD)?;
            typed = true;
        } else if typed && class(now.edit) != "edit" && address(&now, ui)? == dir {
            let after = now.inventory(&ui.stop, false, 512)?;
            if after.complete
                && after
                    .items
                    .iter()
                    .filter(|v| v.name == name && !v.offscreen)
                    .count()
                    == 1
                && interaction()? == base
            {
                return Ok((now, base));
            }
        }
    }
    Err(BAD)
}
#[test]
fn no_paths_devices_or_injected_keys() {
    for s in [
        "..", "CON", "prn", "a\\b", "C:", "file.lnk", "\n", "a/b", "LPT2", "  ",
    ] {
        assert!(!safe_name(s))
    }
    assert!(safe_name("ทดสอบ 14"));
}
