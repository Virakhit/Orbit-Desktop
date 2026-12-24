//! Optional read-only Explorer shortcut. Only the user supplies a local path.
//! No model text, shell command, UNC paths, shortcuts or implicit directories.
use super::{
    control::Window,
    core_live::{coordinator, Capability},
    native::*,
    worker::{Decision, JobUi},
    Fallible,
};
use std::{
    path::{Component, Path},
    time::Duration,
};
use windows::Win32::{
    System::SystemInformation::GetSystemWindowsDirectoryW,
    UI::Accessibility::UIA_TabItemControlTypeId,
};
const BAD: &str =
    "Use an absolute path to a disposable folder under the local temporary directory.";
pub fn requested(goal: &str) -> Option<&str> {
    let (head, tail) = goal.split_once(':')?;
    let head = head.to_lowercase();
    (head.contains("pdf") && (head.contains("folder") || head.contains("โฟลเดอร์")))
        .then_some(tail.trim().trim_matches('"'))
}
fn check(path: &str) -> Fallible<()> {
    let root = std::env::temp_dir();
    let p = Path::new(path);
    if !p.is_absolute()
        || path.starts_with('\\')
        || path.contains(['"', ',', '\n', '\r'])
        || path[2..].contains(':')
        || p.parent() != Some(root.as_path())
        || !matches!(p.components().next_back(), Some(Component::Normal(_)))
    {
        return Err(BAD);
    }
    let meta = p.symlink_metadata().map_err(|_| BAD)?;
    use std::os::windows::fs::MetadataExt;
    if !meta.is_dir()
        || meta.file_attributes() & 0x400 != 0
        || p.canonicalize().map_err(|_| BAD)?.parent()
            != Some(root.canonicalize().map_err(|_| BAD)?.as_path())
    {
        return Err(BAD);
    }
    Ok(())
}
pub fn open(ui: &JobUi, path: &str) -> Fallible<Window> {
    let core = coordinator();
    if core.full() {
        return Err(
            "Opening another folder expands scope. Revoke or focus the selected Explorer window.",
        );
    }
    check(path)?;
    let s = core.current()?;
    let prompt=format!("Open this disposable folder in Explorer and verify its address locally?\r\n{path}\r\nNo files will be opened.");
    let decision = core.request(s, Capability::Control, || ui.ask(prompt, None, None))?;
    if !matches!(decision, Decision::Allow(None)) {
        return Err("Folder launch declined.");
    }
    focused(ui.orbit)?;
    let activity = super::control::interaction()?;
    let mut buf = [0u16; 1024];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(BAD);
    }
    let exe = std::path::PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_| BAD)?)
        .join("explorer.exe");
    check(path)?;
    ui.stop.check()?;
    let mut process = std::process::Command::new(exe)
        .args(["/n,", path])
        .spawn()
        .map_err(|_| "Windows declined Explorer launch.")?;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        ui.stop.check()?;
        let _ = process.try_wait();
        if super::control::interaction()? != activity {
            return Err("User took over during Explorer launch.");
        }
        if foreground() == ui.orbit || foreground().0 == 0 {
            continue;
        }
        if let Ok(w) = Window::bind() {
            if !w.path.ends_with("\\explorer.exe") {
                return Err("Unexpected foreground during launch.");
            }
            if verify(&w, ui, path).is_ok() {
                return Ok(w);
            }
        }
    }
    Err("Explorer address unverified. Focus the unmaximized folder and ask again.")
}
pub fn verify(w: &Window, ui: &JobUi, path: &str) -> Fallible<()> {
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
        let mut matched = false;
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
            if matched {
                return Err(CHANGED);
            }
            let location = browser.LocationURL().map_err(|_| CHANGED)?.to_string();
            let url = reqwest::Url::parse(&location).map_err(|_| CHANGED)?;
            if url.scheme() != "file"
                || url.host_str().is_some()
                || url.to_file_path().map_err(|_| CHANGED)? != Path::new(path)
            {
                return Err(CHANGED);
            }
            matched = true;
        }
        if !matched {
            return Err(CHANGED);
        }
    }
    w.current(&ui.stop)
}
