# tron-rpc-types

Shared TRON account, block, transaction, and receipt models. Application code
uses the domain types through this crate or its provider's re-exports.
Transport adapters use the protocol modules to translate node responses.

```sh
cargo add tron-rpc-types tron-primitives
```

```rust
use tron_rpc_types::TransactionRequest;
use tron_primitives::parse_trx;

let fee_limit = parse_trx("20")?;
let request = TransactionRequest::default().with_fee_limit(fee_limit);

assert_eq!(request.fee_limit, Some(fee_limit));
# Ok::<_, tron_primitives::AmountError>(())
```

## Transaction lookup and signing

- `Transaction` is a node lookup result. It keeps the encoded envelope it
  receives and decodes known fields on demand. The transaction ID is checked
  against the SHA-256 of the original `raw_data` bytes.
- `RawTransaction` is an unsigned payload that this version of the SDK can
  decode and re-encode byte for byte. Editing a fee, memo, permission, or TAPOS
  field recalculates the transaction ID.
- `SignedTransaction` adds signatures to a signable payload. To submit a
  queried transaction, convert it with `SignedTransaction::try_from` first.
  This rechecks the payload and requires a signature and no execution results.

The HTTP adapters pass the original `raw_data_hex` bytes into the lookup
codec. When an adapter supplies an already-decoded Protobuf message, lookup
is limited to the fields that its decoder retained.

## Protocol modules for adapters

The protocol modules are public and hidden from the docs:

| Module | Holds |
| --- | --- |
| `proto` | the generated `protocol` messages |
| `codec` | node encoding and conversion into domain types |
| `light_block` | protobuf views that decode a block without its transactions |

Transport implementations can use these modules when they need to work
directly with the TRON protobuf schema.

The generated `proto` follows the node schema. Keep generated gRPC clients
and adapter code aligned with the version of `proto` and `codec` they use.

This crate ships the schema in `proto/` and the generated message bindings.
The `tronz` repository generates its gRPC service clients from this schema.
Building `tron-rpc-types` does not require `protoc`.

## Feature flags

| Feature | Default | Effect |
| --- | --- | --- |
| `test-utils` | no | Convenience fixtures for tests in dependent crates. |
