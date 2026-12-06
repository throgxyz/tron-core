# tron-core

Shared TRON Rust foundation crates for the [throgxyz](https://github.com/throgxyz) ecosystem.

This workspace is the **tron-core** repository from the Final Architecture Decision: six public library crates with **no** concrete network clients (`tonic`, `reqwest`, AWS SDK, or node providers).

| Crate | Responsibility |
|---|---|
| [`tron-primitives`](crates/primitives) | Address, TxId, Trx, signatures, leaf types |
| [`tron-rpc-types`](crates/rpc-types) | Domain models, protocol models, Protobuf messages |
| [`tron-abi`](crates/abi) | TVM ABI metadata and Alloy JSON ABI conversion |
| [`tron-sol-macro`](crates/sol-macro) | `tron_sol!` contract binding macro |
| [`tron-signer`](crates/signer) | Signer traits, local / mnemonic / keystore signing |
| [`tron-contract`](crates/contract) | Transport-independent contract abstractions, TRC20, TRC721 |

Consumers:

- **[tronz](https://github.com/throgxyz/tronz)** — native gRPC SDK (`tron-provider`, facade, AWS signer)
- **tronvia** — TRON HTTP and TronGrid SDK

## Usage

[Workspace structure and usage](docs/usage.md)

## License

MIT OR Apache-2.0
