//! What every part of the app agrees on: the data, and how the screen and the engine talk.
//!
//! The screen sends a [`Command`] through a [`Service`] and gets [`Event`]s back, which a
//! [`Store`] keeps. Nothing here uses the network.

// For what the macros of `vs-lang` make in here.
extern crate self as vs_core;

pub mod ai;
pub mod auto;
pub mod detail;
pub mod dividends;
pub mod indicator;
pub mod language;
pub mod market;
pub mod maths;
pub mod research;
pub mod sample;
pub mod screen;
pub mod service;
pub mod store;
pub mod trade;
pub mod update;

pub use ai::*;
pub use auto::*;
pub use detail::*;
pub use dividends::*;
pub use indicator::*;
pub use language::*;
pub use market::*;
pub use research::*;
pub use screen::*;
pub use service::*;
pub use store::*;
pub use trade::*;
pub use update::*;

pub use vs_lang::{names, phrase, tr, trf};

pub use chrono;
pub use rust_decimal::{self, Decimal};

/// The name on screen. Everything that shows it reads it from here.
pub const APP_NAME: &str = "ValueScope";
/// Used in folders, the credential store and requests. Never contains anything personal.
pub const APP_ID: &str = "value-scope";
