//! Orbit Desktop scaffold.
//!
//! This crate currently defines implementation-neutral data types and ports for
//! a Windows desktop AI assistant. It does not capture the screen, inject
//! input, access a microphone, draw an overlay, contact a provider, or run a
//! job. Adapters and orchestration are left for later work.

pub mod audio;
pub mod authorization;
pub mod input;
pub mod job;
pub mod overlay;
pub mod provider;
pub mod runtime;
pub mod screen;
