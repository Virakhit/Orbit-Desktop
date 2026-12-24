//! One GUI job at a time. Bounded, volatile, timing-only data.
//! Nested durations overlap. Never pass user strings, pixels or provider bodies.
use super::services::Choice;
use std::{collections::BTreeMap, sync::Mutex, time::Instant};
struct Task {
    id: u64,
    start: Instant,
    step: u32,
    group: String,
    calls: Vec<String>,
    stages: BTreeMap<(u32, &'static str), (u128, u32)>,
}
static ACTIVE: Mutex<Option<Task>> = Mutex::new(None);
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
pub fn usage(u: &super::services::Usage) {
    if let Ok(mut slot) = ACTIVE.lock() {
        if let Some(t) = slot.as_mut().filter(|t| t.calls.len() < 16) {
            let tier = u.tiers.last().copied().unwrap_or("unknown");
            let count = u.tokens.map_or("unknown".into(), |n| n.to_string());
            let cost = u
                .estimated_cost_micros
                .map_or("unknown".into(), |n| format!("{n} µUSD"));
            t.calls.push(format!(
                "step {} · call {} · {tier} · cumulative {count} tokens · {cost}",
                t.step, u.calls
            ));
        }
    }
}
pub fn finish() -> String {
    let Some(t) = ACTIVE.lock().ok().and_then(|mut s| s.take()) else {
        return String::new();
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
    format!(
        "Job {} · {} · ms (nested) · total {} · auto {}\r\n{detail}{breakdown}\r\n{}",
        t.id,
        t.group,
        elapsed / 1000,
        auto / 1000,
        t.calls.join("\r\n")
    )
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
