# Migrating tronvia and tronz to tron-core 0.7

Upgrade the six shared crates together wherever used. Keep Rust 1.91.1 or later.
For local testing, place `tron-core`, `tronvia` and `tronz` in sibling directories.
Use both a path to the corresponding crate and `version = "0.7.0"` in each
SDK manifest. Keep existing feature flags and package aliases. Check for
duplicate SDK types with `cargo tree -d`.

## Key and signature APIs

- `Address::from_public_key`, `LocalSigner::{from_signing_key,signing_key}`,
  `From<SigningKey>`, `RecoverableSignature::{from_signature,split}`, signature
  tuple conversions and ECDSA error payloads now use k256 0.14 and ecdsa 0.17.
  Prefer `tron_signer::k256` at public boundaries. A 0.13 key cannot be passed
  directly. For an existing byte input, use the checked `LocalSigner::from_slice`.
- `sign_prehash_recoverable` returns the signature and recovery ID directly.
  Keep transaction signatures at 65 bytes with v = 0/1. Use legacy 27/28
  only where required. Uncompressed public points use `to_sec1_point(false)`.
- Align coins-bip32 and coins-bip39 with 0.17.2, including wordlists, derivation
  paths, error types and the signer re-export. Random generation now uses rand
  0.10 CryptoRng in `random_with`, `build_random_with` and `keystore::encrypt`.
  The returned mnemonic string and exported key bytes remain caller-owned secrets.
  `MnemonicBuilder` redacts the phrase and password in debug output.
  `write_to` creates a new file and fails if the path already exists.
  On Unix the file is created with permissions no broader than `0600`.
- **Wallet recovery**. coins-bip39 0.17.2 normalizes passphrases to Unicode NFKD.
  Version 0.13.3 used the supplied bytes. For example, precomposed é now matches
  e followed by U+0301. Before switching an existing wallet, compare its derived
  address offline with a previously recorded address at the same path. If they
  differ, stop and retain the original wallet and recovery material. Do not
  overwrite the keystore or assume the old account has no balance.

## Native operation decoding

`TransactionContractDetails::decode_operation` now returns `Ok(Some(...))`
for `FreezeBalanceV2`, `UnfreezeBalanceV2`, `DelegateResource`,
`UnDelegateResource` and `WithdrawExpireUnfreeze`. Previously these returned
`Ok(None)`. Check the operation variant before estimating fees. A malformed
payload for these kinds now returns an error. For delegation, `None` means
unlocked and `Some(0)` preserves a locked request with the default period.
Negative periods and nonzero periods without a lock cannot be represented
faithfully and are rejected.

## Contract errors

`ConfirmationTimeout` requires a TxId. Match with `{ last_error, .. }` when
the ID is unnecessary. The existing const `ContractError::tx_id()` returns
Some for BroadcastUnconfirmed, ConfirmationTimeout and ExecutionFailed
(from the receipt), and None for unrelated errors. A timeout alone does not
establish failure. Query by ID before considering another broadcast.

### tronvia

Update the four direct SDK dependencies in Cargo.toml, retaining the optional
contract provider feature. Replace the timeout arm in
`src/contract_adapter.rs::to_contract_error` with

```rust
Error::ConfirmationTimeout { tx_id, last_error } => ContractError::ConfirmationTimeout {
    tx_id,
    last_error: last_error.map(|err| err.to_string()),
},
```

Remove the ID prefix from the diagnostic string. In the existing timeout test
assert `error.tx_id() == Some(tx_id)` with and without a polling error.

### tronz

Update the six shared package aliases in the workspace and align k256, coins,
rand and Alloy. Also update the separate `tron-rpc-types` dependency in
`crates/provider/tests/support/Cargo.toml`. In
`crates/provider/src/provider/pending.rs`, save the ID before consuming the
handle in the `PendingContractTx` implementation.

```rust
let tx_id = self.tx_id();
PendingTransaction::get_receipt(self)
    .await
    .map_err(|err| pending_to_contract(tx_id, err))
```

Add `tx_id: TxId` as the first parameter of `pending_to_contract` and include
it in the timeout literal alongside the existing last_error mapping. Update
direct helper calls. This keeps the internal PendingTransactionError unchanged.
Test both polling paths, including a timeout without a last error.
In `crates/signer-aws/src/signer.rs`, use `Ok(sig.normalize_s())` because the
new method returns a signature directly. Test DER decoding and recovery against
offline fixtures without calling KMS.

## Contract behavior retained from 0.6

- `PendingContractTx::get_receipt()` returns a receipt even for failed execution.
  Use `get_successful_receipt()` to require success. A failed deployment returns
  `ExecutionFailed` with the receipt, even when the node supplied an address.
- `revert_reason()` exposes the node diagnostic when available.
  `as_revert_data()` preserves the bytes for ABI decoding.
- `tron_sol!` accepts the invocation default `#![tron_sol(runtime_crate = path)]`
  and per-item overrides. The older `tronz_crate` spelling remains supported.
- Anonymous events have no signature topic. Filters skip incompatible layouts,
  but events with identical layouts cannot be distinguished by their encoding.

Alloy and syn-solidity now require at least 1.8.1 within 1.x. The procedural
macro uses syn 3. No changes are intended to ABI selectors, event topics,
TIP-712 digests, protobuf transaction bytes or transaction IDs.

## Dependency checks before release

Run the all-feature test suite in each consumer. Check the combined graph with
`cargo tree --all-features --target all -i crypto-bigint@0.5.5`. Alloy primitives
1.8.1 has an optional k256 0.13 dependency. Cargo can record it in Cargo.lock
even when inactive. A consumer enabling that feature can reactivate
elliptic-curve 0.13.8 and crypto-bigint 0.5.5 (RUSTSEC-2026-0387).
Inspect feature activation with `cargo tree -e features -i k256@0.13.4`.

Core's advisory RUSTSEC-2024-0436 comes from syn-solidity 1.8.1
depending on paste 1.0.15, both directly through tron-sol-macro and through
Alloy's macro expander. Recheck after an upstream release drops paste.

## Switching the SDKs to registry dependencies

After all six 0.7 packages are available on crates.io, remove only the
`tron-core` paths from the SDK manifests, including the standalone gRPC test
helper. Keep the version constraints. Refresh both SDK lockfiles, then run
`cargo test --workspace --locked --all-features` in each SDK from a clean
checkout without the sibling workspace. The gRPC code generator still needs
the schema revision pinned in `tron-core.rev`.
