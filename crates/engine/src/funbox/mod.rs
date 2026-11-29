//! Funboxes: port of `packages/funbox` and `frontend/src/ts/test/funbox`.
//!
//! - [`types`], [`list`], [`validation`] — the `@monkeytype/funbox` package
//!   (metadata for every funbox, `checkCompatibility`, `checkForcedConfig`).
//! - [`config_validation`] — `frontend/src/ts/config/funbox-validation.ts`.
//! - [`functions`], [`generate`], [`pseudolang`], [`polyglot`] — the word-level
//!   functions of `funbox-functions.ts` and the utils they call.
//! - [`active`] — [`ActiveFunboxes`], the active set, implementing the word
//!   generator's [`FunboxHooks`](crate::words::generator::FunboxHooks).
//! - [`effects`] — body classes, stylesheets and the other UI-facing
//!   behaviour, as data.

pub mod active;
pub mod config_validation;
pub mod effects;
pub mod functions;
pub mod generate;
pub mod list;
pub mod polyglot;
pub mod pseudolang;
pub mod types;
pub mod validation;

pub use active::{ActiveFunboxes, SharedRandom};
pub use list::{can_get_pb, get_funbox, get_funbox_names, get_funboxes, get_list as get_all_funboxes};
pub use types::{ConfigValue, FunboxMetadata, FunboxProperty};
pub use validation::{check_compatibility, check_forced_config};
