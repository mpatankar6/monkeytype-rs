//! Typing-test engine, ported from Monkeytype's `frontend/src/ts/test/`.
//! Pure Rust, no browser APIs, so it can be unit-tested natively.
//!
//! Upstream commit: see `UPSTREAM_COMMIT` at the repository root.

pub mod events;
pub mod hangul;
pub mod js;
pub mod lz;
pub mod object_hash;
pub mod xp;
pub mod numbers;
pub mod strings;
pub mod result;
pub mod direction;
pub mod random;
pub mod replay;
pub mod search;
pub mod text;
pub mod words;
pub mod config;
pub mod session;
pub mod format;
pub mod render;
pub mod commandline;
pub mod custom_text;
pub mod live_stats;
pub mod words_history;
pub mod funbox;
pub mod hotkeys;
pub mod config_setter;
pub mod results_query;
pub mod layout_emulator;
pub mod pace_caret;
pub mod practise_words;
pub mod weak_spot;
