# tron-core workspace and usage

`tron-core` is a shared Rust workspace. Add the crates your application needs to `Cargo.toml`. For a local checkout, use a path dependency such as `tron-primitives = { path = "../tron-core/crates/primitives" }`.

```text
crates/
├── primitives/   Addresses, transaction IDs, amounts, signatures, and logs
├── abi/          TRON ABI metadata and Alloy JSON ABI conversion
├── rpc-types/    Accounts, blocks, transactions, receipts, and Protobuf conversions
├── signer/       Signing traits, local signing, wallets, and optional key storage
├── sol-macro/    Procedural macro for typed contract bindings
└── contract/     TRC-20, TRC-721, contract calls, deployment, and events
```

`rpc-types` uses `primitives` and `abi`. `signer` uses `primitives`. `contract` uses `primitives` and `sol-macro`, and adds `rpc-types` and `abi` with the `provider` feature. The `tronz` and `tronvia` SDKs handle network requests and implement the contract provider traits.

## 1. `tron-primitives`

`address` handles TRON Base58Check and binary addresses. `amount` represents TRX as integer sun. The `signature`, `message`, `resource`, and `log` modules provide signature types, TRON message hashing, resource types, and logs. See [src/lib.rs](../crates/primitives/src/lib.rs) for the public exports.

```rust
use tron_primitives::{Address, parse_trx};

let address = Address::from_base58("T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb").unwrap();
assert_eq!(address, Address::ZERO);
assert_eq!(parse_trx("1.25").unwrap().as_sun(), 1_250_000);
```

Use `U256` for raw TRC-20 amounts and the token's `decimals` to format them. Use `Trx` for native TRX.

## 2. `tron-abi`

`abi`, `item`, and `param` represent ABI entries and parameters. Enable `alloy` to convert Alloy's `JsonAbi` and `serde` to serialize the native ABI model. See [src/lib.rs](../crates/abi/src/lib.rs).

```rust
use tron_abi::{JsonAbi, TronAbi};

let abi: JsonAbi = serde_json::from_str("[]").unwrap();
let native = TronAbi::try_from(abi).unwrap();
assert_eq!(native.functions().count(), 0);
```

## 3. `tron-rpc-types`

`types` contains domain models for accounts, blocks, transactions, and receipts. `codec` handles protocol conversions, and `proto` exports generated TRON Protobuf types. See [src/lib.rs](../crates/rpc-types/src/lib.rs).

```rust
use tron_primitives::{Bytes, TxId};
use tron_rpc_types::{RawTransaction, ResponseError, TransactionRequest};

fn add_memo(raw_data_hex: &str, node_id: TxId) -> Result<TxId, ResponseError> {
    let mut raw = RawTransaction::from_raw_data_hex(raw_data_hex, node_id)?;
    let request = TransactionRequest::default().with_memo(Bytes::from_static(b"invoice"));
    raw.apply_request_fields(&request)?;
    let _ = (raw.expiration(), raw.timestamp());
    Ok(raw.tx_id())
}
```

`RawTransaction::decode` accepts an unsigned transaction envelope.
`RawTransaction::from_raw_data_hex` accepts the inner transaction bytes from an
HTTP response and checks the transaction ID. Sign the new ID after changing
any signed fields.

Use `Transaction::decode_with_tx_id` for a node lookup. It can include execution
results or omit signatures. Use `SignedTransaction::decode_with_tx_id` for an
envelope with at least one signature and no execution results.

`details()?.contracts` exposes the operation kind and owner. `decode_operation`
reads parameters for a TRX transfer, TRC-10 transfer, account creation, or smart
contract call. Public constructors let adapters build domain models. The
`test-utils` feature provides test fixtures.

For account lookup results, `active_balance()` distinguishes an unactivated
address (`None`) from an activated account with zero TRX (`Some(Trx::ZERO)`).
For receipts, `confirmation()` distinguishes inclusion from solidification.
`status()` reports the effective execution outcome, `reported_status()`
exposes the node's top-level status, and `vm_status()` gives the TVM result.
Energy and bandwidth getters read from the same `ResourceReceipt`.

## 4. `tron-signer`

`signer` defines async and sync signing traits, `local` implements local private-key signing, and `wallet` manages default and additional signers. Enable `mnemonic` for mnemonic-based key derivation, `keystore` for encrypted key files, or `tip712` for structured data signing. See [src/lib.rs](../crates/signer/src/lib.rs).

```rust
use tron_rpc_types::{RawTransaction, SignedTransaction};
use tron_signer::{LocalSigner, TronSignerSync};

fn sign(
    signer: &LocalSigner,
    raw: RawTransaction,
) -> Result<SignedTransaction, Box<dyn std::error::Error>> {
    let signature = signer.sign_hash_sync(&raw.tx_id())?;
    Ok(SignedTransaction::new(raw, vec![signature])?)
}
```

Before signing, the SDK should check that the recipient, amount, call parameters, and fee limit in the node-built transaction match the request. The network SDK broadcasts the signed transaction.

## 5. `tron-sol-macro`

The [procedural macro](../crates/sol-macro/src/lib.rs) turns a Solidity interface or ABI into typed inputs, outputs, and events. Import it through `tron_contract::tron_sol!`. Enable `tron-contract/provider` to generate callable bindings with `#[sol(rpc)]`.

```rust
use tron_contract::ContractReadProvider;
use tron_primitives::Address;

mod binding {
    tron_contract::tron_sol! {
        #[sol(rpc)]
        interface IToken {
            function balanceOf(address account) external view returns (uint256);
        }
    }
}

async fn read(provider: impl ContractReadProvider + Clone, contract: Address, account: Address)
    -> tron_contract::Result<tron_primitives::U256>
{
    binding::IToken::new(contract, provider).balanceOf(account).call().await
}
```

The macro resolves its runtime through `::tron_contract` by default. Use `#[tron_sol(runtime_crate = ::your_crate)]` when renaming the dependency or re-exporting the runtime.

## 6. `tron-contract`

`trc20` and `trc721` provide token bindings. `instance`, `call`, `deploy`, and `event_filter` provide contract instances, read and write calls, deployment, and event queries. Enable `provider` to use a network SDK's provider adapter. See [src/lib.rs](../crates/contract/src/lib.rs).

```rust
use tron_contract::{ContractReadProvider, Trc20Ext};
use tron_primitives::{Address, U256};

async fn balance(
    provider: impl ContractReadProvider + Clone,
    token: Address,
    account: Address,
) -> Result<U256, tron_contract::Trc20Error> {
    provider.trc20(token).balance_of(account).await
}
```

A state-changing `send().await?` returns a pending transaction. `PendingContractTx::get_receipt()` can return a failed receipt, while `get_successful_receipt()` requires successful execution. For payment, consolidation, or deployment, use the execution result at the confirmation level your application requires.

Set `.caller(address)` explicitly for a read-only call that depends on `msg.sender`. The standard signing clients supply the signer's address by default. A read-only client can fall back to the zero address. `EventWatcher::into_stream()` uses Tokio timers when waiting for new blocks.
