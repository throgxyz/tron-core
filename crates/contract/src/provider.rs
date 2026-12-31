//! Transport-neutral provider traits for contract reads and writes.
//!
//! A contract instance only needs these methods. A network client implements
//! them elsewhere; nothing in this crate opens a connection.

use async_trait::async_trait;
use auto_impl::auto_impl;
use tron_primitives::{Address, TxId};
use tron_rpc_types::{
    ConstantCallResult, RawTransaction, TransactionInfo, TransactionRequest, TriggerSmartContract,
};

use crate::error::{ContractError, Result};

/// A broadcast contract transaction that can be polled until it is indexed.
///
/// The concrete handle is [`ContractWriteProvider::Pending`]. This trait is the
/// part every handle shares: waiting for the receipt.
#[async_trait]
pub trait PendingContractTx: Send {
    /// The broadcast transaction's ID. Save it before waiting if you need to
    /// resume polling after a timeout.
    fn tx_id(&self) -> TxId;

    /// Poll until the transaction is indexed and return its receipt.
    ///
    /// Returns the receipt for both successful and failed execution.
    /// A polling timeout is [`ContractError::ConfirmationTimeout`].
    async fn get_receipt(self) -> Result<TransactionInfo>;

    /// Poll and require successful on-chain execution.
    ///
    /// Failed execution returns [`ContractError::ExecutionFailed`] with the receipt.
    async fn get_successful_receipt(self) -> Result<TransactionInfo>
    where
        Self: Sized,
    {
        let info = self.get_receipt().await?;
        if !info.is_success() {
            return Err(ContractError::ExecutionFailed(Box::new(info)));
        }
        Ok(info)
    }
}

/// The read operations a contract call, energy estimate, or event query needs.
///
/// `Clone` is not a supertrait: that would cost object safety. Types that store
/// the provider, such as [`CallBuilder`](crate::CallBuilder), ask for it themselves.
#[async_trait]
#[auto_impl(&, Arc)]
pub trait ContractReadProvider: Send + Sync + 'static {
    /// The account used as `owner_address` on constant calls, if one is known.
    ///
    /// A signer-backed client returns the signer's address. A read-only client
    /// returns `None`, and the call builder then requires an explicit caller or
    /// falls back to the zero address.
    fn default_caller(&self) -> Option<Address> {
        None
    }

    /// Execute a constant contract call.
    async fn call_contract(&self, params: TriggerSmartContract) -> Result<ConstantCallResult>;

    /// Estimate the energy a contract call would consume.
    async fn estimate_contract_energy(&self, params: TriggerSmartContract) -> Result<i64>;

    /// Simulate a contract call and return the node's `energy_used`.
    async fn estimate_energy_via_constant_call(&self, params: TriggerSmartContract) -> Result<i64> {
        let result = self.call_contract(params).await?;
        if let Some(reason) = result.revert_reason {
            return Err(ContractError::local_usage_str(&format!(
                "the call reverts read-only, so its energy cannot be estimated: {reason}"
            )));
        }
        if result.energy_used < 0 {
            return Err(ContractError::from_transport(
                "negative energy_used in constant call",
            ));
        }
        Ok(result.energy_used)
    }

    /// Fetch one transaction's receipt, or `None` if it is not indexed yet.
    async fn transaction_info(&self, tx_id: TxId) -> Result<Option<TransactionInfo>>;

    /// Fetch every transaction receipt in a block.
    async fn transaction_infos_by_block(&self, block_num: i64) -> Result<Vec<TransactionInfo>>;

    /// Height of the latest block.
    ///
    /// Event watchers use this instead of fetching the whole block.
    async fn latest_block_number(&self) -> Result<i64>;
}

/// The write operations a contract call or deployment needs on top of reads.
///
/// [`Pending`](Self::Pending) is the client's own handle for the broadcast
/// transaction. Contract methods return that type rather than a concrete
/// pending-transaction struct from a provider crate.
#[async_trait]
#[auto_impl(&, Arc)]
pub trait ContractWriteProvider: ContractReadProvider {
    /// Handle returned once a transaction has been broadcast.
    type Pending: PendingContractTx;

    /// The attached signer's address, if this client can sign.
    ///
    /// Defaults to `None`. A client that holds a signer overrides it; writes
    /// without a signer or an explicit caller fail with [`ContractError::no_signer`].
    fn signer_address(&self) -> Option<Address> {
        None
    }

    /// Fill, sign, and broadcast `request`.
    async fn send_transaction(&self, request: TransactionRequest) -> Result<Self::Pending>;

    /// Build `request` into a signable transaction without broadcasting it.
    async fn build_transaction(&self, request: TransactionRequest) -> Result<RawTransaction>;
}

/// In-memory stand-in so contract tests can exercise builders without a client.
#[cfg(test)]
pub(crate) mod test_provider {
    use super::*;
    use tron_primitives::Bytes;

    /// Canned reads and an optional receipt for a broadcast transaction.
    #[derive(Clone, Debug)]
    pub(crate) struct TestProvider {
        /// ABI-encoded bytes `call_contract` returns.
        pub output: Bytes,
        /// Energy `estimate_contract_energy` returns.
        pub energy: i64,
        /// Revert message attached to the canned call, if any.
        pub revert_reason: Option<String>,
        /// Answer for [`ContractReadProvider::latest_block_number`].
        pub head: Result<i64, &'static str>,
        /// [`ContractReadProvider::default_caller`].
        pub caller: Option<Address>,
        /// [`ContractWriteProvider::signer_address`].
        pub signer: Option<Address>,
        /// Receipt to return from a pending write.
        pub pending_receipt: Option<TransactionInfo>,
    }

    impl Default for TestProvider {
        fn default() -> Self {
            Self {
                output: Bytes::new(),
                energy: 0,
                revert_reason: None,
                head: Ok(0),
                caller: None,
                signer: None,
                pending_receipt: None,
            }
        }
    }

    impl TestProvider {
        pub(crate) fn with_output(output: impl Into<Bytes>) -> Self {
            Self {
                output: output.into(),
                ..Self::default()
            }
        }

        pub(crate) fn with_energy(energy: i64) -> Self {
            Self {
                energy,
                ..Self::default()
            }
        }

        pub(crate) fn failing_head() -> Self {
            Self {
                head: Err("offline"),
                ..Self::default()
            }
        }
    }

    #[async_trait]
    impl ContractReadProvider for TestProvider {
        fn default_caller(&self) -> Option<Address> {
            self.caller
        }

        async fn call_contract(&self, _params: TriggerSmartContract) -> Result<ConstantCallResult> {
            Ok(ConstantCallResult {
                output: self.output.clone(),
                energy_used: self.energy,
                revert_reason: self.revert_reason.clone(),
            })
        }

        async fn estimate_contract_energy(&self, _params: TriggerSmartContract) -> Result<i64> {
            Ok(self.energy)
        }

        async fn transaction_info(&self, _tx_id: TxId) -> Result<Option<TransactionInfo>> {
            Ok(None)
        }

        async fn transaction_infos_by_block(&self, block_num: i64) -> Result<Vec<TransactionInfo>> {
            Ok(self
                .pending_receipt
                .iter()
                .filter(|info| info.block_number == block_num)
                .cloned()
                .collect())
        }

        async fn latest_block_number(&self) -> Result<i64> {
            self.head.map_err(ContractError::from_transport)
        }
    }

    pub(crate) struct TestPending(TransactionInfo);

    #[async_trait]
    impl PendingContractTx for TestPending {
        fn tx_id(&self) -> TxId {
            self.0.tx_id
        }

        async fn get_receipt(self) -> Result<TransactionInfo> {
            Ok(self.0)
        }
    }

    #[async_trait]
    impl ContractWriteProvider for TestProvider {
        type Pending = TestPending;

        fn signer_address(&self) -> Option<Address> {
            self.signer
        }

        async fn send_transaction(&self, _request: TransactionRequest) -> Result<Self::Pending> {
            self.pending_receipt
                .clone()
                .map(TestPending)
                .ok_or_else(|| ContractError::from_transport("test provider does not broadcast"))
        }

        async fn build_transaction(&self, _request: TransactionRequest) -> Result<RawTransaction> {
            Err(ContractError::from_transport(
                "test provider does not build transactions",
            ))
        }
    }
}
