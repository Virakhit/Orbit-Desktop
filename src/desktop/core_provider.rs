//! Capability evidence is isolated from consent. No metadata-only upgrade.
use super::*;
use crate::desktop::services::{Choice, Service, Usage};
use orbit_desktop::provider::{
    CapabilityStatus, ProviderFeature, ReadinessKey, ReplyMode, TransportMode,
    OLLAMA_LOOPBACK_CAVEAT,
};

fn account(choice: &Choice) -> &'static str {
    if choice.service.uses_environment() {
        "Windows OPENAI_API_KEY"
    } else if choice.service == Service::Ollama {
        "loopback"
    } else {
        "OrbitDesktop Windows vault slot"
    }
}
pub(crate) fn key(choice: &Choice, stamp: Stamp) -> ReadinessKey {
    choice.readiness_key(account(choice), stamp.session.0)
}
pub(crate) fn destination(choice: &Choice) -> String {
    let disclosure = match choice.service {
        Service::Ollama => OLLAMA_LOOPBACK_CAVEAT,
        Service::OpenAI if choice.fast => {
            "Fast Mode · 2× Standard. Foreground, store=false. Retention possible."
        }
        Service::OpenAI => "Foreground, store=false. This does not guarantee zero retention.",
        _ => "",
    };
    format!("{}\r\n{}", choice.destination(), disclosure)
}
impl SessionCoordinator {
    // A new test explicitly replaces the selected transport. Historical
    // reports alone never select SSE after a failed or declined retest.
    pub(in crate::desktop) fn reset_stream(&self) {
        self.lock().stream = None;
    }
    pub(in crate::desktop) fn streaming(&self, choice: &Choice) -> bool {
        let i = self.lock();
        i.stream.as_ref().is_some_and(|k| {
            *k == choice.readiness_key(account(choice), i.session.0)
                && i.registry.transport_for(k, true).mode == TransportMode::Streaming
        })
    }
    pub(in crate::desktop) fn delta(&self, s: Stamp, text: &str) -> Fallible<()> {
        let mut i = self.lock();
        i.check(s)?;
        if text.len() > 4096 {
            return Err("Text delta too large");
        }
        if let Some(Envelope {
            stamp,
            event: Event::TextDelta(t),
        }) = i.events.back_mut()
        {
            if *stamp == s && t.len() + text.len() <= 4096 {
                t.push_str(text);
                return Ok(());
            }
        }
        if i.events.len() == CAPACITY {
            return Err("Progress queue full");
        }
        i.emit(Event::TextDelta(text.into()));
        Ok(())
    }
    pub(in crate::desktop) fn record_probe(
        &self,
        s: Stamp,
        k: &ReadinessKey,
        mode: Mode,
    ) -> Fallible<()> {
        let mut i = self.lock();
        i.check(s)?;
        if k.session != s.session.0 {
            return Err(STALE);
        }
        use ProviderFeature::*;
        let features: &[_] = match mode {
            Mode::Connection => &[Metadata],
            Mode::TextProbe => &[Text],
            Mode::StreamProbe => &[Text, Streaming],
            Mode::VisualProbe => &[Vision, StructuredStep],
            _ => return Err(STALE),
        };
        for &f in features {
            if i.registry.report(k, f).status != CapabilityStatus::Verified {
                i.registry.record(k, f, CapabilityStatus::Verified, None);
            }
        }
        if mode == Mode::StreamProbe {
            i.stream = Some(k.clone());
        }
        Ok(())
    }
    pub(in crate::desktop) fn gate(
        &self,
        s: Stamp,
        k: &ReadinessKey,
        mode: Mode,
    ) -> Fallible<bool> {
        let i = self.lock();
        i.check(s)?;
        if k.session != s.session.0 {
            return Err(STALE);
        }
        let vision = match mode {
            Mode::Answer => false,
            Mode::Guide | Mode::Inspect | Mode::Navigate => true,
            _ => return Err(STALE),
        };
        i.registry
            .gate_completion(
                k,
                if vision {
                    ReplyMode::StructuredStep
                } else {
                    ReplyMode::Text
                },
                vision,
                vision,
            )
            .map_err(|_| {
                "Provider binding changed or unverified. Repeat the exact capability test."
            })?;
        Ok(!vision
            && i.stream.as_ref() == Some(k)
            && i.registry.transport_for(k, true).mode == TransportMode::Streaming)
    }
}
pub(crate) fn usage_text(usage: &Usage) -> String {
    let u = usage.snapshot();
    if u.calls == 0 && usage.not_sent == 0 {
        return String::new();
    }
    let mut detail = String::new();
    if usage.not_sent > 0 {
        detail.push_str(&format!(" · {} not sent", usage.not_sent));
    }
    if u.calls == 0 {
        return detail;
    }
    if usage.missing_usage > 0 {
        detail.push_str(&format!(
            " · {} received without usage",
            usage.missing_usage
        ));
    }
    if u.unknown_usage {
        if let Some(n) = usage.known_tokens {
            detail.push_str(&format!(" · known subtotal {n} tokens"));
        }
    }
    if u.estimated_cost_micros.is_none() {
        if let Some(n) = usage.known_cost_micros {
            detail.push_str(&format!(" · priced subtotal {n} µUSD (estimate)"));
        }
    }
    let tokens = u.tokens.map_or_else(|| "unknown".into(), |n| n.to_string());
    let cost = u
        .estimated_cost_micros
        .filter(|_| !u.unknown_usage)
        .map_or_else(
            || "cost unknown".into(),
            |n| format!("estimated USD {}.{:06}", n / 1_000_000, n % 1_000_000),
        );
    format!(
        "{} · {} requests · {tokens} tokens · {cost} · {} ms · {} delivery uncertain{detail}",
        usage.tier_report(),
        u.calls,
        u.elapsed_ms,
        u.uncertain_calls
    )
}
