#![cfg_attr(feature = "provider", doc = include_str!("../README.md"))]
#![cfg_attr(
    not(feature = "provider"),
    doc = "Static TRON ABI bindings. Use [`trc20`], [`trc721`] or [`sol!`] to encode and decode contract data. Enable `provider` for contract instances, deployment and event filtering."
)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(not(test), warn(unused_crate_dependencies))]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(test)]
extern crate self as tron_contract;

/// Static TRC20 ABI bindings and encode/decode helpers.
pub mod trc20;

/// Static TRC721 ABI bindings and encode/decode helpers.
pub mod trc721;

/// Event log decoding helpers for TRON smart contracts.
pub mod event;
/// The `sol!` macro (re-exported from alloy) for generating Solidity type bindings.
pub use alloy_sol_types::sol;
/// Re-exported alloy ABI types for use with generated calls.
pub use alloy_sol_types::{SolCall, SolError, SolEvent, SolInterface, SolValue};
#[cfg(feature = "provider")]
pub use event::{decode_log, decode_logs, log_matches, topic0_set};
pub use tron_primitives::{Address, Bytes, U256};
/// The `tron_sol!` macro — generates provider-bound, type-safe contract bindings.
///
/// Requires the `provider` feature.
pub use tron_sol_macro::tron_sol;

#[cfg(feature = "provider")]
mod error;
#[cfg(feature = "provider")]
pub use error::{ContractError, Result};

#[cfg(feature = "provider")]
mod provider;
#[cfg(feature = "provider")]
pub use provider::{ContractReadProvider, ContractWriteProvider, PendingContractTx};

#[cfg(feature = "provider")]
mod interface;
#[cfg(feature = "provider")]
pub use alloy_dyn_abi::DecodedEvent;
#[cfg(feature = "provider")]
pub use alloy_json_abi::JsonAbi;
#[cfg(feature = "provider")]
pub use interface::Interface;
#[cfg(feature = "provider")]
pub use tron_abi::{
    TronAbi, TronAbiConversionError, TronAbiEntry, TronAbiEntryType, TronAbiParam,
    TronAbiStateMutability,
};

#[cfg(feature = "provider")]
mod instance;
#[cfg(feature = "provider")]
pub use instance::{ContractExt, ContractInstance};

#[cfg(feature = "provider")]
mod call;
#[cfg(feature = "provider")]
pub use call::CallBuilder;

#[cfg(feature = "provider")]
mod sol_call;
#[cfg(feature = "provider")]
pub use sol_call::TronCallBuilder;

#[cfg(feature = "provider")]
mod event_filter;
#[cfg(feature = "provider")]
pub use event_filter::{EventWatcher, TronEventFilter};

/// Internal re-exports referenced by [`tron_sol!`]-generated code. Not a stable API.
#[cfg(feature = "provider")]
#[doc(hidden)]
pub mod __private {
    pub use alloy_primitives;
    pub use alloy_sol_types;
    pub use tron_primitives;

    pub use crate::{
        deploy::DeployBuilder,
        error::Result,
        event_filter::TronEventFilter,
        instance::ContractInstance,
        provider::{ContractReadProvider, ContractWriteProvider},
        sol_call::TronCallBuilder,
    };
}

#[cfg(feature = "provider")]
mod deploy;
#[cfg(feature = "provider")]
pub use deploy::DeployBuilder;
#[cfg(feature = "provider")]
pub use trc20::{Trc20Error, Trc20Ext, Trc20Instance};
#[cfg(feature = "provider")]
pub use trc721::{Trc721Error, Trc721Ext, Trc721Instance};
