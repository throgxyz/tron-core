//! Contract deployment builder.
//!
//! Mirrors the role of alloy's `ContractDeployer`: wraps a
//! [`CreateSmartContract`] request with a fluent builder API.
//!
//! ## Two deployment paths
//!
//! | Method | Returns | Use when |
//! |--------|---------|----------|
//! | [`send`](DeployBuilder::send) | `P::Pending` | you want the tx id or a custom poll loop |
//! | [`deploy`](DeployBuilder::deploy) | `Address` | you just need the deployed address |
//!
//! # Example
//!
//! ```no_run
//! use tron_contract::{ContractExt as _, PendingContractTx as _};
//!
//! # async fn run(
//! #     provider: impl tron_contract::ContractWriteProvider + Clone,
//! #     bytecode: tron_primitives::Bytes,
//! #     abi: tron_contract::JsonAbi,
//! # ) -> tron_contract::Result<()> {
//! // One-shot: broadcast + wait + return address
//! let address =
//!     provider.deploy(bytecode.clone()).abi(abi.clone()).name("MyToken").deploy().await?;
//!
//! // Or split into broadcast + poll separately:
//! let pending = provider.deploy(bytecode).abi(abi).send().await?;
//! let tx_id = pending.tx_id();
//! let info = pending.get_receipt().await?;
//! let contract_address = info.contract_address;
//! # Ok(()) }
//! ```

use alloy_json_abi::JsonAbi;
use tron_abi::TronAbi;
use tron_primitives::{Address, Bytes, Trx};
use tron_rpc_types::{ContractType, CreateSmartContract, RawTransaction, TransactionRequest};

use crate::{
    error::{ContractError, Result},
    provider::{ContractWriteProvider, PendingContractTx},
};

/// A builder for deploying a TRON smart contract.
///
/// Created by [`ContractExt::deploy`](crate::instance::ContractExt::deploy).
#[derive(Debug)]
pub struct DeployBuilder<P> {
    provider: P,
    bytecode: Bytes,
    abi: DeploymentAbi,
    call_value: Trx,
    fee_limit: Option<Trx>,
    consume_user_resource_percent: i64,
    origin_energy_limit: i64,
    name: String,
    owner: Option<Address>,
    permission_id: Option<i32>,
}

#[derive(Clone, Debug)]
enum DeploymentAbi {
    Json(JsonAbi),
    Tron(TronAbi),
}

impl<P: ContractWriteProvider + Clone> DeployBuilder<P> {
    /// Create a new deployment builder with the given bytecode.
    pub fn new(provider: P, bytecode: impl Into<Bytes>) -> Self {
        Self {
            provider,
            bytecode: bytecode.into(),
            abi: DeploymentAbi::Tron(TronAbi::new()),
            call_value: Trx::ZERO,
            fee_limit: None,
            consume_user_resource_percent: 100,
            origin_energy_limit: 10_000_000,
            name: String::new(),
            owner: None,
            permission_id: None,
        }
    }

    /// Override the deploying account (defaults to the provider's signer).
    #[inline]
    pub fn from(mut self, owner: Address) -> Self {
        self.owner = Some(owner);
        self
    }

    /// Set the transaction permission id.
    #[inline]
    pub fn permission_id(mut self, id: i32) -> Self {
        self.permission_id = Some(id);
        self
    }

    /// Attach the contract's Alloy JSON ABI.
    ///
    /// Conversion to TRON's native metadata model happens when the transaction
    /// is sent. Tuple parameters are stored as canonical selector types because
    /// TRON metadata cannot retain component names or `internalType` values.
    #[inline]
    pub fn abi(mut self, abi: JsonAbi) -> Self {
        self.abi = DeploymentAbi::Json(abi);
        self
    }

    /// Attach native TRON ABI metadata without converting through Alloy.
    #[inline]
    pub fn tron_abi(mut self, abi: TronAbi) -> Self {
        self.abi = DeploymentAbi::Tron(abi);
        self
    }

    /// Send TRX to the contract constructor (for payable constructors).
    #[inline]
    pub fn value(mut self, trx: Trx) -> Self {
        self.call_value = trx;
        self
    }

    /// Override the energy fee limit for this deployment.
    ///
    /// If not set, the provider applies its own default fee limit. Large
    /// contracts may require a higher limit.
    #[inline]
    pub fn fee_limit(mut self, limit: Trx) -> Self {
        self.fee_limit = Some(limit);
        self
    }

    /// Set a human-readable name stored on-chain with the contract.
    #[inline]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Percentage of energy paid by the *caller* (0–100; default: `100`).
    ///
    /// The remainder is charged to the contract origin. A value of `0` means
    /// the contract absorbs all energy costs.
    #[inline]
    pub fn consume_user_resource_percent(mut self, pct: i64) -> Self {
        self.consume_user_resource_percent = pct;
        self
    }

    /// Maximum energy the origin account pays per call (default: `10_000_000`).
    #[inline]
    pub fn origin_energy_limit(mut self, limit: i64) -> Self {
        self.origin_energy_limit = limit;
        self
    }

    /// Build, sign, broadcast, wait for confirmation, and return the deployed
    /// contract address.
    ///
    /// Returns [`ContractError::ExecutionFailed`] if the transaction failed and
    /// [`ContractError::ContractNotDeployed`] if a successful receipt has no
    /// contract address.
    ///
    /// For a lower-level path that gives you the pending-transaction handle,
    /// use [`send`](Self::send) instead.
    pub async fn deploy(self) -> Result<Address> {
        let pending = self.send().await?;
        let info = pending.get_successful_receipt().await?;
        info.contract_address
            .ok_or(ContractError::ContractNotDeployed)
    }

    /// Build, sign, and broadcast the deployment transaction.
    ///
    /// The returned pending transaction can be awaited with
    /// [`PendingContractTx::get_receipt`].
    /// The deployed contract address is [`TransactionInfo::contract_address`].
    ///
    /// [`TransactionInfo::contract_address`]: tron_rpc_types::TransactionInfo::contract_address
    pub async fn send(self) -> Result<P::Pending> {
        let request = self.to_request()?;
        self.provider.send_transaction(request).await
    }

    /// Build without signing or broadcasting.
    pub async fn build(self) -> Result<RawTransaction> {
        let request = self.to_request()?;
        self.provider.build_transaction(request).await
    }

    /// The request this builder describes, without contacting the node.
    pub fn into_request(self) -> Result<TransactionRequest> {
        self.to_request()
    }

    /// As [`into_request`](Self::into_request), but leaves the provider in place
    /// so `send` and `build` can still use it. Cloning the bytecode and ABI is a
    /// refcount bump and a small copy.
    fn to_request(&self) -> Result<TransactionRequest> {
        let owner = self
            .owner
            .or_else(|| self.provider.signer_address())
            .ok_or_else(ContractError::no_signer)?;

        let abi = match self.abi.clone() {
            DeploymentAbi::Json(abi) => TronAbi::try_from(abi)?,
            DeploymentAbi::Tron(abi) => abi,
        };

        let mut req = TransactionRequest {
            contract: Some(ContractType::CreateSmartContract(CreateSmartContract {
                owner_address: owner,
                bytecode: self.bytecode.clone(),
                abi,
                call_value: self.call_value,
                consume_user_resource_percent: self.consume_user_resource_percent,
                origin_energy_limit: self.origin_energy_limit,
                name: self.name.clone(),
            })),
            permission_id: self.permission_id,
            ..Default::default()
        };

        if let Some(limit) = self.fee_limit {
            req = req.with_fee_limit(limit);
        }

        Ok(req)
    }
}

#[cfg(test)]
mod tests {
    use tron_primitives::TxId;
    use tron_rpc_types::{ContractResult, ResourceReceipt, TransactionInfo, TxStatus};

    use super::*;
    use crate::provider::test_provider::TestProvider;

    fn deployment(receipt: TransactionInfo) -> DeployBuilder<TestProvider> {
        let provider = TestProvider {
            pending_receipt: Some(receipt),
            ..Default::default()
        };
        DeployBuilder::new(provider, Bytes::from_static(&[0x60, 0x00])).from(Address::ZERO)
    }

    fn receipt(result: ContractResult) -> TransactionInfo {
        TransactionInfo::new(
            TxId::from([7; 32]),
            10,
            0,
            TxStatus::Success,
            result,
            ResourceReceipt::default(),
        )
    }

    #[tokio::test]
    async fn reverted_deployment_is_an_error_even_when_the_receipt_has_an_address() {
        let mut receipt = receipt(ContractResult::Revert);
        receipt.contract_address = Some(Address::from_evm_bytes([9; 20]));

        let pending = deployment(receipt.clone()).send().await.unwrap();
        assert_eq!(pending.get_receipt().await.unwrap(), receipt);

        let err = deployment(receipt.clone()).deploy().await.unwrap_err();

        assert_eq!(err.tx_id(), Some(receipt.tx_id));
        assert!(matches!(err, ContractError::ExecutionFailed(info) if *info == receipt));
    }

    #[tokio::test]
    async fn deployment_only_returns_an_address_from_a_successful_receipt() {
        let mut receipt = receipt(ContractResult::Success);
        assert!(matches!(
            deployment(receipt.clone()).deploy().await,
            Err(ContractError::ContractNotDeployed)
        ));

        let address = Address::from_evm_bytes([9; 20]);
        receipt.contract_address = Some(address);
        let pending = deployment(receipt.clone()).send().await.unwrap();
        assert_eq!(pending.tx_id(), receipt.tx_id);
        assert_eq!(pending.get_receipt().await.unwrap(), receipt);
        assert_eq!(deployment(receipt).deploy().await.unwrap(), address);
    }
}
