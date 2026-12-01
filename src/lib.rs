//! PlainDAW: a minimal, AI-friendly DAW. A project is plain files: instruments (nodes) that make
//! sound and commands (patterns) that say when; this crate checks, renders and measures them.

// `!(a < b)` is meant: it is also true when a value is not a number, which must fail a check.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod analyse;
pub mod edit;
pub mod engine;
pub mod error;
pub mod lang;
pub mod link;
pub mod listen;
pub mod measure;
pub mod midi;
pub mod node;
pub mod platform;
pub mod player;
pub mod project;
pub mod record;
pub mod reference;
pub mod score;
pub mod sounds;
pub mod starter;
pub mod timeline;
pub mod tools;
pub mod wav;
pub mod window;
