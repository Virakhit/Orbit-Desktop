//! One GUI job at a time. Bounded, volatile, timing-only data.
//! Nested durations overlap. Never pass user strings, pixels or provider bodies.
use super::services::Choice;
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Instant,
};
struct Task {
    id: u64,
    start: Instant,
    step: u32,
    group: String,
    calls: Vec<String>,
    summary: String,
    events: BTreeMap<&'static str, (u128, u128, u32)>,
    before: [u64; 3],
    stages: BTreeMap<(u32, &'static str), (u128, u32)>,
}
static ACTIVE: Mutex<Option<Task>> = Mutex::new(None);
// Process totals let adjacent tasks reveal idle admissions. Only active
// jobs retain timings. No target, key codes, payload or position is recorded.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
pub enum Admission {
    Capture,
    Send,
    Dispatch,
}
fn counts() -> [u64; 3] {
    COUNTS.each_ref().map(|c| c.load(Ordering::Relaxed))
}
pub fn admitted(kind: Admission) {
    let name = match kind {
        Admission::Capture => "capture",
        Admission::Send => "send",
        Admission::Dispatch => "dispatch",
    };
    COUNTS[kind as usize].fetch_add(1, Ordering::Relaxed);
    event(name);
}
pub fn event(name: &'static str) {
    event_at(name, Instant::now());
}
pub fn event_at(name: &'static str, at: Instant) {
    if let Ok(mut slot) = ACTIVE.lock() {
        if let Some(t) = slot.as_mut() {
            let us = at.saturating_duration_since(t.start).as_micros();
            let entry = t.events.entry(name).or_insert((us, us, 0));
            entry.0 = entry.0.min(us);
            entry.1 = entry.1.max(us);
            entry.2 += 1;
        }
    }
}
pub fn epoch(epoch: u64) {
    if let Ok(mut slot) = ACTIVE.lock() {
        if let Some(t) = slot.as_mut() {
            t.group.push_str(&format!(" · epoch {epoch}"));
        }
    }
}
pub fn begin(id: u64, start: Instant, c: &Choice) {
    let model = if c.service == super::services::Service::OpenAI
        && orbit_desktop::provider::documented_openai_model(&c.model).is_some()
    {
        &c.model
    } else {
        "custom"
    };
    if let Ok(mut slot) = ACTIVE.lock() {
        *slot = Some(Task {
            id,
            start,
            step: 0,
            group: format!(
                "{:?}/{model} · {} · {}",
                c.service,
                c.processing(),
                c.effort()
            ),
            stages: Default::default(),
            calls: vec![],
            summary: String::new(),
            events: BTreeMap::new(),
            before: counts(),
        })
    }
}
pub fn step(n: u32) {
    if let Ok(mut slot) = ACTIVE.lock() {
        if let Some(t) = slot.as_mut() {
            t.step = n;
        }
    }
}
pub struct Span(Option<(u64, u32)>, &'static str, Instant);
pub fn elapsed(name: &'static str, start: Instant) {
    let mut timing = span(name);
    timing.2 = start;
}
pub fn span(name: &'static str) -> Span {
    Span(
        ACTIVE
            .lock()
            .ok()
            .and_then(|s| s.as_ref().map(|t| (t.id, t.step))),
        name,
        Instant::now(),
    )
}
impl Drop for Span {
    fn drop(&mut self) {
        let Some((id, step)) = self.0 else { return };
        let us = self.2.elapsed().as_micros();
        if let Ok(mut slot) = ACTIVE.lock() {
            if let Some(t) = slot.as_mut().filter(|t| t.id == id) {
                let v = t.stages.entry((step, self.1)).or_default();
                v.0 += us;
                v.1 += 1;
            }
        }
    }
}
pub fn usage(u: &super::services::Usage, cached: Option<u64>, tier: Option<&str>, status: &str) {
    if let Ok(mut slot) = ACTIVE.lock() {
        if let Some(t) = slot.as_mut() {
            let show = |v: Option<u64>| v.map_or_else(|| "?".into(), |n| n.to_string());
            let report = super::core_live::provider::usage_text(u);
            let line=format!("step {} · attempt {} · {status} · tier {} · call cached {} · cumulative in {} out {}{report}",
                t.step,u.calls.saturating_add(u.not_sent),tier.unwrap_or("unknown"),show(cached),show(u.input_tokens),show(u.output_tokens));
            if t.calls.len() == 16 {
                t.calls.remove(0);
            }
            t.summary = report;
            t.calls.push(line);
        }
    }
}
pub fn finish() -> (String, String) {
    let Some(t) = ACTIVE.lock().ok().and_then(|mut s| s.take()) else {
        return Default::default();
    };
    let mut total = BTreeMap::new();
    let mut breakdown = String::new();
    let mut last = None;
    for ((step, k), (us, n)) in t.stages {
        if last != Some(step) {
            breakdown.push_str(&format!("\r\nStep {step}"));
            last = Some(step)
        }
        breakdown.push_str(&format!(" · {k} ×{n} {:.1}", us as f64 / 1000.));
        *total.entry(k).or_insert(0u128) += us;
    }
    let elapsed = t.start.elapsed().as_micros();
    let auto = elapsed.saturating_sub(*total.get("approval").unwrap_or(&0));
    let detail = total
        .iter()
        .map(|(n, v)| format!("{n} {:.1}", *v as f64 / 1000.))
        .collect::<Vec<_>>()
        .join(" · ");
    let events = t
        .events
        .iter()
        .map(|(name, (first, last, n))| format!("{name} {first}/{last}/{n}"))
        .collect::<Vec<_>>()
        .join(" · ");
    let report=format!(
        "Job {} · {} · ms (nested) · total {} · auto {}\r\n{detail}\r\nEvents (first/last us/count) {events}\r\nCapture/send/dispatch {:?} → {:?}{breakdown}\r\n{}",
        t.id,
        t.group,
        elapsed / 1000,
        auto / 1000,
        t.before,counts(),t.calls.join("\r\n")
    );
    (report, t.summary)
}

// reqwest runs this layer only on a new connection. Includes DNS and TLS.
#[derive(Clone)]
pub struct Connect;
#[derive(Clone)]
pub struct Measured<S>(S);
impl<S> tower_layer::Layer<S> for Connect {
    type Service = Measured<S>;
    fn layer(&self, inner: S) -> Self::Service {
        Measured(inner)
    }
}
impl<S, R> tower_service::Service<R> for Measured<S>
where
    S: tower_service::Service<R>,
    S::Future: Send + 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future =
        std::pin::Pin<Box<dyn std::future::Future<Output = Result<S::Response, S::Error>> + Send>>;
    fn poll_ready(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx)
    }
    fn call(&mut self, req: R) -> Self::Future {
        let timing = span("connect");
        let future = self.0.call(req);
        Box::pin(async move {
            let _timing = timing;
            future.await
        })
    }
}
