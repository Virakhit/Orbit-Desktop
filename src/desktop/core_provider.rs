//! Capability evidence is isolated from consent. No metadata-only upgrade.
use super::*;
use crate::desktop::services::{Choice, Service, Usage};
use orbit_desktop::provider::{
    CapabilityStatus, ProviderFeature, ReadinessKey, ReplyMode, TransportMode,
    OLLAMA_LOOPBACK_CAVEAT,
};

pub(crate) fn key(choice: &Choice, stamp: Stamp) -> ReadinessKey {
    // Only one credential slot per service exists in this binary.
    choice.readiness_key(
        if choice.service == Service::Ollama {
            "loopback"
        } else {
            "OrbitDesktop Windows vault slot"
        },
        stamp.session.0,
    )
}
pub(crate) fn destination(choice: &Choice) -> String {
    let disclosure = match choice.service {
        Service::Ollama => OLLAMA_LOOPBACK_CAVEAT,
        Service::OpenAI => "Foreground, store=false. This does not guarantee zero retention.",
        _ => "",
    };
    format!("{}\r\n{}", choice.destination(), disclosure)
}
impl SessionCoordinator {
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
            Mode::VisualProbe => &[Vision, StructuredStep],
            _ => return Err(STALE),
        };
        for &f in features {
            if i.registry.report(k, f).status != CapabilityStatus::Verified {
                i.registry.record(k, f, CapabilityStatus::Verified, None);
            }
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
        Ok(i.registry.transport_for(k, true).mode == TransportMode::Streaming)
    }
}
pub(crate) fn usage_text(usage: &Usage) -> String {
    let u = usage.snapshot();
    if u.calls == 0 {
        return String::new();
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
        " · {} requests · {tokens} tokens · {cost} · {} ms · {} uncertain",
        u.calls, u.elapsed_ms, u.uncertain_calls
    )
}
