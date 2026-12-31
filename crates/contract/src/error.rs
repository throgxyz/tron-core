//! Error types for contract interactions.

use std::fmt::Display;

use alloy_primitives::{B256, Selector};
use alloy_sol_types::{SolError, SolInterface};
use thiserror::Error;
use tron_primitives::{Bytes, TxId};
use tron_rpc_types::TransactionInfo;

/// The result type for contract operations.
pub type Result<T, E = ContractError> = core::result::Result<T, E>;

/// Errors returned by [`ContractInstance`](crate::instance::ContractInstance) and
/// token instance methods.
///
/// There is **no `NoSigner` variant**. A missing signer is
/// [`LocalUsage`](Self::LocalUsage), built with [`no_signer`](Self::no_signer),
/// so callers match one usage error instead of a parallel signer variant.
/// Transport failures are plain messages ([`from_transport`](Self::from_transport));
/// this crate does not depend on a provider error type.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ContractError {
    /// A node or transport failure, carried as a message.
    #[error("transport error: {0}")]
    Transport(String),

    /// The node did not acknowledge the broadcast. The transaction may still be included.
    #[error("transaction {tx_id} was broadcast but not acknowledged: {source}")]
    BroadcastUnconfirmed {
        /// Locally computed ID of the transaction that was sent.
        tx_id: TxId,
        /// Failure to obtain an acknowledgement.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },

    /// The call cannot be made because of how it was built.
    ///
    /// Missing signers and missing transactions land here.
    #[error("{0}")]
    LocalUsage(String),

    /// ABI encoding or decoding failed.
    #[error("ABI error: {0}")]
    Abi(#[from] alloy_dyn_abi::Error),
    /// TRON ABI metadata conversion failed.
    #[error(transparent)]
    AbiMetadata(#[from] tron_abi::TronAbiConversionError),
    /// The requested function name was not found in the ABI.
    #[error("unknown function: `{0}`")]
    UnknownFunction(String),
    /// The requested function selector was not found in the ABI.
    #[error("unknown function selector: {0}")]
    UnknownSelector(Selector),
    /// The contract returned no data — the address may not be a contract.
    #[error("contract call to `{0}` returned no data; the address might not be a contract")]
    ZeroData(String, #[source] alloy_dyn_abi::Error),
    /// The contract call reverted.  Contains the raw ABI-encoded revert data.
    ///
    /// Use [`as_decoded_error`] or [`as_decoded_interface_error`] to decode.
    ///
    /// [`as_decoded_error`]: ContractError::as_decoded_error
    /// [`as_decoded_interface_error`]: ContractError::as_decoded_interface_error
    #[error("contract call reverted")]
    Revert(Bytes),
    /// The contract reverted and the node supplied a diagnostic message.
    #[error("contract call reverted: {reason}")]
    RevertWithReason {
        /// Raw ABI-encoded revert data.
        data: Bytes,
        /// The diagnostic message supplied by the node.
        reason: String,
    },
    /// The requested event topic was not found in the ABI.
    #[error("unknown event topic: {0}")]
    UnknownEvent(B256),
    /// Contract was not deployed: the deployment transaction succeeded but
    /// `contract_address` was absent from the receipt.
    #[error("contract not deployed: deployment transaction did not produce a contract address")]
    ContractNotDeployed,

    /// Confirmation polling timed out before the transaction was indexed.
    ///
    /// [`last_error`](Self::ConfirmationTimeout::last_error) is the last failure
    /// seen while polling, when the client reported one.
    #[error("timed out waiting for confirmation of transaction {tx_id}{}", .last_error.as_ref().map(|e| format!(": {e}")).unwrap_or_default())]
    ConfirmationTimeout {
        /// ID of the transaction being polled.
        tx_id: TxId,
        /// The last failure seen while polling.
        last_error: Option<String>,
    },

    /// The transaction was confirmed on-chain but its execution did not succeed
    /// (reverted, ran out of energy, etc.). Carries the full receipt.
    #[error("transaction confirmed but execution failed: {:?}", .0.vm_status())]
    ExecutionFailed(Box<TransactionInfo>),
}

impl From<alloy_sol_types::Error> for ContractError {
    fn from(e: alloy_sol_types::Error) -> Self {
        Self::Abi(e.into())
    }
}

impl ContractError {
    /// The transaction ID for an uncertain broadcast, timeout, or failed execution.
    pub const fn tx_id(&self) -> Option<TxId> {
        match self {
            Self::BroadcastUnconfirmed { tx_id, .. } | Self::ConfirmationTimeout { tx_id, .. } => {
                Some(*tx_id)
            }
            Self::ExecutionFailed(receipt) => Some(receipt.tx_id),
            _ => None,
        }
    }

    /// A caller-misuse error from a message.
    #[cold]
    pub fn local_usage_str(err: &str) -> Self {
        Self::LocalUsage(err.to_string())
    }

    /// No signer is attached, and the call did not name an owner.
    #[cold]
    pub fn no_signer() -> Self {
        Self::local_usage_str("no signer attached to this provider")
    }

    /// A transport or node failure, reduced to `message`.
    ///
    /// Provider implementors use this to cross the crate boundary without this
    /// crate depending on their error type.
    #[cold]
    pub fn from_transport(message: impl Display) -> Self {
        Self::Transport(message.to_string())
    }

    /// Returns raw ABI-encoded data for [`Self::Revert`] and [`Self::RevertWithReason`].
    pub fn as_revert_data(&self) -> Option<&Bytes> {
        match self {
            Self::Revert(data) | Self::RevertWithReason { data, .. } => Some(data),
            _ => None,
        }
    }

    /// The diagnostic reason supplied by the node, if available.
    pub fn revert_reason(&self) -> Option<&str> {
        match self {
            Self::RevertWithReason { reason, .. } => Some(reason),
            _ => None,
        }
    }

    /// Attempt to ABI-decode the revert data into a specific [`SolError`] type.
    ///
    /// Returns `None` if the error is not a revert, or if decoding fails.
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use alloy_sol_types::sol;
    /// sol! { error InsufficientBalance(uint256 have, uint256 need); }
    ///
    /// # fn example(err: tron_contract::ContractError) {
    /// if let Some(e) = err.as_decoded_error::<InsufficientBalance>() {
    ///     println!("need {} but only have {}", e.need, e.have);
    /// }
    /// # }
    /// ```
    pub fn as_decoded_error<E: SolError>(&self) -> Option<E> {
        self.as_revert_data()
            .and_then(|data| E::abi_decode(data).ok())
    }

    /// Attempt to ABI-decode the revert data into one of the custom errors in a [`SolInterface`].
    ///
    /// Returns `None` if the error is not a revert, or if decoding fails.
    pub fn as_decoded_interface_error<I: SolInterface>(&self) -> Option<I> {
        self.as_revert_data()
            .and_then(|data| I::abi_decode(data).ok())
    }

    /// Build a [`ContractError`] from a failed output decode.
    ///
    /// Promotes empty output to [`ZeroData`] for a more helpful error message.
    ///
    /// [`ZeroData`]: ContractError::ZeroData
    pub(crate) fn decode_err(name: &str, data: &[u8], error: alloy_dyn_abi::Error) -> Self {
        if data.is_empty() {
            let short = name.split('(').next().unwrap_or(name);
            return Self::ZeroData(short.to_string(), error);
        }
        Self::Abi(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transaction_errors_retain_id() {
        use tron_rpc_types::{ContractResult, TxStatus};

        let tx_id = TxId::repeat_byte(42);
        let broadcast = ContractError::BroadcastUnconfirmed {
            tx_id,
            source: "offline".into(),
        };
        assert_eq!(broadcast.tx_id(), Some(tx_id));
        for last_error in [None, Some("offline".to_owned())] {
            let timeout = ContractError::ConfirmationTimeout { tx_id, last_error };
            assert_eq!(timeout.tx_id(), Some(tx_id));
            assert!(timeout.to_string().contains(&tx_id.to_string()));
        }
        let receipt = TransactionInfo::new(
            tx_id,
            1,
            2,
            TxStatus::Failed,
            ContractResult::Revert,
            Default::default(),
        );
        assert_eq!(
            ContractError::ExecutionFailed(Box::new(receipt)).tx_id(),
            Some(tx_id)
        );
        assert_eq!(ContractError::no_signer().tx_id(), None);
    }

    fn dummy_err() -> alloy_dyn_abi::Error {
        alloy_dyn_abi::Error::TypeMismatch {
            expected: "uint256".into(),
            actual: "bytes".into(),
        }
    }

    #[test]
    fn empty_data_yields_zero_data() {
        let err = ContractError::decode_err("balanceOf", &[], dummy_err());
        assert!(
            matches!(&err, ContractError::ZeroData(name, _) if name == "balanceOf"),
            "got {err:?}"
        );
    }

    #[test]
    fn full_signature_is_stripped_to_name() {
        let err = ContractError::decode_err("transfer(address,uint256)", &[], dummy_err());
        assert!(
            matches!(&err, ContractError::ZeroData(name, _) if name == "transfer"),
            "got {err:?}"
        );
    }

    #[test]
    fn non_empty_data_yields_abi_error() {
        let err = ContractError::decode_err("balanceOf", &[0xde, 0xad], dummy_err());
        assert!(matches!(err, ContractError::Abi(_)), "got {err:?}");
    }

    #[test]
    fn no_signer_is_local_usage() {
        let err = ContractError::no_signer();
        assert!(matches!(err, ContractError::LocalUsage(message) if message.contains("no signer")));
    }

    #[test]
    fn from_transport_keeps_the_message() {
        let err = ContractError::from_transport("offline");
        assert!(matches!(err, ContractError::Transport(message) if message == "offline"));
    }
}
