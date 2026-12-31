# tron-core

Shared Rust libraries for TRON addresses, amounts, signing, transaction models, and smart contract bindings. The crates operate on local data. Network clients live in [tronz](https://github.com/throgxyz/tronz) for gRPC and in [tronvia](https://github.com/throgxyz/tronvia) for node HTTP and TronGrid indexer queries.

See the [0.7 migration guide](docs/migration-0.7.md) before upgrading an existing wallet or contract provider.

## Installation

For local development, clone this workspace next to your application and add the crate for the API you need. `tron-core` is the workspace name. Applications that use `tronz` can import shared types through `tronz` and let Cargo resolve the underlying packages.

```sh
cargo add --path ../tron-core/crates/primitives
```

| Crate | Use it for |
| --- | --- |
| [`tron-primitives`](crates/primitives/README.md) | Addresses, transaction IDs, TRX and TRC-10 amounts, signatures, and event logs |
| [`tron-rpc-types`](crates/rpc-types/README.md) | Accounts, blocks, transactions, and receipts. Protobuf messages and conversions for transport adapters |
| [`tron-abi`](crates/abi/README.md) | Native TRON ABI metadata. Enable `alloy` for `JsonAbi` conversion or `serde` for serialization |
| [`tron-signer`](crates/signer/README.md) | Local transaction and message signing. Enable `mnemonic`, `keystore`, or `tip712` as needed |
| [`tron-contract`](crates/contract/README.md) | ABI encoding and TRC-20 and TRC-721 bindings. Enable `provider` for calls, deployment, and event queries through an SDK provider |
| [`tron-sol-macro`](crates/sol-macro/README.md) | The procedural macro behind `tron_contract::tron_sol!`. Import it through `tron-contract` for direct use |

## Parse an address and amount

```rust
use tron_primitives::{Address, parse_trx};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let address: Address = "T9yD14Nj9j7xAB4dbGeiX9h8unkKHxuWwb".parse()?;
    let amount = parse_trx("1.25")?;

    assert_eq!(address, Address::ZERO);
    assert_eq!(amount.as_sun(), 1_250_000);
    Ok(())
}
```

For examples of transaction signing, receipt handling, and contract bindings, see the [usage guide](docs/usage.md).

## Development

The minimum supported Rust version is **1.91.1**. The protobuf bindings are checked in, so building the workspace does not require `protoc`.

```sh
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

## Publishing

The six packages share a workspace version. Publish `tron-primitives`, `tron-abi`, and `tron-sol-macro` first. Once those versions are in the registry, publish `tron-rpc-types` and `tron-signer`, then `tron-contract`.

Run `cargo publish --dry-run -p <package>` to verify an individual package once its dependencies are available on crates.io.

## License

Licensed under either [Apache License, Version 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
