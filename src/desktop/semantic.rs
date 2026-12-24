//! The model names a control and predicts its postcondition. Resolve again just
//! before use. No OS-global input, script evaluation, URL or command execution.
use super::{
    agent::{safe_text, Op, Step},
    control::{interaction, Window},
    native::{handle, pixels},
    settings::Automation,
    Fallible,
};
use orbit_desktop::{
    runtime::StopToken,
    screen::{Rect, ScreenFrame},
};
use windows::{
    core::BSTR,
    Win32::{System::Variant::VARIANT, UI::Accessibility::*},
};

const BAD: &str = "Control changed, protected or ambiguous. No automatic retry.";
const EFFECT: &str = "Could not confirm the expected control state. Check prior effects. No retry.";
#[derive(Clone, PartialEq, Eq)]
struct Node {
    role: &'static str,
    name: String,
    bounds: Rect,
    focused: bool,
    selected: bool,
    local_value: Option<String>,
}
impl Node {
    fn center(&self) -> (i32, i32) {
        (
            self.bounds.x + self.bounds.width as i32 / 2,
            self.bounds.y + self.bounds.height as i32 / 2,
        )
    }
    fn visible(&self, preview: &ScreenFrame) -> bool {
        let r = self.bounds;
        (r.y as usize..r.y as usize + r.height as usize).all(|y| {
            let offset = (y * preview.width as usize + r.x as usize) * 4;
            preview
                .bytes
                .get(offset..offset + 4 * r.width as usize)
                .is_some_and(|row| row.as_chunks::<4>().0.iter().all(|p| *p != [0; 4]))
        })
    }
}
#[derive(Default)]
pub struct View {
    pub origin: Option<String>,
    url: Option<String>,
    document: Option<IUIAutomationElement>,
    nodes: Vec<(Node, IUIAutomationElement)>,
}
fn origin(url: &str) -> Fallible<String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| BAD)?;
    if parsed.host_str() != Some("127.0.0.1")
        || parsed.scheme() != "http"
        || parsed.port().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(BAD);
    }
    Ok(parsed.origin().ascii_serialization())
}
pub(super) fn sensitive(text: &str) -> bool {
    let lower = text.to_lowercase();
    [
        "sk-",
        "bearer ",
        "private key",
        "password",
        "passcode",
        "one-time code",
        "api key",
        "api_key",
        "secret",
        "access token",
        "credit card",
        "รหัสผ่าน",
        "รหัสลับ",
        "บัตรเครดิต",
    ]
    .iter()
    .any(|s| lower.contains(s))
}
pub fn observe(w: &Window, stop: &StopToken) -> Fallible<View> {
    let _uia = super::perf::span("UIA");
    w.inspect(stop)?;
    let browser = w.path.ends_with("\\chrome.exe") || w.path.ends_with("\\msedge.exe");
    let mut result = View::default();
    let api = Automation::new()?.0;
    unsafe {
        let mut root = api.ElementFromHandle(handle(w.root)).map_err(|_| BAD)?;
        if browser {
            let url = w.document_url(stop)?;
            result.origin = Some(origin(&url)?);
            result.url = Some(url);
            let docs = root
                .FindAll(
                    TreeScope_Descendants,
                    &api.CreatePropertyCondition(
                        UIA_ControlTypePropertyId,
                        &VARIANT::from(UIA_DocumentControlTypeId.0),
                    )
                    .map_err(|_| BAD)?,
                )
                .map_err(|_| BAD)?;
            if docs.Length().map_err(|_| BAD)? != 1 {
                return Err(BAD);
            }
            root = docs.GetElement(0).map_err(|_| BAD)?;
            result.document = Some(root.clone());
        }
        let nodes = root
            .FindAll(
                TreeScope_Descendants,
                &api.CreateTrueCondition().map_err(|_| BAD)?,
            )
            .map_err(|_| BAD)?;
        let count = nodes.Length().map_err(|_| BAD)?;
        if !(0..=512).contains(&count) {
            return Err("Too many controls. Narrow the window.");
        }
        for i in 0..count {
            stop.check()?;
            let e = nodes.GetElement(i).map_err(|_| BAD)?;
            if e.CurrentIsOffscreen().map_err(|_| BAD)?.as_bool() {
                continue;
            }
            if e.CurrentIsPassword().map_err(|_| BAD)?.as_bool() {
                return Err(BAD);
            }
            let kind = e.CurrentControlType().map_err(|_| BAD)?;
            let Some((_, role)) = [
                (UIA_ButtonControlTypeId, "button"),
                (UIA_EditControlTypeId, "edit"),
                (UIA_HyperlinkControlTypeId, "link"),
                (UIA_MenuItemControlTypeId, "menu"),
                (UIA_ListItemControlTypeId, "item"),
                (UIA_TextControlTypeId, "text"),
                (UIA_TabItemControlTypeId, "tab"),
                (UIA_CheckBoxControlTypeId, "checkbox"),
            ]
            .into_iter()
            .find(|(id, _)| kind == *id) else {
                continue;
            };
            let mut bounds = pixels(e.CurrentBoundingRectangle().map_err(|_| BAD)?);
            if !w.rect.contains_rect(bounds) || bounds.is_empty() {
                continue;
            }
            bounds.x -= w.rect.x;
            bounds.y -= w.rect.y;
            let name = e.CurrentName().map_err(|_| BAD)?.to_string();
            if sensitive(&name) {
                return Err("Possible credential in visible UI. Sharing blocked.");
            }
            if !safe_text(&name)
                || name.contains(['\r', '\n'])
                || name.len() > 160
                || name.contains("sk-")
            {
                continue;
            }
            let focused = e.CurrentHasKeyboardFocus().map_err(|_| BAD)?.as_bool();
            let selected = matches!(role, "item" | "tab")
                && e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .and_then(|p| p.CurrentIsSelected())
                .is_ok_and(|v| v.as_bool());
            result.nodes.push((
                Node {
                    role,
                    name,
                    bounds,
                    focused,
                    selected,
                    local_value: if browser && role == "edit" {
                        let value = read_value(&e)?;
                        if sensitive(&value) {
                            return Err(BAD);
                        }
                        Some(value)
                    } else {
                        None
                    },
                },
                e,
            ));
        }
    }
    w.current(stop)?;
    Ok(result)
}
// Only a single static label on a reviewed loopback page. Retain the
// original UIA identities on the job thread, never a screen-text cache.
pub(super) struct Reference {
    window: Window,
    url: String,
    document: IUIAutomationElement,
    element: IUIAutomationElement,
    node: Node,
}
impl Reference {
    pub(super) fn read(&self, stop: &StopToken) -> Fallible<&str> {
        use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::*};
        let w = &self.window;
        w.check_source(stop)?;
        let api = Automation::new()?.0;
        let doc = &self.document;
        let e = &self.element;
        unsafe {
            let (x, y) = self.node.center();
            let point = POINT {
                x: w.rect.x + x,
                y: w.rect.y + y,
            };
            if GetAncestor(WindowFromPoint(point), GA_ROOT) != handle(w.root)
                || doc.CurrentIsOffscreen().map_err(|_| BAD)?.as_bool()
                || e.CurrentIsOffscreen().map_err(|_| BAD)?.as_bool()
                || e.CurrentIsPassword().map_err(|_| BAD)?.as_bool()
                || e.CurrentControlType().map_err(|_| BAD)? != UIA_TextControlTypeId
                || !api
                    .CompareElements(e, &api.ElementFromPoint(point).map_err(|_| BAD)?)
                    .map_err(|_| BAD)?
                    .as_bool()
            {
                return Err(BAD);
            }
            let mut rect = pixels(e.CurrentBoundingRectangle().map_err(|_| BAD)?);
            rect.x -= w.rect.x;
            rect.y -= w.rect.y;
            let location: IUIAutomationValuePattern = doc
                .GetCurrentPatternAs(UIA_ValuePatternId)
                .map_err(|_| BAD)?;
            if rect != self.node.bounds
                || location.CurrentValue().map_err(|_| BAD)? != self.url.as_str()
            {
                return Err(BAD);
            }
            stop.check()?;
            let text: IUIAutomationTextPattern = doc
                .GetCurrentPatternAs(UIA_TextPatternId)
                .map_err(|_| BAD)?;
            let body = text
                .DocumentRange()
                .and_then(|r| r.GetText(64))
                .map_err(|_| BAD)?
                .to_string();
            if body.len() > self.node.name.len() + 2
                || body.trim_end_matches(['\r', '\n']) != self.node.name
                || e.CurrentName().map_err(|_| BAD)? != self.node.name.as_str()
            {
                return Err(BAD);
            }
        }
        w.check_source(stop)?;
        super::transfer::value(&self.node.name)
    }
}
impl View {
    pub(super) fn reference(&self, window: &Window, preview: &ScreenFrame) -> Fallible<Reference> {
        let [(node, element)] = self.nodes.as_slice() else {
            return Err(BAD);
        };
        if node.role != "text" || !node.visible(preview) || self.origin.is_none() {
            return Err(BAD);
        }
        super::transfer::value(&node.name)?;
        Ok(Reference {
            window: window.clone(),
            url: self.url.clone().ok_or(BAD)?,
            document: self.document.clone().ok_or(BAD)?,
            element: element.clone(),
            node: node.clone(),
        })
    }
    pub fn describe(&self, preview: &ScreenFrame) -> String {
        self.nodes
            .iter()
            .filter(|(n, _)| n.visible(preview))
            .take(32)
            .map(|(n, _)| {
                format!(
                    "{} {:?} {:?}{}{}",
                    n.role,
                    n.name,
                    n.center(),
                    if n.focused { " focused" } else { "" },
                    if n.selected { " selected" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub fn same(&self, other: &Self) -> bool {
        self.url == other.url
            && self
                .nodes
                .iter()
                .map(|e| &e.0)
                .eq(other.nodes.iter().map(|e| &e.0))
    }
    fn resolve(&self, p: &Step) -> Fallible<&(Node, IUIAutomationElement)> {
        let name = p.text.lines().next().ok_or(BAD)?;
        let mut choices = self
            .nodes
            .iter()
            .filter(|(n, _)| n.name == name && n.center() == (p.x, p.y));
        let pair = choices.next().ok_or(BAD)?;
        if p.operation == Op::Select && !unique_item(&pair.0, self.nodes.iter().map(|(n, _)| n)) {
            return Err(BAD);
        }
        if choices.next().is_some() {
            return Err(BAD);
        }
        Ok(pair)
    }
    pub fn recoverable_coordinate_miss(&self, p: &Step) -> bool {
        // Ambiguous selection is a refusal, not a recoverable coordinate miss.
        if p.operation == Op::Select
            && self
                .nodes
                .iter()
                .filter(|(n, _)| n.name == p.text && matches!(n.role, "item" | "tab"))
                .count()
                > 1
        {
            return false;
        }
        self.resolve(p).is_err()
    }
    pub fn check(&self, p: &Step, goal: &str, preview: &ScreenFrame) -> Fallible<bool> {
        let (n, e) = self.resolve(p)?;
        let value = p.text.lines().nth(1).unwrap_or("");
        if !n.visible(preview) || !unsafe { e.CurrentIsEnabled() }.map_err(|_| BAD)?.as_bool() {
            return Err(BAD);
        }
        let normal = n.name.to_lowercase();
        if [
            "send",
            "pay",
            "buy",
            "subscribe",
            "submit",
            "login",
            "sign in",
            "save",
            "delete",
            "password",
            "credential",
            "security",
            "admin",
            "purchase",
            "transfer",
            "publish",
            "ส่ง",
            "ซื้อ",
            "จ่าย",
            "ลบ",
            "รหัส",
            "บันทึก",
        ]
        .iter()
        .any(|s| normal.contains(s))
        {
            return Err("Sensitive control. Review manually. No input sent.");
        }
        if self.origin.is_none() {
            return match p.operation {
                Op::Select if matches!(n.role, "item" | "tab") && !n.selected => {
                    Ok(n.role == "tab")
                }
                Op::Invoke
                    if matches!(n.name.as_str(), "Display" | "จอแสดงผล" | "การแสดงผล")
                        && super::settings::Target::identify().is_ok() =>
                {
                    Ok(true)
                }
                _ => Err(BAD),
            };
        }
        match p.operation {
            Op::Focus if n.role == "edit" && !n.focused => Ok(true),
            Op::Fill if n.role == "edit" && goal.contains(value) && read_value(e)?.is_empty() => {
                Ok(true)
            }
            Op::Invoke
                if matches!(n.role, "link" | "button")
                    && !self.nodes.iter().any(|(v, _)| v.name == value) =>
            {
                Ok(matches!(
                    normal.as_str(),
                    "next"
                        | "back"
                        | "details"
                        | "view details"
                        | "show more"
                        | "preview"
                        | "filter"
                        | "ถัดไป"
                        | "ย้อนกลับ"
                        | "รายละเอียด"
                        | "แสดงเพิ่มเติม"
                        | "ตัวอย่าง"
                ))
            }
            _ => Err(BAD),
        }
    }
    pub fn execute(&self, w: &Window, stop: &StopToken, p: &Step, activity: u32) -> Fallible<()> {
        let fresh = observe(w, stop)?;
        if !self.same(&fresh) {
            return Err(BAD);
        }
        let (_, e) = fresh.resolve(p)?;
        if p.operation == Op::Select && !self.same_element(p, e)? {
            return Err(BAD);
        }
        let hit = unsafe {
            windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(
                windows::Win32::Foundation::POINT {
                    x: w.rect.x + p.x,
                    y: w.rect.y + p.y,
                },
            )
        };
        if unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetAncestor(
                hit,
                windows::Win32::UI::WindowsAndMessaging::GA_ROOT,
            )
        } != handle(w.root)
        {
            return Err(BAD);
        }
        if self.origin.is_none() && p.operation == Op::Invoke {
            let target = super::settings::Target::identify()?;
            let (row, button) = Automation::new()?.read(&target, super::settings::Page::System)?;
            if !row.area.contains(orbit_desktop::screen::Point {
                x: w.rect.x + p.x,
                y: w.rect.y + p.y,
            }) {
                return Err(BAD);
            }
            let invoke = unsafe {
                button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            }
            .map_err(|_| BAD)?;
            w.current(stop)?;
            if interaction()? != activity {
                return Err(BAD);
            }
            stop.check()?;
            return unsafe { invoke.Invoke() }.map_err(|_| EFFECT);
        }
        let value = p.text.lines().nth(1).unwrap_or("");
        if p.operation == Op::Fill && !read_value(e)?.is_empty() {
            return Err(BAD);
        }
        w.current(stop)?;
        if interaction()? != activity {
            return Err(BAD);
        }
        stop.check()?;
        unsafe {
            match p.operation {
                Op::Select => e
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                    .and_then(|item| {
                        stop.check().map_err(|_| windows::core::Error::empty())?;
                        item.Select()
                    }),
                Op::Invoke => e
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .and_then(|button| {
                        stop.check().map_err(|_| windows::core::Error::empty())?;
                        button.Invoke()
                    }),
                Op::Fill => e
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .and_then(|field| {
                        stop.check().map_err(|_| windows::core::Error::empty())?;
                        field.SetValue(&BSTR::from(value))
                    }),
                Op::Focus => e.SetFocus(),
                _ => return Err(BAD),
            }
            .map_err(|_| EFFECT)
        }
    }
    fn same_element(&self, p: &Step, other: &IUIAutomationElement) -> Fallible<bool> {
        let approved = &self.resolve(p)?.1;
        unsafe { Automation::new()?.0.CompareElements(approved, other) }
            .map(|v| v.as_bool())
            .map_err(|_| EFFECT)
    }
    pub fn verify(
        &self,
        w: &Window,
        stop: &StopToken,
        p: &Step,
        activity: u32,
    ) -> Fallible<Window> {
        let _verification = super::perf::span("verify");
        for delay in [0, 16, 32, 64, 96, 100, 100, 100, 120, 140, 150, 162] {
            stop.check()?;
            std::thread::sleep(std::time::Duration::from_millis(delay));
            stop.check()?;
            let current = Window::bind()?;
            let mut expected_window = w.clone();
            if matches!(p.operation, Op::Fill | Op::Focus | Op::Select) || self.origin.is_none() {
                expected_window.edit = current.edit;
            }
            if current != expected_window || interaction()? != activity {
                return Err(EFFECT);
            }
            let next = observe(&current, stop)?;
            if self.origin != next.origin {
                return Err(EFFECT);
            }
            let expected = p.text.lines().nth(1).unwrap_or("");
            let ok = match p.operation {
                Op::Select => {
                    let (_, element) = next.resolve(p).map_err(|_| EFFECT)?;
                    if self.url != next.url || !self.same_element(p, element)? {
                        return Err(EFFECT);
                    }
                    selection_matches(&self.resolve(p)?.0, next.nodes.iter().map(|(n, _)| n))
                }
                Op::Invoke if self.origin.is_none() => Automation::new()?
                    .read(
                        &super::settings::Target::identify()?,
                        super::settings::Page::Display,
                    )
                    .is_ok(),
                Op::Invoke => next.nodes.iter().any(|(n, _)| n.name == expected),
                Op::Fill => {
                    (current.edit == w.edit || next.resolve(p)?.0.focused)
                        && read_value(&next.resolve(p)?.1)? == expected
                }
                Op::Focus => next.resolve(p)?.0.focused,
                _ => false,
            };
            if ok {
                current.current(stop)?;
                if interaction()? != activity {
                    return Err(EFFECT);
                }
                return Ok(current);
            }
        }
        Err(EFFECT)
    }
}
fn read_value(e: &IUIAutomationElement) -> Fallible<String> {
    unsafe {
        e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|v| v.CurrentValue())
            .map(|s| s.to_string())
            .map_err(|_| BAD)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_loopback_only() {
        assert_eq!(
            origin("http://127.0.0.1:8156/a").unwrap(),
            "http://127.0.0.1:8156"
        );
        for bad in [
            "https://example.com",
            "http://127.0.0.1:123@evil.org",
            "http://user@127.0.0.1:12/",
        ] {
            assert!(origin(bad).is_err())
        }
    }
}

fn unique_item<'a>(approved: &Node, nodes: impl Iterator<Item = &'a Node>) -> bool {
    nodes
        .filter(|n| n.name == approved.name && matches!(n.role, "item" | "tab"))
        .count()
        == 1
}
fn selection_matches<'a>(
    approved: &Node,
    mut nodes: impl Iterator<Item = &'a Node> + Clone,
) -> bool {
    !approved.selected
        && unique_item(approved, nodes.clone())
        && nodes.any(|n| {
            n.name == approved.name
                && n.role == approved.role
                && n.bounds == approved.bounds
                && n.selected
        })
}
#[test]
fn selection_contract_duplicate_and_changed_control() {
    let item = Node {
        role: "item",
        name: "Details".into(),
        bounds: Rect {
            x: 20,
            y: 10,
            width: 80,
            height: 24,
        },
        focused: false,
        selected: false,
        local_value: None,
    };
    let correct = Node {
        selected: true,
        ..item.clone()
    };
    let mut other = correct.clone();
    other.bounds.y += 32;
    assert!(selection_matches(&item, [&correct].into_iter()));
    assert!(!selection_matches(&item, [&item, &other].into_iter()));
    assert!(!selection_matches(&item, [&other].into_iter()));
    assert!(!selection_matches(&item, [&correct, &item].into_iter()));
}
