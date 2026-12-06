//! Wire-compatible protobuf views used by block-summary RPCs.
//!
//! A node can include full transactions in block responses. These views let
//! providers return [`BlockInfo`] while Prost skips the transaction payload.

use prost::Message;
use sha2::{Digest, Sha256};
use tron_primitives::{Address, B256};

use crate::{error::ResponseError, types::BlockInfo};

#[derive(Clone, PartialEq, Message)]
pub struct BlockSummaryProto {
    #[prost(message, optional, tag = "2")]
    block_header: Option<BlockHeaderSummaryProto>,
    #[prost(bytes = "bytes", tag = "3")]
    block_id: prost::bytes::Bytes,
}

#[derive(Clone, PartialEq, Message)]
struct BlockHeaderSummaryProto {
    // A nested message has the same wire encoding as bytes. Keep the original
    // header, including fields this summary does not decode, for block IDs.
    #[prost(bytes = "bytes", optional, tag = "1")]
    raw_data: Option<prost::bytes::Bytes>,
}

#[derive(Clone, PartialEq, Message)]
struct BlockHeaderRawSummaryProto {
    #[prost(int64, tag = "1")]
    timestamp: i64,
    #[prost(bytes = "bytes", tag = "2")]
    tx_trie_root: prost::bytes::Bytes,
    #[prost(bytes = "bytes", tag = "3")]
    parent_hash: prost::bytes::Bytes,
    #[prost(int64, tag = "7")]
    number: i64,
    #[prost(bytes = "bytes", tag = "9")]
    witness_address: prost::bytes::Bytes,
    #[prost(int32, tag = "10")]
    version: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct BlockSummaryListProto {
    #[prost(message, repeated, tag = "1")]
    pub blocks: Vec<BlockSummaryProto>,
}

impl BlockSummaryProto {
    /// A block the caller asked for by height or hash, absent if the chain has no
    /// such block.
    ///
    /// TRON answers a lookup that matched nothing with an entirely empty message
    /// rather than an error. Only that counts as absent: an answer carrying a block
    /// id but no header is a broken one, not a missing block. When a lookup
    /// specifies an ID, verify it against the original header bytes.
    pub fn into_block_lookup(
        self,
        requested_id: Option<B256>,
    ) -> Result<Option<BlockInfo>, ResponseError> {
        if self.block_header.is_none() {
            if self.block_id.is_empty() {
                return Ok(None);
            }

            return Err(ResponseError::Malformed(
                "block has an id but no block_header".into(),
            ));
        }

        self.into_block_info(requested_id).map(Some)
    }

    pub fn into_block_info(self, requested_id: Option<B256>) -> Result<BlockInfo, ResponseError> {
        let header = self
            .block_header
            .ok_or_else(|| ResponseError::Malformed("missing block_header".into()))?;
        let raw_bytes = header
            .raw_data
            .ok_or_else(|| ResponseError::Malformed("missing block_header.raw_data".into()))?;
        let raw = BlockHeaderRawSummaryProto::decode(raw_bytes.as_ref())?;

        let reported_id = optional_hash(&self.block_id, "blockid")?;
        let hash = if let Some(requested) = requested_id {
            let derived = block_id(&raw_bytes, raw.number);
            if requested != derived || reported_id.is_some_and(|reported| reported != derived) {
                return Err(ResponseError::Malformed(
                    "node returned a different block id".into(),
                ));
            }
            derived
        } else {
            reported_id.ok_or_else(|| ResponseError::Malformed("missing blockid".into()))?
        };

        Ok(BlockInfo {
            number: raw.number,
            hash,
            timestamp: raw.timestamp,
            parent_hash: optional_hash(&raw.parent_hash, "parent_hash")?,
            tx_trie_root: optional_hash(&raw.tx_trie_root, "tx_trie_root")?,
            witness: optional_witness(&raw.witness_address)?,
            version: Some(raw.version),
        })
    }
}

fn block_id(raw_header: &[u8], number: i64) -> B256 {
    let mut hash: [u8; 32] = Sha256::digest(raw_header).into();
    hash[..8].copy_from_slice(&number.to_be_bytes());
    B256::from(hash)
}

fn optional_hash(bytes: &[u8], field: &str) -> Result<Option<B256>, ResponseError> {
    if bytes.is_empty() {
        return Ok(None);
    }

    let hash: [u8; 32] = bytes
        .try_into()
        .map_err(|_| ResponseError::Malformed(format!("{field} must be 32 bytes")))?;
    Ok(Some(B256::from(hash)))
}

fn optional_witness(bytes: &[u8]) -> Result<Option<Address>, ResponseError> {
    if bytes.is_empty() {
        return Ok(None);
    }

    Address::from_slice(bytes)
        .map(Some)
        .map_err(|e| ResponseError::Malformed(format!("bad witness_address: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto;

    fn witness_address() -> Vec<u8> {
        let mut bytes = vec![3; 21];
        bytes[0] = 0x41;
        bytes
    }

    fn header(number: i64, timestamp: i64) -> proto::BlockHeader {
        proto::BlockHeader {
            raw_data: Some(proto::block_header::Raw {
                number,
                timestamp,
                version: 31,
                tx_trie_root: vec![1; 32],
                parent_hash: vec![2; 32],
                witness_address: witness_address(),
                ..Default::default()
            }),
            witness_signature: vec![4; 65],
        }
    }

    #[test]
    fn decodes_extension_without_materializing_transactions() {
        let full = proto::BlockExtention {
            transactions: vec![proto::TransactionExtention {
                txid: vec![5; 32],
                constant_result: vec![vec![6; 1024].into()],
                ..Default::default()
            }],
            block_header: Some(header(42, 1234)),
            blockid: vec![7; 32],
        };

        let light = BlockSummaryProto::decode(full.encode_to_vec().as_slice()).unwrap();
        let info = light.into_block_info(None).unwrap();

        assert_eq!(info.number, 42);
        assert_eq!(info.timestamp, 1234);
        assert_eq!(info.hash, B256::from([7; 32]));
        assert_eq!(info.parent_hash, Some(B256::from([2; 32])));
        assert_eq!(info.tx_trie_root, Some(B256::from([1; 32])));
        assert_eq!(
            info.witness,
            Some(Address::from_slice(&witness_address()).unwrap())
        );
        assert_eq!(info.version, Some(31));
    }

    #[test]
    fn header_fields_the_block_does_not_carry_are_absent_not_errors() {
        let full = proto::Block {
            transactions: Vec::new(),
            block_header: Some(proto::BlockHeader {
                raw_data: Some(proto::block_header::Raw {
                    number: 0,
                    ..Default::default()
                }),
                witness_signature: Vec::new(),
            }),
        };

        let light = BlockSummaryProto::decode(full.encode_to_vec().as_slice()).unwrap();
        let info = light.into_block_info(Some(block_id(&[], 0))).unwrap();

        assert_eq!(info.parent_hash, None);
        assert_eq!(info.tx_trie_root, None);
        assert_eq!(info.witness, None);
        assert_eq!(info.version, Some(0));
    }

    #[test]
    fn a_header_field_of_the_wrong_size_is_malformed_not_absent() {
        for raw in [
            proto::block_header::Raw {
                parent_hash: vec![2; 31],
                ..Default::default()
            },
            proto::block_header::Raw {
                tx_trie_root: vec![1; 33],
                ..Default::default()
            },
            proto::block_header::Raw {
                witness_address: vec![0x41; 20],
                ..Default::default()
            },
        ] {
            let expected_id = block_id(&raw.encode_to_vec(), raw.number);
            let full = proto::Block {
                transactions: Vec::new(),
                block_header: Some(proto::BlockHeader {
                    raw_data: Some(raw),
                    witness_signature: Vec::new(),
                }),
            };

            let light = BlockSummaryProto::decode(full.encode_to_vec().as_slice()).unwrap();

            assert!(matches!(
                light.into_block_info(Some(expected_id)),
                Err(ResponseError::Malformed(message)) if message.contains("must be 32 bytes")
                    || message.contains("bad witness_address")
            ));
        }
    }

    #[test]
    fn lookup_checks_the_block_id_in_an_extended_response() {
        let header = header(9, 5678);
        let expected_id = block_id(&header.raw_data.as_ref().unwrap().encode_to_vec(), 9);
        let mut response = proto::BlockExtention {
            block_header: Some(header),
            blockid: expected_id.as_slice().to_vec(),
            ..Default::default()
        };
        let light = BlockSummaryProto::decode(response.encode_to_vec().as_slice()).unwrap();
        assert_eq!(
            light
                .into_block_lookup(Some(expected_id))
                .unwrap()
                .unwrap()
                .hash,
            expected_id
        );

        response.blockid = vec![8; 32];
        let light = BlockSummaryProto::decode(response.encode_to_vec().as_slice()).unwrap();
        assert!(matches!(
            light.into_block_lookup(Some(expected_id)),
            Err(ResponseError::Malformed(message)) if message.contains("different block id")
        ));
    }

    #[test]
    fn plain_block_is_verified_against_the_requested_id() {
        let header = header(9, 5678);
        let expected_id = block_id(&header.raw_data.as_ref().unwrap().encode_to_vec(), 9);
        let response = proto::Block {
            transactions: vec![proto::Transaction::default()],
            block_header: Some(header),
        };

        let light = BlockSummaryProto::decode(response.encode_to_vec().as_slice()).unwrap();
        assert!(matches!(
            light.clone().into_block_lookup(Some(B256::from([8; 32]))),
            Err(ResponseError::Malformed(message)) if message.contains("different block id")
        ));
        let info = light.into_block_lookup(Some(expected_id)).unwrap().unwrap();

        assert_eq!(info.number, 9);
        assert_eq!(info.timestamp, 5678);
        assert_eq!(info.hash, expected_id);
    }

    #[test]
    fn replay_now_block() {
        let bytes = include_bytes!("fixtures/now_block.bin");
        let light = BlockSummaryProto::decode(bytes.as_slice()).unwrap();
        let info = light.clone().into_block_info(None).unwrap();
        let verified = light.into_block_lookup(Some(info.hash)).unwrap().unwrap();
        assert_eq!(verified, info);
        assert!(
            info.number > 0,
            "captured block should have a positive height"
        );
        assert_ne!(info.hash, B256::ZERO);
        assert!(info.timestamp > 0);
    }

    #[test]
    fn an_empty_block_message_means_the_chain_has_no_such_block() {
        let empty = BlockSummaryProto::default();

        assert!(empty.into_block_lookup(None).unwrap().is_none());
    }

    #[test]
    fn a_block_with_an_id_but_no_header_is_broken_not_missing() {
        let partial = BlockSummaryProto {
            block_header: None,
            block_id: vec![7; 32].into(),
        };

        assert!(matches!(
            partial.into_block_lookup(None),
            Err(ResponseError::Malformed(_))
        ));
    }
}
