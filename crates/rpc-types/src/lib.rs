#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[macro_use]
extern crate tracing;

pub mod types;

mod error;
pub use error::ResponseError;
pub use types::*;

#[cfg(feature = "test-utils")]
pub mod test_utils;

/// Conversion between node wire data and the shared domain models.
#[doc(hidden)]
pub mod codec;
#[doc(hidden)]
pub mod light_block;

/// The generated `protocol` protobuf messages.
///
/// Transport crates use these messages to speak the node protocol. Public
/// domain models live in [`types`].
#[doc(hidden)]
#[allow(missing_docs, dead_code, unused_imports, clippy::all, clippy::pedantic)]
pub mod proto {
    include!("generated/protocol.rs");
}
