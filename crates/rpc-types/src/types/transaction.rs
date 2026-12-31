//! Transaction request / raw / signed types.

use std::time::Duration;

use tron_primitives::{Address, Bytes, RecoverableSignature, Trc10Amount, Trx, TxId};

use crate::{
    ResponseError,
    types::{
        BlockInfo,
        contract::{
            ContractKind, ContractType, CreateAccountContract, DelegateResourceContract,
            FreezeBalanceV2Contract, OwnerField, TransferAssetContract, TransferContract,
            TriggerSmartContract, UnDelegateResourceContract, UnfreezeBalanceV2Contract,
            WithdrawExpireUnfreezeContract,
        },
    },
};

/// Builder-stage transaction: all fields optional, filled progressively by
/// fillers before being finalized into a [`RawTransaction`].
#[derive(Clone, Debug, Default)]
pub struct TransactionRequest {
    /// The contract (operation) being performed.
    pub contract: Option<ContractType>,
    /// Caller-side smart contract Energy budget, expressed in sun.
    pub fee_limit: Option<Trx>,
    /// Optional memo / note (`raw.data`).
    pub memo: Option<Bytes>,
    /// Permission id for multisig (`Contract.Permission_id`).
    pub permission_id: Option<i32>,
    /// Last 2 bytes of the reference block number.
    pub ref_block_bytes: Option<[u8; 2]>,
    /// Bytes 8..16 of the reference block hash.
    pub ref_block_hash: Option<[u8; 8]>,
    /// Expiration timestamp (unix ms).
    pub expiration: Option<i64>,
    /// Creation timestamp (unix ms).
    pub timestamp: Option<i64>,
}

impl TransactionRequest {
    /// Whether the contained contract type requires a `fee_limit`.
    pub fn contract_needs_fee_limit(&self) -> bool {
        self.contract.as_ref().is_some_and(|c| c.needs_fee_limit())
    }

    /// Set the contract (operation) to perform.
    pub fn with_contract(mut self, contract: ContractType) -> Self {
        self.contract = Some(contract);
        self
    }

    /// Set the caller-side Energy budget for a smart contract transaction.
    pub fn with_fee_limit(mut self, fee_limit: Trx) -> Self {
        self.fee_limit = Some(fee_limit);
        self
    }

    /// Attach a memo / note.
    pub fn with_memo(mut self, memo: impl Into<Bytes>) -> Self {
        self.memo = Some(memo.into());
        self
    }

    /// Set the permission id for multisig transactions.
    pub fn with_permission_id(mut self, id: i32) -> Self {
        self.permission_id = Some(id);
        self
    }

    /// Fill TAPOS fields directly from a known block, bypassing `TaposFiller`.
    ///
    /// Use this when the caller already has a [`BlockInfo`] in hand — for
    /// example, an indexer that fetched the block to process it — so that no
    /// additional `get_now_block` network call is needed. `TaposFiller` will
    /// detect that the fields are already set and skip its own fetch.
    pub fn with_tapos(mut self, block: &BlockInfo, expiry: Duration) -> Self {
        self.ref_block_bytes = Some(block.ref_block_bytes());
        self.ref_block_hash = Some(block.ref_block_hash());
        self.timestamp = Some(block.timestamp);
        self.expiration = Some(block.timestamp + expiry.as_millis() as i64);
        self
    }
}

/// A transaction payload without signatures or recorded execution results.
///
/// The transaction ID is derived from the encoded protobuf payload. A
/// transaction builder is responsible for filling TAPOS and verifying that the
/// payload matches the requested operation before signing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawTransaction {
    /// Expiration timestamp (unix ms).
    expiration: i64,
    /// Creation timestamp (unix ms).
    timestamp: i64,
    /// `sha256(prost_encode(Transaction.raw))` — the exact bytes to sign.
    ///
    /// Private, and derived rather than assigned: see [`Self::from_node_encoded`].
    tx_id: TxId,
    /// Prost-encoded `Transaction` (no signatures yet). Used to build the
    /// broadcast message by appending signatures.
    raw_proto: Bytes,
}

impl RawTransaction {
    /// Construct from the encoded `Transaction` a node built.
    ///
    /// Computes the transaction ID from the encoded payload and checks
    /// `claimed_tx_id` when supplied. Pass an empty slice for a response
    /// without an ID. The transport builder checks that the payload's
    /// operation matches the request.
    #[doc(hidden)]
    pub fn from_node_encoded(
        encoded: impl Into<Bytes>,
        claimed_tx_id: &[u8],
    ) -> Result<Self, ResponseError> {
        Self::decode_unsigned(encoded.into(), claimed_tx_id)
    }

    /// Decodes a protobuf transaction with no signatures or execution results.
    ///
    /// The raw data must round-trip exactly to preserve its transaction id.
    pub fn decode(encoded: impl Into<Bytes>) -> Result<Self, ResponseError> {
        Self::decode_unsigned(encoded.into(), &[])
    }

    /// Decode a node's unsigned `raw_data_hex` and verify its claimed transaction id.
    ///
    /// Accepts an optional `0x` prefix. The encoded data must contain a contract
    /// and round-trip byte for byte so the same bytes can be signed and broadcast.
    pub fn from_raw_data_hex(
        raw_data_hex: &str,
        claimed_tx_id: TxId,
    ) -> Result<Self, ResponseError> {
        let hex = raw_data_hex.strip_prefix("0x").unwrap_or(raw_data_hex);
        let data = hex::decode(hex)
            .map_err(|error| ResponseError::Malformed(format!("invalid raw_data_hex: {error}")))?;
        let encoded = encode_envelope(&data, crate::proto::Transaction::default());
        Self::decode_unsigned(encoded, claimed_tx_id.as_slice())
    }

    fn decode_unsigned(encoded: Bytes, claimed_tx_id: &[u8]) -> Result<Self, ResponseError> {
        let transaction = Transaction::from_node_encoded(encoded, claimed_tx_id)?;
        if !transaction.signatures.is_empty() {
            return Err(ResponseError::Malformed(
                "raw transaction carries signatures; use SignedTransaction::decode".into(),
            ));
        }
        transaction.signable_payload()
    }

    /// The transaction id — `sha256` of the encoded `Transaction.raw`.
    pub fn tx_id(&self) -> TxId {
        self.tx_id
    }

    /// Expiration encoded in the transaction, in Unix milliseconds.
    pub const fn expiration(&self) -> i64 {
        self.expiration
    }

    /// Creation time encoded in the transaction, in Unix milliseconds.
    pub const fn timestamp(&self) -> i64 {
        self.timestamp
    }

    /// An unsigned payload has no recorded execution results.
    pub const fn has_execution_results(&self) -> bool {
        false
    }

    /// Returns the protobuf transaction envelope without signatures.
    pub fn encoded(&self) -> &[u8] {
        self.raw_proto.as_ref()
    }

    /// Return the exact inner protobuf bytes hashed to obtain the transaction id.
    pub fn raw_data_bytes(&self) -> Result<&[u8], ResponseError> {
        extract_raw_data(self.encoded())
    }

    /// Estimate bandwidth with the given number of signatures to be broadcast.
    ///
    /// Recorded execution results are excluded from the wire size.
    pub fn estimate_bandwidth(&self, signature_count: u64) -> Result<u64, ResponseError> {
        estimate_payload_bandwidth(self.raw_data_bytes()?, signature_count)
    }

    /// Decodes the transaction contents.
    pub fn details(&self) -> Result<TransactionDetails, ResponseError> {
        decode_details(self.raw_data_bytes()?)
    }

    fn to_proto_with_signatures(
        &self,
        signatures: &[RecoverableSignature],
    ) -> Result<crate::proto::Transaction, ResponseError> {
        use prost::Message as _;

        let mut tx = crate::proto::Transaction::decode(self.encoded())?;
        tx.signature.extend(
            signatures
                .iter()
                .map(|signature| signature.to_bytes().to_vec().into()),
        );
        Ok(tx)
    }

    /// Apply fee, memo, permission, and optional TAPOS overrides from a filled
    /// [`TransactionRequest`] to this raw transaction, and re-derive its id.
    ///
    /// When any field is set, the `Transaction.raw` proto bytes are decoded,
    /// modified, and re-encoded; the `tx_id` (`sha256` of the new raw bytes) is
    /// recomputed so that the signature covers the updated payload.
    ///
    /// The transport builder must verify the operation before applying these
    /// overrides. Sign the new transaction ID after applying them.
    pub fn apply_request_fields(
        &mut self,
        request: &TransactionRequest,
    ) -> Result<(), ResponseError> {
        use prost::Message as _;
        use sha2::{Digest, Sha256};

        if request.fee_limit.is_none()
            && request.memo.is_none()
            && request.permission_id.is_none()
            && request.ref_block_bytes.is_none()
            && request.ref_block_hash.is_none()
            && request.timestamp.is_none()
            && request.expiration.is_none()
        {
            return Ok(());
        }

        let mut tx = crate::proto::Transaction::decode(self.raw_proto.as_ref())?;

        if let Some(ref mut raw_data) = tx.raw_data {
            if let Some(value) = request.fee_limit {
                raw_data.fee_limit = value.as_sun();
            }
            if let Some(memo) = &request.memo {
                raw_data.data = memo.clone().into();
            }
            if let Some(pid) = request.permission_id {
                let contract = raw_data.contract.first_mut().ok_or_else(|| {
                    ResponseError::Malformed(
                        "node returned a transaction with no contract to set permission_id on"
                            .into(),
                    )
                })?;
                contract.permission_id = pid;
            }
            if let Some(bytes) = request.ref_block_bytes {
                raw_data.ref_block_bytes = bytes.to_vec();
            }
            if let Some(hash) = request.ref_block_hash {
                raw_data.ref_block_hash = hash.to_vec();
            }
            if let Some(value) = request.timestamp {
                raw_data.timestamp = value;
            }
            if let Some(value) = request.expiration {
                raw_data.expiration = value;
            }

            self.timestamp = raw_data.timestamp;
            self.expiration = raw_data.expiration;

            let new_tx_id_bytes: [u8; 32] = Sha256::digest(raw_data.encode_to_vec()).into();
            self.tx_id = TxId::from(new_tx_id_bytes);
        } else {
            return Err(ResponseError::Malformed(
                "missing raw_data in Transaction".into(),
            ));
        }

        self.raw_proto = tx.encode_to_vec().into();
        Ok(())
    }
}

// Keep the original raw_data bytes intact when assembling an envelope from
// an HTTP response. Re-encoding them through Prost can drop unknown fields.
fn encode_envelope(raw_data: &[u8], envelope: crate::proto::Transaction) -> Bytes {
    use prost::Message as _;

    debug_assert!(envelope.raw_data.is_none());
    let mut encoded = Vec::new();
    encoded.push(0x0a); // Transaction.raw_data, field 1 (length-delimited).
    prost::encode_length_delimiter(raw_data.len(), &mut encoded)
        .expect("a Vec can hold the protobuf length delimiter");
    encoded.extend_from_slice(raw_data);
    envelope
        .encode(&mut encoded)
        .expect("a Vec can hold the transaction envelope");
    encoded.into()
}

fn estimate_payload_bandwidth(raw_data: &[u8], signature_count: u64) -> Result<u64, ResponseError> {
    bandwidth_size(raw_data_field_size(raw_data.len()), signature_count)
        .ok_or_else(|| ResponseError::Malformed("bandwidth estimate overflows u64".into()))
}

fn decode_details(encoded: &[u8]) -> Result<TransactionDetails, ResponseError> {
    use prost::Message as _;

    let raw_data = crate::proto::transaction::Raw::decode(encoded)?;
    let contracts = raw_data
        .contract
        .into_iter()
        .map(contract_details)
        .collect::<Result<Vec<_>, ResponseError>>()?;

    Ok(TransactionDetails {
        fee_limit: Trx::from_sun_unchecked(raw_data.fee_limit),
        memo: Bytes::from(raw_data.data),
        contracts,
    })
}

fn extract_raw_data(encoded: &[u8]) -> Result<&[u8], ResponseError> {
    let mut cursor = 0;
    let mut raw_data = None;
    while cursor < encoded.len() {
        let key = read_varint(encoded, &mut cursor)?;
        let field = key >> 3;
        let wire = key & 7;
        match wire {
            0 => {
                read_varint(encoded, &mut cursor)?;
            }
            1 => skip(encoded, &mut cursor, 8)?,
            2 => {
                let len = usize::try_from(read_varint(encoded, &mut cursor)?)
                    .map_err(|_| ResponseError::Malformed("protobuf field is too large".into()))?;
                let start = cursor;
                skip(encoded, &mut cursor, len)?;
                if field == 1 {
                    if raw_data.is_some() {
                        return Err(ResponseError::Malformed(
                            "transaction has repeated raw_data fields".into(),
                        ));
                    }
                    raw_data = Some(&encoded[start..cursor]);
                }
            }
            5 => skip(encoded, &mut cursor, 4)?,
            _ => {
                return Err(ResponseError::Malformed(format!(
                    "unsupported protobuf wire type {wire}"
                )));
            }
        }
    }
    raw_data.ok_or_else(|| ResponseError::Malformed("transaction has no raw_data".into()))
}

fn read_varint(encoded: &[u8], cursor: &mut usize) -> Result<u64, ResponseError> {
    let mut value = 0u64;
    for shift in (0..70).step_by(7) {
        let byte = *encoded
            .get(*cursor)
            .ok_or_else(|| ResponseError::Malformed("truncated protobuf varint".into()))?;
        *cursor += 1;
        if shift == 63 && byte > 1 {
            return Err(ResponseError::Malformed(
                "protobuf varint overflows u64".into(),
            ));
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(ResponseError::Malformed(
        "protobuf varint is too long".into(),
    ))
}

fn skip(encoded: &[u8], cursor: &mut usize, len: usize) -> Result<(), ResponseError> {
    let end = cursor
        .checked_add(len)
        .filter(|end| *end <= encoded.len())
        .ok_or_else(|| ResponseError::Malformed("truncated protobuf field".into()))?;
    *cursor = end;
    Ok(())
}

/// Decoded transaction contents.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TransactionDetails {
    /// Maximum fee paid by the sender.
    pub fee_limit: Trx,
    /// The memo (`raw_data.data`), empty if there is none.
    pub memo: Bytes,
    /// The operations carried by the transaction.
    pub contracts: Vec<TransactionContractDetails>,
}

/// One operation within a [`TransactionDetails`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TransactionContractDetails {
    /// Which native contract this is.
    pub kind: ContractKind,
    /// The account the operation acts for, if known.
    pub owner: Option<Address>,
    parameter: Option<Bytes>,
}

impl TransactionContractDetails {
    /// Decode the typed parameters of a TRX transfer, TRC-10 transfer, account
    /// creation, smart contract call, Stake 2.0 freeze, unfreeze, delegation,
    /// undelegation or expired withdrawal. Other operations return `Ok(None)`.
    /// A locked delegation with the default duration retains `Some(0)`.
    ///
    /// A missing or malformed payload for a supported operation returns an error.
    pub fn decode_operation(&self) -> Result<Option<ContractType>, ResponseError> {
        use crate::proto;
        use prost::Message as _;

        if !matches!(
            self.kind,
            ContractKind::Transfer
                | ContractKind::TransferAsset
                | ContractKind::CreateAccount
                | ContractKind::TriggerSmartContract
                | ContractKind::FreezeBalanceV2
                | ContractKind::UnfreezeBalanceV2
                | ContractKind::DelegateResource
                | ContractKind::UnDelegateResource
                | ContractKind::WithdrawExpireUnfreeze
        ) {
            return Ok(None);
        }

        let parameter = self
            .parameter
            .as_ref()
            .map(AsRef::<[u8]>::as_ref)
            .ok_or_else(|| ResponseError::Malformed("missing contract parameter".into()))?;
        let owner_address = self
            .owner
            .ok_or_else(|| ResponseError::Malformed("missing contract owner address".into()))?;
        let address = |value: &[u8]| {
            Address::from_slice(value)
                .map_err(|error| ResponseError::Malformed(format!("bad contract address: {error}")))
        };
        let amount = |sun| {
            Trx::from_sun(sun)
                .map_err(|error| ResponseError::Malformed(format!("bad contract amount: {error}")))
        };

        let resource = |code| {
            tron_primitives::ResourceCode::from_i32(code)
                .ok_or_else(|| ResponseError::Malformed(format!("unknown resource code: {code}")))
        };

        let operation = match self.kind {
            ContractKind::Transfer => {
                let value = proto::TransferContract::decode(parameter)?;
                ContractType::Transfer(TransferContract {
                    owner_address,
                    to_address: address(&value.to_address)?,
                    amount: amount(value.amount)?,
                })
            }
            ContractKind::TransferAsset => {
                let value = proto::TransferAssetContract::decode(parameter)?;
                ContractType::TransferAsset(TransferAssetContract {
                    owner_address,
                    to_address: address(&value.to_address)?,
                    token_id: String::from_utf8(value.asset_name).map_err(|error| {
                        ResponseError::Malformed(format!("bad TRC-10 token id: {error}"))
                    })?,
                    amount: value.amount,
                })
            }
            ContractKind::CreateAccount => {
                let value = proto::AccountCreateContract::decode(parameter)?;
                ContractType::CreateAccount(CreateAccountContract {
                    owner_address,
                    account_address: address(&value.account_address)?,
                })
            }
            ContractKind::TriggerSmartContract => {
                let value = proto::TriggerSmartContract::decode(parameter)?;
                ContractType::TriggerSmartContract(TriggerSmartContract {
                    owner_address,
                    contract_address: address(&value.contract_address)?,
                    data: value.data.into(),
                    call_value: amount(value.call_value)?,
                    call_token_value: Trc10Amount::from_raw(value.call_token_value).map_err(
                        |error| {
                            ResponseError::Malformed(format!("bad TRC-10 call amount: {error}"))
                        },
                    )?,
                    token_id: value.token_id,
                })
            }
            ContractKind::FreezeBalanceV2 => {
                let value = proto::FreezeBalanceV2Contract::decode(parameter)?;
                ContractType::FreezeBalanceV2(FreezeBalanceV2Contract {
                    owner_address,
                    frozen_balance: amount(value.frozen_balance)?,
                    resource: resource(value.resource)?,
                })
            }
            ContractKind::UnfreezeBalanceV2 => {
                let value = proto::UnfreezeBalanceV2Contract::decode(parameter)?;
                ContractType::UnfreezeBalanceV2(UnfreezeBalanceV2Contract {
                    owner_address,
                    unfreeze_balance: amount(value.unfreeze_balance)?,
                    resource: resource(value.resource)?,
                })
            }
            ContractKind::DelegateResource => {
                let value = proto::DelegateResourceContract::decode(parameter)?;
                if value.lock_period < 0 || (!value.lock && value.lock_period != 0) {
                    return Err(ResponseError::Malformed(
                        "invalid delegation lock period".into(),
                    ));
                }
                ContractType::DelegateResource(DelegateResourceContract {
                    owner_address,
                    balance: amount(value.balance)?,
                    resource: resource(value.resource)?,
                    receiver_address: address(&value.receiver_address)?,
                    lock_period: value.lock.then_some(value.lock_period),
                })
            }
            ContractKind::UnDelegateResource => {
                let value = proto::UnDelegateResourceContract::decode(parameter)?;
                ContractType::UnDelegateResource(UnDelegateResourceContract {
                    owner_address,
                    balance: amount(value.balance)?,
                    resource: resource(value.resource)?,
                    receiver_address: address(&value.receiver_address)?,
                })
            }
            ContractKind::WithdrawExpireUnfreeze => {
                proto::WithdrawExpireUnfreezeContract::decode(parameter)?;
                ContractType::WithdrawExpireUnfreeze(WithdrawExpireUnfreezeContract {
                    owner_address,
                })
            }
            _ => unreachable!("operation kind was checked above"),
        };
        Ok(Some(operation))
    }
}

/// A transaction with at least one signature and no recorded execution results.
///
/// Signatures must cover the transaction id. The node checks account authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedTransaction {
    raw: RawTransaction,
    signatures: Vec<RecoverableSignature>,
}

impl SignedTransaction {
    /// Attach signatures to an unsigned transaction payload.
    ///
    /// Every signature must have been generated over `raw.tx_id()`. Signature
    /// permissions are checked by the node for the transaction's account.
    pub fn new(
        raw: RawTransaction,
        signatures: Vec<RecoverableSignature>,
    ) -> Result<Self, ResponseError> {
        let signed = Self { raw, signatures };
        signed.validate_for_broadcast()?;
        Ok(signed)
    }

    /// Check that at least one signature is attached.
    /// Account authorization is evaluated by the node.
    pub fn validate_for_broadcast(&self) -> Result<(), ResponseError> {
        if self.signatures.is_empty() {
            return Err(ResponseError::Malformed(
                "a signed transaction requires a signature".into(),
            ));
        }
        Ok(())
    }

    /// The ID of the payload covered by the signatures.
    pub fn tx_id(&self) -> TxId {
        self.raw.tx_id()
    }

    /// Borrow the signed payload.
    pub const fn raw(&self) -> &RawTransaction {
        &self.raw
    }

    /// Take the payload and discard its signatures before editing it.
    pub fn into_raw(self) -> RawTransaction {
        self.raw
    }

    /// The signatures attached to this payload.
    pub fn signatures(&self) -> &[RecoverableSignature] {
        &self.signatures
    }

    /// Append a multisig signature generated over [`Self::tx_id`].
    pub fn push_signature(&mut self, signature: RecoverableSignature) {
        self.signatures.push(signature);
    }

    /// Decodes a signed protobuf transaction.
    pub fn decode(encoded: impl Into<Bytes>) -> Result<Self, ResponseError> {
        Self::decode_checked(encoded.into(), &[])
    }

    /// Decode a signed protobuf transaction and verify the expected transaction id.
    pub fn decode_with_tx_id(
        encoded: impl Into<Bytes>,
        expected_tx_id: TxId,
    ) -> Result<Self, ResponseError> {
        Self::decode_checked(encoded.into(), expected_tx_id.as_slice())
    }

    fn decode_checked(encoded: Bytes, claimed_tx_id: &[u8]) -> Result<Self, ResponseError> {
        Transaction::from_node_encoded(encoded, claimed_tx_id)?.try_into()
    }

    /// Builds the protobuf transaction.
    #[doc(hidden)]
    pub fn to_proto(&self) -> Result<crate::proto::Transaction, ResponseError> {
        self.raw.to_proto_with_signatures(&self.signatures)
    }

    /// Encodes the complete protobuf transaction.
    pub fn encode(&self) -> Result<Bytes, ResponseError> {
        use prost::Message as _;

        Ok(self.to_proto()?.encode_to_vec().into())
    }

    /// Estimate bandwidth, excluding recorded execution results.
    pub fn estimate_bandwidth(&self) -> u64 {
        self.raw
            .estimate_bandwidth(self.signatures.len() as u64)
            .expect("a decoded transaction and its signatures fit in the bandwidth estimate")
    }

    /// Returns the encoded length, including signatures.
    pub fn encoded_len(&self) -> u64 {
        self.raw.raw_proto.len() as u64 + self.signatures.len() as u64 * 67
    }

    /// Returns the encoded length, including signatures.
    #[deprecated(since = "0.6.0", note = "use `encoded_len`")]
    pub fn byte_size(&self) -> u64 {
        self.encoded_len()
    }
}

/// A transaction as returned by a node, including any signatures and execution results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    encoded: Bytes,
    tx_id: TxId,
    expiration: i64,
    timestamp: i64,
    has_execution_results: bool,
    signatures: Vec<RecoverableSignature>,
}

impl Transaction {
    /// Decode a node's protobuf transaction, retaining its original bytes.
    pub fn decode(encoded: impl Into<Bytes>) -> Result<Self, ResponseError> {
        Self::from_node_encoded(encoded, &[])
    }

    /// Decode a protobuf transaction and verify the expected transaction id.
    pub fn decode_with_tx_id(
        encoded: impl Into<Bytes>,
        expected_tx_id: TxId,
    ) -> Result<Self, ResponseError> {
        Self::from_node_encoded(encoded, expected_tx_id.as_slice())
    }

    pub(crate) fn from_node_encoded(
        encoded: impl Into<Bytes>,
        claimed_tx_id: &[u8],
    ) -> Result<Self, ResponseError> {
        use prost::Message as _;
        use sha2::{Digest, Sha256};

        let encoded = encoded.into();
        let raw_data_bytes = extract_raw_data(&encoded)?;
        let proto = crate::proto::Transaction::decode(encoded.as_ref())?;
        let raw_data = proto
            .raw_data
            .ok_or_else(|| ResponseError::Malformed("transaction has no raw_data".into()))?;
        if raw_data.contract.is_empty() {
            return Err(ResponseError::Malformed(
                "transaction has no contract".into(),
            ));
        }
        let tx_id_bytes: [u8; 32] = Sha256::digest(raw_data_bytes).into();
        if !claimed_tx_id.is_empty() && claimed_tx_id != tx_id_bytes {
            return Err(ResponseError::Malformed(
                "node txid does not match the transaction it returned".into(),
            ));
        }
        let signatures = proto
            .signature
            .iter()
            .map(|signature| {
                RecoverableSignature::from_bytes(signature).map_err(|e| {
                    ResponseError::Malformed(format!("bad transaction signature: {e}"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            encoded,
            tx_id: TxId::from(tx_id_bytes),
            expiration: raw_data.expiration,
            timestamp: raw_data.timestamp,
            has_execution_results: !proto.ret.is_empty(),
            signatures,
        })
    }

    pub(crate) fn from_raw_data(
        raw_data: &[u8],
        signatures: Vec<prost::bytes::Bytes>,
        results: Vec<crate::proto::transaction::Result>,
        expected_tx_id: TxId,
    ) -> Result<Self, ResponseError> {
        let envelope = crate::proto::Transaction {
            raw_data: None,
            signature: signatures,
            ret: results,
        };
        Self::decode_with_tx_id(encode_envelope(raw_data, envelope), expected_tx_id)
    }

    fn signable_payload(&self) -> Result<RawTransaction, ResponseError> {
        use prost::Message as _;

        if self.has_execution_results {
            return Err(ResponseError::Malformed(
                "cannot use an executed transaction with recorded execution results as a signable payload".into(),
            ));
        }
        let raw_data_bytes = self.raw_data_bytes()?;
        if crate::proto::transaction::Raw::decode(raw_data_bytes)?.encode_to_vec() != raw_data_bytes
        {
            return Err(ResponseError::Malformed(
                "raw_data contains fields or encoding this build cannot preserve".into(),
            ));
        }
        Ok(RawTransaction {
            expiration: self.expiration,
            timestamp: self.timestamp,
            tx_id: self.tx_id,
            raw_proto: encode_envelope(raw_data_bytes, crate::proto::Transaction::default()),
        })
    }

    /// The transaction id, derived from the encoded transaction payload.
    pub fn tx_id(&self) -> TxId {
        self.tx_id
    }

    /// Expiration encoded in the transaction, in Unix milliseconds.
    pub const fn expiration(&self) -> i64 {
        self.expiration
    }

    /// Creation time encoded in the transaction, in Unix milliseconds.
    pub const fn timestamp(&self) -> i64 {
        self.timestamp
    }

    /// Signatures returned by the node.
    pub fn signatures(&self) -> &[RecoverableSignature] {
        &self.signatures
    }

    /// Whether the node reported execution results in the transaction envelope.
    pub const fn has_execution_results(&self) -> bool {
        self.has_execution_results
    }

    /// The exact inner protobuf bytes hashed to obtain the transaction id.
    pub fn raw_data_bytes(&self) -> Result<&[u8], ResponseError> {
        extract_raw_data(&self.encoded)
    }

    /// Decode the transaction contents understood by this version.
    pub fn details(&self) -> Result<TransactionDetails, ResponseError> {
        decode_details(self.raw_data_bytes()?)
    }

    /// Estimate bandwidth with the reported signatures, excluding execution results.
    pub fn estimate_bandwidth(&self) -> u64 {
        estimate_payload_bandwidth(
            self.raw_data_bytes()
                .expect("a decoded transaction has raw_data"),
            self.signatures.len() as u64,
        )
        .expect("a decoded transaction and its signatures fit in the bandwidth estimate")
    }

    /// Return the encoded envelope, retaining fields this version does not understand.
    pub fn encode(&self) -> Result<Bytes, ResponseError> {
        Ok(self.encoded.clone())
    }
}

impl TryFrom<Transaction> for SignedTransaction {
    type Error = ResponseError;

    fn try_from(transaction: Transaction) -> Result<Self, Self::Error> {
        Self::new(transaction.signable_payload()?, transaction.signatures)
    }
}

#[derive(Clone, PartialEq, prost::Message)]
struct OwnerAtField1 {
    #[prost(bytes = "vec", tag = "1")]
    owner_address: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct OwnerAtField2 {
    #[prost(bytes = "vec", tag = "2")]
    owner_address: Vec<u8>,
}

fn contract_details(
    contract: crate::proto::transaction::Contract,
) -> Result<TransactionContractDetails, ResponseError> {
    use prost::Message as _;

    let kind = ContractKind::from(contract.r#type);

    let owner_bytes = match (kind.owner_field(), contract.parameter.as_ref()) {
        (Some(OwnerField::First), Some(any)) => {
            OwnerAtField1::decode(any.value.as_ref())?.owner_address
        }
        (Some(OwnerField::Second), Some(any)) => {
            OwnerAtField2::decode(any.value.as_ref())?.owner_address
        }
        _ => Vec::new(),
    };

    let owner =
        if owner_bytes.is_empty() {
            None
        } else {
            Some(Address::from_slice(&owner_bytes).map_err(|e| {
                ResponseError::Malformed(format!("bad contract owner address: {e}"))
            })?)
        };

    Ok(TransactionContractDetails {
        kind,
        owner,
        parameter: contract.parameter.map(|parameter| parameter.value.into()),
    })
}

/// Estimate the bandwidth for a transaction using the node's `raw_data_hex`.
///
/// Supply the number of 65-byte signatures that will be broadcast. The result
/// includes protobuf field framing and the execution-result reservation.
pub fn estimate_bandwidth_from_raw_data_hex(
    raw_data_hex: &str,
    signature_count: u64,
) -> Result<u64, ResponseError> {
    let hex = raw_data_hex.strip_prefix("0x").unwrap_or(raw_data_hex);
    if hex.is_empty() || !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(ResponseError::Malformed("invalid raw_data_hex".into()));
    }

    bandwidth_size(raw_data_field_size(hex.len() / 2), signature_count)
        .ok_or_else(|| ResponseError::Malformed("bandwidth estimate overflows u64".into()))
}

fn raw_data_field_size(raw_len: usize) -> u64 {
    (raw_len + 1 + prost::length_delimiter_len(raw_len)) as u64
}

fn bandwidth_size(raw_field_size: u64, signature_count: u64) -> Option<u64> {
    raw_field_size
        .checked_add(signature_count.checked_mul(67)?)?
        .checked_add(MAX_RESULT_SIZE_IN_TX)
}

/// Bytes reserved by java-tron for transaction results.
pub const MAX_RESULT_SIZE_IN_TX: u64 = 64;

#[cfg(test)]
mod tests {
    use prost::Message as _;
    use sha2::Digest as _;

    use super::*;

    const RAW_DATA_A: &str = concat!(
        "0a02688722088ceac61f2c0e6dc84080e8a0fdfa335a65080112610a2d747970652e676f6f676c65617069732e",
        "636f6d2f70726f746f636f6c2e5472616e73666572436f6e747261637412300a15419105de9072d7b0d461661d",
        "f9a1053e1079ede9a512154146d1e5d0c14d65bda777fa406a8c9f0fad17fe7f180170e9a59dfdfa33",
    );
    const SIGNATURE_A: &str = concat!(
        "f6cdd999bbe3a05d0476f302bb149c9473644fd62067493cd560dffa475efbc7068805e4cb52dd5e240ac4eee8",
        "41839f065ce5b10e8bfbf83e1f9176a374b73101",
    );

    const RAW_DATA_B: &str = concat!(
        "0a02688722088ceac61f2c0e6dc840a4faa0fdfa335a68080112640a2d747970652e676f6f676c65617069732e",
        "636f6d2f70726f746f636f6c2e5472616e73666572436f6e747261637412330a1541a346f2bd7d43a5d90b7c57",
        "a18196be96b2840e611215414f8ba145a47f917234be64dcdbf86f956479a1b41897b5d13f70b0ed99fdfa3390",
        "01c0c39307",
    );
    const SIGNATURE_B: &str = concat!(
        "62239f5743155e244df3bf6d3a41cfcc9c373b95dc9a6278fc49ab29210bdbfd7ed52743ecd41f7ca919145f1d",
        "2fc9ee41416c2889345600af7bdf32857f174100",
    );

    fn signed(raw_data: &str, signature: &str) -> SignedTransaction {
        let raw_data =
            crate::proto::transaction::Raw::decode(hex::decode(raw_data).unwrap().as_slice())
                .unwrap();
        let encoded = crate::proto::Transaction {
            raw_data: Some(raw_data),
            ..Default::default()
        }
        .encode_to_vec();

        SignedTransaction {
            raw: RawTransaction::from_node_encoded(encoded, &[]).unwrap(),
            signatures: vec![
                RecoverableSignature::from_bytes(&hex::decode(signature).unwrap()).unwrap(),
            ],
        }
    }

    #[test]
    fn bandwidth_charged_is_the_wire_size_plus_the_result_allowance() {
        for (raw_data, signature, charged) in [
            (RAW_DATA_A, SIGNATURE_A, 265),
            (RAW_DATA_B, SIGNATURE_B, 274),
        ] {
            let tx = signed(raw_data, signature);

            assert_eq!(tx.estimate_bandwidth(), charged);
            assert_eq!(
                estimate_bandwidth_from_raw_data_hex(raw_data, 1).unwrap(),
                charged
            );
        }
    }

    #[test]
    fn every_signature_costs_the_same_number_of_bytes() {
        let mut tx = signed(RAW_DATA_A, SIGNATURE_A);
        let one = tx.encoded_len();
        let id = tx.tx_id();
        let signature = tx.signatures()[0];
        tx.push_signature(signature);
        assert_eq!(tx.tx_id(), id);
        assert_eq!(tx.signatures(), &[signature, signature]);

        assert_eq!(tx.encoded_len() - one, 67);
    }

    #[test]
    fn bandwidth_from_hex_handles_varint_boundaries_and_multisig() {
        assert_eq!(
            estimate_bandwidth_from_raw_data_hex(&"ab".repeat(127), 0).unwrap(),
            193
        );
        assert_eq!(
            estimate_bandwidth_from_raw_data_hex(&"ab".repeat(128), 2).unwrap(),
            329
        );
        assert!(estimate_bandwidth_from_raw_data_hex("xyz", 1).is_err());
        assert!(estimate_bandwidth_from_raw_data_hex("ab", u64::MAX).is_err());
    }

    fn node_tx(expiration: i64, timestamp: i64) -> Vec<u8> {
        crate::proto::Transaction {
            raw_data: Some(crate::proto::transaction::Raw {
                expiration,
                timestamp,
                contract: vec![crate::proto::transaction::Contract::default()],
                ..Default::default()
            }),
            ..Default::default()
        }
        .encode_to_vec()
    }

    #[test]
    fn the_id_is_computed_from_the_bytes_that_will_be_broadcast() {
        let raw = RawTransaction::from_node_encoded(node_tx(9, 8), &[]).unwrap();

        let raw_data = crate::proto::Transaction::decode(raw.raw_proto.as_ref())
            .unwrap()
            .raw_data
            .unwrap();
        let expected: [u8; 32] = sha2::Sha256::digest(raw_data.encode_to_vec()).into();

        assert_eq!(raw.tx_id().as_slice(), expected);
        assert_eq!((raw.expiration, raw.timestamp), (9, 8));
    }

    #[test]
    fn decoding_a_transaction_reproduces_the_id_the_chain_knows_it_by() {
        let raw_data =
            crate::proto::transaction::Raw::decode(hex::decode(RAW_DATA_A).unwrap().as_slice())
                .unwrap();
        let encoded = crate::proto::Transaction {
            raw_data: Some(raw_data),
            ..Default::default()
        }
        .encode_to_vec();

        let tx = RawTransaction::decode(encoded).unwrap();

        assert_eq!(
            hex::encode(tx.tx_id().as_slice()),
            "478b4dd129d8e03af095b3967bd8d09b9be89dbddc0332f74a66f134a993b343"
        );
    }

    #[test]
    fn the_signing_constructor_requires_at_least_one_signature() {
        let tx = signed(RAW_DATA_A, SIGNATURE_A);
        assert!(SignedTransaction::new(tx.raw().clone(), Vec::new()).is_err());
    }

    #[test]
    fn only_query_decode_accepts_a_missing_signature() {
        let encoded = node_tx(9, 8);
        let transaction = Transaction::decode(encoded.clone()).unwrap();
        let id = transaction.tx_id();
        assert!(transaction.signatures().is_empty());
        assert!(SignedTransaction::decode_with_tx_id(encoded, id).is_err());
        assert!(SignedTransaction::try_from(transaction).is_err());
    }

    #[test]
    fn raw_decode_rejects_signatures_but_signed_decode_separates_them() {
        let mut proto_tx = crate::proto::Transaction::decode(node_tx(9, 8).as_slice()).unwrap();
        let mut signature = vec![1u8; 65];
        signature[64] = 0;
        proto_tx.signature.push(signature.into());
        let encoded = proto_tx.encode_to_vec();

        assert!(matches!(
            RawTransaction::decode(encoded.clone()),
            Err(ResponseError::Malformed(message)) if message.contains("signatures")
        ));

        let transaction = Transaction::decode(encoded.clone()).unwrap();
        let signed = SignedTransaction::decode_with_tx_id(encoded, transaction.tx_id()).unwrap();
        assert_eq!(SignedTransaction::try_from(transaction).unwrap(), signed);
        assert_eq!(signed.signatures.len(), 1);
        let raw_proto = crate::proto::Transaction::decode(signed.raw.encoded()).unwrap();
        assert!(raw_proto.signature.is_empty());
        let complete =
            crate::proto::Transaction::decode(signed.encode().unwrap().as_ref()).unwrap();
        assert_eq!(complete.signature.len(), 1);
    }

    #[test]
    fn only_query_decode_preserves_execution_results() {
        let mut proto_tx = crate::proto::Transaction::decode(node_tx(9, 8).as_slice()).unwrap();
        proto_tx
            .ret
            .push(crate::proto::transaction::Result::default());
        let encoded = proto_tx.encode_to_vec();

        assert!(matches!(
            RawTransaction::decode(encoded.clone()),
            Err(ResponseError::Malformed(message)) if message.contains("execution results")
        ));

        assert!(SignedTransaction::decode(encoded.clone()).is_err());
        let transaction = Transaction::decode(encoded).unwrap();
        assert!(transaction.has_execution_results());
        let complete =
            crate::proto::Transaction::decode(transaction.encode().unwrap().as_ref()).unwrap();
        assert_eq!(complete.ret.len(), 1);
        assert!(SignedTransaction::try_from(transaction).is_err());
    }

    #[test]
    fn signed_decode_rejects_one_bad_signature_instead_of_dropping_it() {
        let mut proto_tx = crate::proto::Transaction::decode(node_tx(9, 8).as_slice()).unwrap();
        proto_tx.signature.push(vec![1u8; 64].into());

        assert!(matches!(
            SignedTransaction::decode(proto_tx.encode_to_vec()),
            Err(ResponseError::Malformed(message)) if message.contains("signature")
        ));
    }

    #[test]
    fn query_preserves_unknown_raw_fields_but_signing_rejects_them() {
        let raw = crate::proto::transaction::Raw {
            contract: vec![crate::proto::transaction::Contract::default()],
            ..Default::default()
        };
        let mut raw_bytes = raw.encode_to_vec();
        raw_bytes.extend_from_slice(&[0xa0, 0x06, 0x01]); // unknown field 100 = 1
        assert!(raw_bytes.len() < 128);
        let mut encoded = vec![0x0a, raw_bytes.len() as u8];
        encoded.extend_from_slice(&raw_bytes);

        let transaction = Transaction::decode(encoded.clone()).unwrap();
        assert_eq!(transaction.raw_data_bytes().unwrap(), raw_bytes);
        assert_eq!(transaction.encode().unwrap().as_ref(), encoded);
        assert_eq!(transaction.details().unwrap().contracts.len(), 1);
        assert!(Transaction::decode_with_tx_id(encoded.clone(), TxId::ZERO).is_err());
        assert!(matches!(
            SignedTransaction::try_from(transaction),
            Err(ResponseError::Malformed(message)) if message.contains("cannot preserve")
        ));
        assert!(matches!(
            RawTransaction::decode(encoded),
            Err(ResponseError::Malformed(message)) if message.contains("cannot preserve")
        ));
    }

    #[test]
    fn the_bytes_of_an_inner_raw_data_are_not_a_transaction() {
        assert!(RawTransaction::decode(hex::decode(RAW_DATA_A).unwrap()).is_err());
    }

    #[test]
    fn a_transaction_with_no_contract_is_not_something_a_caller_can_have_meant() {
        let encoded = crate::proto::Transaction {
            raw_data: Some(crate::proto::transaction::Raw {
                expiration: 9,
                timestamp: 8,
                ..Default::default()
            }),
            ..Default::default()
        }
        .encode_to_vec();

        let err = RawTransaction::decode(encoded.clone()).unwrap_err();
        assert!(matches!(err, ResponseError::Malformed(ref m) if m.contains("no contract")));

        assert!(RawTransaction::from_node_encoded(encoded.clone(), &[]).is_err());
        assert!(Transaction::decode(encoded).is_err());
    }

    fn details_of(contract: crate::proto::transaction::Contract) -> TransactionDetails {
        let encoded = crate::proto::Transaction {
            raw_data: Some(crate::proto::transaction::Raw {
                fee_limit: 150_000_000,
                data: b"memo".to_vec().into(),
                contract: vec![contract],
                ..Default::default()
            }),
            ..Default::default()
        }
        .encode_to_vec();

        RawTransaction::from_node_encoded(encoded, &[])
            .unwrap()
            .details()
            .unwrap()
    }

    fn parameter(message: &impl prost::Message) -> crate::proto::transaction::Contract {
        crate::proto::transaction::Contract {
            parameter: Some(prost_types::Any {
                type_url: String::new(),
                value: message.encode_to_vec(),
            }),
            ..Default::default()
        }
    }

    fn decode_native(
        kind: ContractKind,
        message: &impl prost::Message,
    ) -> Result<Option<ContractType>, ResponseError> {
        details_of(crate::proto::transaction::Contract {
            r#type: kind.id(),
            ..parameter(message)
        })
        .contracts[0]
            .decode_operation()
    }

    #[test]
    fn stake_operations_preserve_owner_resource_and_principal() {
        use crate::proto;
        use tron_primitives::ResourceCode;

        let owner = Address::from_evm_bytes([1; 20]);
        let receiver = Address::from_evm_bytes([2; 20]);
        let bytes = owner.as_bytes().to_vec();
        let freeze = proto::FreezeBalanceV2Contract {
            owner_address: bytes.clone(),
            frozen_balance: 123,
            resource: 1,
        };
        let Some(ContractType::FreezeBalanceV2(op)) =
            decode_native(ContractKind::FreezeBalanceV2, &freeze).unwrap()
        else {
            panic!("expected freeze")
        };
        assert_eq!(op.owner_address, owner);
        assert_eq!(op.frozen_balance.as_sun(), 123);
        assert_eq!(op.resource, ResourceCode::Energy);

        let unfreeze = proto::UnfreezeBalanceV2Contract {
            owner_address: bytes.clone(),
            unfreeze_balance: 456,
            resource: 0,
        };
        let Some(ContractType::UnfreezeBalanceV2(op)) =
            decode_native(ContractKind::UnfreezeBalanceV2, &unfreeze).unwrap()
        else {
            panic!("expected unfreeze")
        };
        assert_eq!(op.owner_address, owner);
        assert_eq!(op.unfreeze_balance.as_sun(), 456);
        assert_eq!(op.resource, ResourceCode::Bandwidth);

        let reclaim = proto::UnDelegateResourceContract {
            owner_address: bytes.clone(),
            receiver_address: receiver.as_bytes().to_vec(),
            balance: 789,
            resource: 1,
        };
        let Some(ContractType::UnDelegateResource(op)) =
            decode_native(ContractKind::UnDelegateResource, &reclaim).unwrap()
        else {
            panic!("expected undelegation")
        };
        assert_eq!(op.owner_address, owner);
        assert_eq!(op.receiver_address, receiver);
        assert_eq!(op.balance.as_sun(), 789);
        assert_eq!(op.resource, ResourceCode::Energy);

        let withdraw = proto::WithdrawExpireUnfreezeContract {
            owner_address: bytes.clone(),
        };
        let Some(ContractType::WithdrawExpireUnfreeze(op)) =
            decode_native(ContractKind::WithdrawExpireUnfreeze, &withdraw).unwrap()
        else {
            panic!("expected withdrawal")
        };
        assert_eq!(op.owner_address, owner);
        let cancel = proto::CancelAllUnfreezeV2Contract {
            owner_address: bytes,
        };
        assert!(
            decode_native(ContractKind::CancelAllUnfreezeV2, &cancel)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn delegation_distinguishes_default_lock_and_rejects_lossy_parameters() {
        use crate::proto::DelegateResourceContract as Wire;
        let owner = Address::from_evm_bytes([1; 20]);
        let receiver = Address::from_evm_bytes([2; 20]);
        let wire = Wire {
            owner_address: owner.as_bytes().to_vec(),
            receiver_address: receiver.as_bytes().to_vec(),
            balance: 500,
            resource: 1,
            lock: false,
            lock_period: 0,
        };
        for period in [None, Some(0), Some(14)] {
            let message = Wire {
                lock: period.is_some(),
                lock_period: period.unwrap_or_default(),
                ..wire.clone()
            };
            let Some(ContractType::DelegateResource(op)) =
                decode_native(ContractKind::DelegateResource, &message).unwrap()
            else {
                panic!("expected delegation")
            };
            assert_eq!(op.owner_address, owner);
            assert_eq!(op.receiver_address, receiver);
            assert_eq!(op.resource, tron_primitives::ResourceCode::Energy);
            assert_eq!(op.balance.as_sun(), 500);
            assert_eq!(op.lock_period, period);
        }
        for invalid in [
            Wire {
                balance: -1,
                ..wire.clone()
            },
            Wire {
                resource: 99,
                ..wire.clone()
            },
            Wire {
                receiver_address: vec![1],
                ..wire.clone()
            },
            Wire {
                lock: true,
                lock_period: -1,
                ..wire.clone()
            },
            Wire {
                lock_period: 14,
                ..wire
            },
        ] {
            assert!(matches!(
                decode_native(ContractKind::DelegateResource, &invalid),
                Err(ResponseError::Malformed(_))
            ));
        }
    }

    #[test]
    fn details_read_the_kind_owner_fee_limit_and_memo_of_a_transfer() {
        let owner = crate::proto::TransferContract {
            owner_address: hex::decode("419105de9072d7b0d461661df9a1053e1079ede9a5").unwrap(),
            to_address: hex::decode("4146d1e5d0c14d65bda777fa406a8c9f0fad17fe7f").unwrap(),
            amount: 1,
        };
        let contract = crate::proto::transaction::Contract {
            r#type: 1,
            ..parameter(&owner)
        };

        let details = details_of(contract);

        assert_eq!(details.fee_limit, Trx::from_sun_unchecked(150_000_000));
        assert_eq!(details.memo.as_ref(), b"memo");
        let [only] = details.contracts.as_slice() else {
            panic!("expected one contract")
        };
        assert_eq!(only.kind, ContractKind::Transfer);
        assert_eq!(
            only.owner.map(|a| a.to_hex()),
            Some("419105de9072d7b0d461661df9a1053e1079ede9a5".to_string())
        );
    }

    #[test]
    fn a_trc10_transfers_asset_name_is_not_mistaken_for_its_owner() {
        let asset_name = hex::decode("41ffffffffffffffffffffffffffffffffffffffff").unwrap();
        let owner_hex = "419105de9072d7b0d461661df9a1053e1079ede9a5";
        let transfer = crate::proto::TransferAssetContract {
            asset_name,
            owner_address: hex::decode(owner_hex).unwrap(),
            to_address: hex::decode("4146d1e5d0c14d65bda777fa406a8c9f0fad17fe7f").unwrap(),
            amount: 1,
        };
        let contract = crate::proto::transaction::Contract {
            r#type: 2,
            ..parameter(&transfer)
        };

        let details = details_of(contract);

        let [only] = details.contracts.as_slice() else {
            panic!("expected one contract")
        };
        assert_eq!(only.kind, ContractKind::TransferAsset);
        assert_eq!(only.owner.map(|a| a.to_hex()), Some(owner_hex.to_string()));
    }

    #[test]
    fn a_contract_type_this_build_does_not_know_still_decodes() {
        let contract = crate::proto::transaction::Contract {
            r#type: 4242,
            ..parameter(&crate::proto::TransferContract::default())
        };

        let details = details_of(contract);

        let [only] = details.contracts.as_slice() else {
            panic!("expected one contract")
        };
        assert_eq!(only.kind, ContractKind::Unknown(4242));
        assert_eq!(only.owner, None, "where the owner sits is not knowable");
        assert_eq!(only.kind.to_string(), "Unknown(4242)");
    }

    #[test]
    fn a_node_claiming_an_id_it_did_not_build_is_rejected() {
        let err = RawTransaction::from_node_encoded(node_tx(9, 8), &[7u8; 32]).unwrap_err();
        assert!(matches!(err, ResponseError::Malformed(ref m) if m.contains("txid")));
    }

    #[test]
    fn a_matching_claimed_id_is_accepted() {
        let raw = RawTransaction::from_node_encoded(node_tx(9, 8), &[]).unwrap();
        let again =
            RawTransaction::from_node_encoded(node_tx(9, 8), raw.tx_id().as_slice()).unwrap();
        assert_eq!(raw.tx_id(), again.tx_id());
    }

    #[test]
    fn a_transaction_without_raw_data_has_nothing_to_sign() {
        let empty = crate::proto::Transaction::default().encode_to_vec();
        let err = RawTransaction::from_node_encoded(empty, &[]).unwrap_err();
        assert!(matches!(err, ResponseError::Malformed(ref m) if m.contains("raw_data")));
    }

    #[test]
    fn applies_explicit_tapos_fields_to_node_built_transaction() {
        let transfer =
            crate::proto::transaction::Raw::decode(hex::decode(RAW_DATA_A).unwrap().as_slice())
                .unwrap();
        let tx = crate::proto::Transaction {
            raw_data: Some(crate::proto::transaction::Raw {
                timestamp: 1,
                expiration: 2,
                contract: transfer.contract,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut raw = RawTransaction::from_node_encoded(tx.encode_to_vec(), &[]).unwrap();

        let request = TransactionRequest {
            memo: Some(Bytes::from_static(b"memo")),
            ref_block_bytes: Some([0xaa, 0xbb]),
            ref_block_hash: Some([1, 2, 3, 4, 5, 6, 7, 8]),
            timestamp: Some(10),
            expiration: Some(20),
            ..Default::default()
        };
        raw.apply_request_fields(&request).unwrap();

        let decoded = crate::proto::Transaction::decode(raw.raw_proto.as_ref()).unwrap();
        let data = decoded.raw_data.unwrap();
        assert_eq!(data.ref_block_bytes, vec![0xaa, 0xbb]);
        assert_eq!(data.ref_block_hash, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(data.data.as_ref(), b"memo");
        assert_eq!(data.timestamp, 10);
        assert_eq!(data.expiration, 20);
        assert_eq!(raw.timestamp(), 10);
        assert_eq!(raw.expiration(), 20);
        let checked =
            RawTransaction::from_node_encoded(raw.encoded().to_vec(), raw.tx_id().as_slice())
                .unwrap();
        assert_eq!(checked, raw);

        let raw_data_hex = hex::encode(raw.raw_data_bytes().unwrap());
        assert_eq!(
            RawTransaction::from_raw_data_hex(&raw_data_hex, raw.tx_id()).unwrap(),
            raw
        );
        assert!(RawTransaction::from_raw_data_hex(&raw_data_hex, TxId::ZERO).is_err());
    }
}
