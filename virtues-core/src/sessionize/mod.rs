//! Sessionization: rolling sensor-cadence fragments up into the units of a life.
//!
//! Raw capture arrives at the *recorder's* cadence, not yours — 5-minute audio
//! slices, per-message chat rows, per-batch GPS points. None of those is a unit of
//! experience; they are the integrand. Before anything reasons over them they must
//! roll up into **sessions**: a conversation, a stay, a stretch of one context.
//!
//! This module is the family of those rollups. [`changepoint`] is the shared
//! primitive — offline optimal-partitioning over a normalised feature series —
//! and each submodule applies it to one modality: [`audio`] over loudness and
//! speaker count. [`messages`] cuts message conversations into
//! conversation-days at each night, with exchanges inside, and reads the gap
//! labels in [`labels`]. (Location visits live in `entity_resolution::places`
//! for historical reasons.)
//!
//! Every sessionizer is **mechanical**: it finds boundaries and stitches content,
//! with no model call. Words written about a session come afterwards: message
//! conversations get a title, a summary and exchange headings from the Lite slot
//! in [`summaries`]. Audio sessions are still labeled by the day pipeline. See
//! `agents/build/event-timeline.md`.

pub mod audio;
pub mod carry;
pub mod changepoint;
pub mod labels;
pub mod messages;
pub mod summaries;
