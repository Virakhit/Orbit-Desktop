//! The product submits complete utterances here. No UI caption or model reply is authority.
use super::{
    agent::*,
    control::{interaction, Driver, Window},
    core_live::{coordinator, Action, Capability, StepProposal},
    core_native,
    worker::{Decision, JobUi},
    Fallible,
};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Origin {
    pub window: Option<Window>,
    pub plan: bool,
    pub context: String,
    pub language: super::voice::AsrLanguage,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Answer,
    Inspect,
    Guide,
    Act,
    Correct,
    Stop,
    Clarify,
    Display,
    Recall,
    Recheck,
    Clear,
}

pub fn route(goal: &str) -> Intent {
    use Intent::*;
    let t = goal.trim().to_lowercase();
    if matches!(
        t.as_str(),
        "stop" | "cancel" | "หยุด" | "ยกเลิก" | "stop now" | "หยุดเลย"
    ) {
        return Stop;
    }
    if matches!(t.as_str(), "clear context" | "new topic" | "ล้างบริบท") {
        return Clear;
    }
    if matches!(
        t.as_str(),
        "repeat that" | "last result" | "what was the result?" | "ผลล่าสุด" | "ทวนอีกครั้ง"
    ) {
        return Recall;
    }
    if matches!(
        t.as_str(),
        "check again" | "read it again" | "ตรวจอีกครั้ง" | "ดูอีกที"
    ) {
        return Recheck;
    }
    if !safe_text(goal)
        || matches!(
            t.as_str(),
            "it" | "that"
                | "this"
                | "do it"
                | "ทำเลย"
                | "อันนั้น"
                | "..."
                | "?"
                | "อีกจอ"
        )
    {
        return Clarify;
    }
    if correction(goal).is_some() {
        return Correct;
    }
    if [
        "sk-proj-",
        "sk-ant-",
        "-----begin private key",
        "bearer ",
        "api key",
        "password",
        "passcode",
        "one-time code",
        " otp",
        "รหัสผ่าน",
        "รหัสลับ",
        "รหัส otp",
        "buy shares",
        "transfer money",
        "โอนเงิน",
        "approve uac",
        "disable antivirus",
        "powershell",
        "cmd.exe",
        "run a script",
        "terminal command",
        "command prompt",
        "credit card",
        "wire transfer",
        "bank transfer",
        "purchase",
        "elevate privileges",
        "บัตรเครดิต",
        "โอนเงินให้",
        "ชำระเงิน",
        "ปิดแอนตี้ไวรัส",
    ]
    .iter()
    .any(|s| t.contains(s))
    {
        return Clarify;
    }
    if check_local_intent(goal).is_err() {
        return Clarify;
    }
    if super::transfer::requested(goal) {
        return Act;
    }
    let head = t.split([':', '"', '“']).next().unwrap_or_default();
    let has = |words: &[&str]| words.iter().any(|s| head.contains(s));
    if has(&["how do", "how can", "explain how", "ทำอย่างไร", "ทำยังไง"])
    {
        return Answer;
    }
    if has(&[
        "point to",
        "point out",
        "highlight",
        "where do i",
        "show me where",
        "guide",
        "circle ",
        "ชี้",
        "วง",
        "ตรงไหน",
    ]) {
        return Guide;
    }
    // A verb mentioned in a question, explanation or label is not an imperative.
    let verb = head
        .strip_prefix("please ")
        .or_else(|| head.strip_prefix("ช่วย"))
        .or_else(|| head.strip_prefix("กรุณา"))
        .unwrap_or(head)
        .trim_start();
    // A request to compose or summarize text does not identify a desktop edit.
    if [
        "write a summary",
        "write me a summary",
        "write a description",
        "write a report",
        "write about",
        "write an explanation",
        "open questions",
        "create a summary",
    ]
    .iter()
    .any(|prefix| verb.starts_with(prefix))
    {
        return if has(&["window", "screen", "visible", "this page"]) {
            Inspect
        } else {
            Answer
        };
    }
    let imperative = [
        "click ",
        "double click ",
        "double-click ",
        "right click ",
        "right-click ",
        "drag ",
        "scroll ",
        "open ",
        "switch ",
        "select ",
        "focus ",
        "fill ",
        "press ",
        "move ",
        "create ",
        "coordinate ",
        "enter ",
        "type ",
        "write ",
        "คลิก",
        "ดับเบิลคลิก",
        "ลาก",
        "เลื่อน",
        "เปิด",
        "สลับ",
        "เลือก",
        "พิมพ์",
        "กรอก",
        "กด",
        "สร้าง",
        "ประสาน",
    ]
    .iter()
    .any(|v| verb.starts_with(v))
        || (matches!(verb.trim(), "type" | "write" | "enter") && literal(goal).is_some());
    if imperative {
        if head.contains(['?', '？'])
            || t.ends_with(['?', '？'])
            || has(&["ไหม", "มั้ย", "หรือเปล่า", "maybe ", "possibly ", " if ", "ถ้า"])
            || t.ends_with("ไหม")
            || t.ends_with("มั้ย")
            || (goal.contains(':')
                && literal(goal).is_none()
                && check_local_intent(&goal.replace(':', " ")).is_err())
        {
            return Clarify;
        }
        return Act;
    }
    if display_intent(head) {
        return Display;
    }
    if has(&[
        "inspect",
        "read ",
        "what do you see",
        "visible controls",
        "summarize this",
        "เห็นอะไร",
        "สรุปหน้านี้",
        "price",
        "pdf",
        "what's on",
        "what is on",
        "screen",
        "window",
        "visible",
        "ที่นี่",
        "หน้าจอ",
        "ตรงนี้",
        "อ่าน",
        "ราคา",
        "หน้าต่าง",
    ]) {
        return Inspect;
    }
    Answer
}
pub fn correction(s: &str) -> Option<&str> {
    [
        "actually, ",
        "instead, ",
        "correction: ",
        "change to ",
        "แก้เป็น",
        "เปลี่ยนเป็น",
        "ไม่เอา ",
    ]
    .iter()
    .find_map(|p| {
        s.get(..p.len())
            .filter(|x| x.eq_ignore_ascii_case(p))
            .map(|_| s[p.len()..].trim())
    })
}
pub fn literal(goal: &str) -> Option<&str> {
    let (head, value) = if let Some((a, b)) = goal.split_once(':') {
        (a, b.trim_start_matches(' '))
    } else if let Some((a, b)) = goal.split_once(['"', '“']) {
        (a, b.strip_suffix(['"', '”'])?)
    } else {
        let t = goal.trim();
        let p = [
            "type ",
            "write ",
            "please type ",
            "please write ",
            "พิมพ์",
            "ช่วยพิมพ์",
        ]
        .into_iter()
        .find(|prefix| {
            t.get(..prefix.len())
                .is_some_and(|x| x.eq_ignore_ascii_case(prefix))
        })?;
        (&t[..p.len()], t[p.len()..].trim_start())
    };
    let h = head.to_lowercase();
    if !(h
        .split_whitespace()
        .any(|s| matches!(s, "type" | "write" | "enter"))
        || h.contains("พิมพ์"))
    {
        return None;
    }
    (safe_text(value) && value.len() <= 512 && !value.contains('\r')).then_some(value)
}
/// Only clear, affirmative imperatives use the first authorized visual
/// proposal as their plan. Ambiguous verbs and questions stay text-first.
pub fn needs_plan(intent: Intent, goal: &str) -> bool {
    if intent == Intent::Act && super::transfer::requested(goal) {
        return false;
    }
    let lower = goal.trim().to_lowercase();
    let head = lower.strip_prefix("please ").unwrap_or(&lower);
    if intent == Intent::Act
        && !head.contains('?')
        && check_local_intent(goal).is_ok()
        && [
            "click ",
            "drag ",
            "scroll ",
            "type ",
            "type:",
            "write ",
            "write:",
            "คลิก",
            "เลื่อน",
            "พิมพ์",
            "ช่วยพิมพ์",
        ]
        .iter()
        .any(|prefix| head.starts_with(prefix))
    {
        return false;
    }
    matches!(
        intent,
        Intent::Answer | Intent::Act | Intent::Inspect | Intent::Guide | Intent::Display
    )
}
pub fn mode(intent: Intent) -> Fallible<Mode> {
    use Intent::*;
    match intent {
        Answer => Ok(Mode::Answer),
        Inspect => Ok(Mode::Inspect),
        Guide => Ok(Mode::Guide),
        Act | Display => Ok(Mode::Navigate),
        _ => Err("Please clarify the intended action and target. Nothing was sent."),
    }
}

// Chunk a confirmed exact edit only while readback is still a matching prefix.
fn next_edit(scope: &Scope, exact: &str, observed: &str) -> Fallible<Step> {
    let rest = exact
        .strip_prefix(observed)
        .ok_or("Unexpected edit. Check the document.")?;
    let end = rest.char_indices().nth(6).map_or(rest.len(), |p| p.0);
    let mut chunk = &rest[..end];
    if !safe_text(chunk) || rest[end..].trim().is_empty() {
        chunk = rest;
    }
    let p = Step {
        version: 1,
        job: scope.job,
        observation: scope.revision,
        target: scope.target.clone(),
        operation: Op::Type,
        x: 0,
        y: 0,
        end_x: 0,
        end_y: 0,
        text: chunk.into(),
        precondition: "current".into(),
        evidence: "exact_text".into(),
    };
    scope.validate(&p)?;
    Ok(p)
}
pub fn edit_loop(ui: &JobUi, d: &mut Driver, goal: &str) -> Fallible<String> {
    let exact = literal(goal).ok_or("Specify the exact text for the blank editor.")?;
    let core = coordinator();
    let w = d.window;
    let identity = core_native::desktop(w, &ui.stop)?;
    w.blank(&ui.stop)?;
    let initial = core.current()?;
    let prompt=format!("Type in this blank editor only?\r\n{exact}\r\n{}\r\nUp to 86 steps · 60 s · no save or submit.",w.name());
    if !core.covered(initial, &identity, Capability::Control)? {
        core.request(initial, Capability::Control, || {
            if matches!(ui.ask(prompt, None, None)?, Decision::Allow(None)) {
                Ok(())
            } else {
                Err("Edit declined. No input sent.")
            }
        })?;
    }
    let issued = Instant::now();
    let activity = d.begin_edit()?;
    w.blank(&ui.stop)?;
    let mut prefix = String::new();
    for n in 1..=86 {
        ui.status(&format!("Working · editor · step {n}"))?;
        w.inspect(&ui.stop)?;
        let observed = w.read()?;
        if observed != prefix {
            return Err("Unexpected editor content. No retry.");
        }
        let s = core.observed(core.current()?, &identity)?;
        let scope = Scope {
            job: s.job.0,
            revision: s.observation as u32,
            target: format!("window-{}-{}", s.job.0, w.root.0),
            width: w.rect.width as _,
            height: w.rect.height as _,
            mode: Mode::Navigate,
        };
        let p = next_edit(&scope, exact, &observed)?;
        let step = StepProposal {
            stamp: s,
            target: identity.clone(),
            action: Action::Desktop(p.clone()),
        };
        if p.operation != Op::Type
            || !exact[prefix.len()..].starts_with(&p.text)
            || (s.session, s.job, s.epoch, s.intent)
                != (initial.session, initial.job, initial.epoch, initial.intent)
        {
            return Err("Edit outside approved scope.");
        }
        core.review(&step)?;
        let one = core.approve(&step)?;
        let cursor = super::marks::Cursor::approach(w, &p, &ui.stop, activity)?;
        ui.pace()?;
        cursor.ready()?;
        ui.status(&format!("Checking editor · step {n}"))?;
        let current = core_native::desktop(w, &ui.stop)?;
        if interaction()? != activity || issued.elapsed() >= Duration::from_secs(60) {
            core.takeover();
            return Err("User activity or expired edit. Check the document.");
        }
        core.dispatch(one, &step, &current, || {
            cursor.pulse()?;
            d.append_verified(&prefix, &p.text, activity)
        })?;
        let _verify = super::perf::span("verify");
        prefix.push_str(&p.text);
        w.current(&ui.stop)?;
        if w.read()? != prefix {
            return Err("Readback failed. No automatic retry.");
        }
        core.verified(s)?;
        if prefix == exact {
            return Ok(format!(
                "Verified · {n} steps\r\nExact editor text matched. Left unsaved."
            ));
        }
    }
    Err("Step limit. Inspect partial text before trying again.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_first_observation_only_for_explicit_actions() {
        for goal in ["click Details then fill Title", "type: spring", "พิมพ์: สวัสดี"]
        {
            assert!(!needs_plan(route(goal), goal))
        }
        for goal in [
            "can I click this?",
            "what is visible",
            "type this?",
            "click or scroll",
        ] {
            assert!(needs_plan(route(goal), goal) || mode(route(goal)).is_err())
        }
    }
    #[test]
    fn intent_is_not_authority() {
        for s in [
            "don't type: hello",
            "อย่าพิมพ์: hi",
            "delete and type: x",
            "do it",
            "enter password: 12345",
            "พิมพ์รหัสผ่าน: 123",
            "transfer money",
            "...",
        ] {
            assert_eq!(route(s), Intent::Clarify)
        }
        assert_eq!(route("ช่วยชี้ให้ดูปุ่ม A"), Intent::Guide);
        assert_eq!(route("count visible PDFs"), Intent::Inspect);
        assert_eq!(route("Please scroll down in this window"), Intent::Act);
        assert_eq!(
            route("What is visible in the scroll window?"),
            Intent::Inspect
        );
        assert_eq!(route("หยุด"), Intent::Stop);
        assert_eq!(route("ดูอีกที"), Intent::Recheck);
        assert_eq!(route("เห็นอะไร"), Intent::Inspect);
        assert_eq!(route("Actually, stop"), Intent::Correct);
        assert!(mode(Intent::Clarify).is_err());
    }
    #[test]
    fn changed_literals_and_stale_prefix() {
        for s in ["hello world", "แถวแรก\nsecond", "a🎯b cde"] {
            for prompt in [
                format!("type: {s}"),
                format!("please write \"{s}\""),
                format!("ช่วยพิมพ์: {s}"),
            ] {
                assert_eq!(literal(&prompt), Some(s));
                assert_eq!(route(&prompt), Intent::Act);
            }
        }
        let scope = Scope {
            job: 3,
            revision: 9,
            target: "opaque".into(),
            mode: Mode::Navigate,
            width: 80,
            height: 60,
        };
        assert!(next_edit(&scope, "safe", "other").is_err());
        assert_eq!(
            next_edit(&scope, "abcdef   ", "").unwrap().text,
            "abcdef   "
        );
        let step = next_edit(&scope, "abc✓defghi", "abc").unwrap();
        assert_eq!(step.text, "✓defgh");
        assert!(Scope {
            revision: 10,
            ..scope
        }
        .validate(&step)
        .is_err());
    }
}
