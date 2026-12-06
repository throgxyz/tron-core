//! Transaction receipt / log types.

use tron_primitives::{Address, Bytes, Log, Trx, TxId};

/// Execution receipt for a transaction included in a block.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TransactionInfo {
    /// Transaction id.
    pub tx_id: TxId,
    /// Block the transaction was included in.
    pub block_number: i64,
    /// Block timestamp (unix ms).
    pub block_timestamp: i64,
    reported_status: TxStatus,
    vm_status: ContractResult,
    confirmation: ReceiptConfirmation,
    /// Total TRX the chain charged for the transaction.
    pub fee: Trx,
    /// Energy and bandwidth usage and fees from the receipt.
    pub receipt: ResourceReceipt,
    /// Raw return or revert data from the wire receipt's `contractResult` array.
    pub return_data: Vec<Bytes>,
    /// Deployed contract address (populated for deploy transactions).
    pub contract_address: Option<Address>,
    /// Emitted event logs.
    pub logs: Vec<Log>,
    /// Calls made by the contract while it ran.
    pub internal_transactions: Vec<InternalTransaction>,
    /// Revert reason, if the contract reverted.
    pub revert_reason: Option<String>,
}

impl TransactionInfo {
    /// Constructs an included receipt with a zero total fee.
    /// Use [`Self::new_with_fee`] when the node reported a total fee.
    pub fn new(
        tx_id: TxId,
        block_number: i64,
        block_timestamp: i64,
        status: TxStatus,
        contract_result: ContractResult,
        receipt: ResourceReceipt,
    ) -> Self {
        Self::new_with_fee(
            tx_id,
            block_number,
            block_timestamp,
            status,
            contract_result,
            Trx::ZERO,
            receipt,
        )
    }

    /// Constructs an included receipt with the total fee reported by the node.
    /// Use [`Self::with_confirmation`] when a provider queried solidified state.
    pub fn new_with_fee(
        tx_id: TxId,
        block_number: i64,
        block_timestamp: i64,
        status: TxStatus,
        contract_result: ContractResult,
        fee: Trx,
        receipt: ResourceReceipt,
    ) -> Self {
        Self {
            tx_id,
            block_number,
            block_timestamp,
            reported_status: status,
            vm_status: contract_result,
            confirmation: ReceiptConfirmation::Included,
            fee,
            receipt,
            return_data: Vec::new(),
            contract_address: None,
            logs: Vec::new(),
            internal_transactions: Vec::new(),
            revert_reason: None,
        }
    }

    /// Confirmation level established by the query that supplied this receipt.
    pub const fn confirmation(&self) -> ReceiptConfirmation {
        self.confirmation
    }

    /// Set the confirmation level established by the provider.
    pub const fn with_confirmation(mut self, confirmation: ReceiptConfirmation) -> Self {
        self.confirmation = confirmation;
        self
    }

    /// The transaction status reported in the node response.
    pub const fn reported_status(&self) -> TxStatus {
        self.reported_status
    }

    /// The effective execution status. A failing TVM result also fails execution.
    pub const fn status(&self) -> TxStatus {
        if self.vm_status.is_failure() {
            TxStatus::Failed
        } else {
            self.reported_status
        }
    }

    /// Returns the TVM execution status reported by the node.
    pub const fn vm_status(&self) -> ContractResult {
        self.vm_status
    }

    /// Total energy consumed.
    pub const fn energy_usage_total(&self) -> i64 {
        self.receipt.energy_usage_total
    }

    /// Energy fee charged by burning TRX.
    pub const fn energy_fee(&self) -> Trx {
        self.receipt.energy_fee
    }

    /// Bandwidth consumed.
    pub const fn net_usage(&self) -> i64 {
        self.receipt.net_usage
    }

    /// Bandwidth fee charged by burning TRX.
    pub const fn net_fee(&self) -> Trx {
        self.receipt.net_fee
    }

    /// Returns whether the transaction executed successfully, including system contracts
    /// whose TVM execution status is [`ContractResult::Default`].
    pub fn is_success(&self) -> bool {
        matches!(self.status(), TxStatus::Success)
    }
}

/// What the receipt's query establishes about block confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReceiptConfirmation {
    /// The block is included. The query did not establish solidification.
    Included,
    /// The receipt was read from the solidified chain.
    Solidified,
}

/// Top-level transaction status.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum TxStatus {
    /// The transaction succeeded.
    Success,
    /// The transaction failed.
    Failed,
}

/// Detailed contract execution result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum ContractResult {
    /// Default / not applicable.
    Default,
    /// Executed successfully.
    Success,
    /// Reverted.
    Revert,
    /// Jumped to a bytecode location that is not a valid destination.
    BadJumpDestination,
    /// The VM ran out of memory.
    OutOfMemory,
    /// A precompiled-contract call failed.
    PrecompiledContract,
    /// The VM stack had too few items.
    StackTooSmall,
    /// The VM stack grew beyond its limit.
    StackTooLarge,
    /// The VM encountered an illegal opcode or operation.
    IllegalOperation,
    /// The VM stack overflowed.
    StackOverflow,
    /// Ran out of energy.
    OutOfEnergy,
    /// Execution exceeded its time limit.
    OutOfTime,
    /// The java-tron VM thread overflowed its JVM stack.
    JvmStackOverflow,
    /// java-tron reported an unspecified VM failure.
    UnknownFailure,
    /// A value transfer performed by the contract failed.
    TransferFailed,
    /// Deployed bytecode was invalid.
    InvalidCode,
    /// A result code introduced by a newer node, conservatively treated as a failure.
    Other(i32),
}

impl ContractResult {
    /// Converts a TRON VM result code, preserving unknown codes.
    pub const fn from_code(code: i32) -> Self {
        match code {
            0 => Self::Default,
            1 => Self::Success,
            2 => Self::Revert,
            3 => Self::BadJumpDestination,
            4 => Self::OutOfMemory,
            5 => Self::PrecompiledContract,
            6 => Self::StackTooSmall,
            7 => Self::StackTooLarge,
            8 => Self::IllegalOperation,
            9 => Self::StackOverflow,
            10 => Self::OutOfEnergy,
            11 => Self::OutOfTime,
            12 => Self::JvmStackOverflow,
            13 => Self::UnknownFailure,
            14 => Self::TransferFailed,
            15 => Self::InvalidCode,
            other => Self::Other(other),
        }
    }

    /// Whether contract execution completed successfully.
    pub const fn is_success(self) -> bool {
        matches!(self, Self::Success)
    }

    /// Returns whether this is a failure, including unknown future codes.
    pub const fn is_failure(self) -> bool {
        !matches!(self, Self::Default | Self::Success)
    }

    /// Whether execution explicitly reverted.
    pub const fn is_revert(self) -> bool {
        matches!(self, Self::Revert)
    }
}

/// Resource usage for a transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResourceReceipt {
    /// Energy paid for from the caller's staked resource.
    pub energy_usage: i64,
    /// Energy paid for by burning TRX.
    pub energy_fee: Trx,
    /// Energy supplied by the contract origin.
    pub origin_energy_usage: i64,
    /// Total energy used.
    pub energy_usage_total: i64,
    /// Bandwidth used.
    pub net_usage: i64,
    /// Bandwidth paid for by burning TRX.
    pub net_fee: Trx,
    /// Energy charged on top as a penalty.
    pub energy_penalty_total: i64,
}

/// A call a contract made while executing, as the chain recorded it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct InternalTransaction {
    /// Identifies this internal call. The root one is the transaction's own id.
    pub hash: TxId,
    /// Who made the call.
    pub caller_address: Option<Address>,
    /// Who it called.
    pub transfer_to_address: Option<Address>,
    /// Value moved by the call, one entry per asset.
    pub call_values: Vec<CallValue>,
    /// What kind of call it was, as java-tron labelled it (`call`, `create`, ...).
    pub note: String,
    /// Whether the call was rolled back.
    pub rejected: bool,
    /// Extra information the node attached, if any.
    pub extra: String,
}

impl InternalTransaction {
    /// Constructs a call record identified by its hash.
    pub const fn new(hash: TxId) -> Self {
        Self {
            hash,
            caller_address: None,
            transfer_to_address: None,
            call_values: Vec::new(),
            note: String::new(),
            rejected: false,
            extra: String::new(),
        }
    }
}

/// Value moved by an internal call.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CallValue {
    /// The amount moved, in the asset's own base unit.
    pub amount: i64,
    /// The TRC10 asset moved, or empty for TRX.
    pub token_id: String,
}

impl CallValue {
    /// Constructs a value in base units. Use an empty token ID for TRX.
    pub fn new(amount: i64, token_id: String) -> Self {
        Self { amount, token_id }
    }
}
