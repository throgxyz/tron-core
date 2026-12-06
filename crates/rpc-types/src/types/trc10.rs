//! TRC10 token metadata types.

use tron_primitives::Address;

/// Metadata for a TRC10 (native TRON) token.
///
/// Returned by `Trc10Api::get_asset_info`.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct AssetInfo {
    /// Numeric token ID (e.g. `"1000001"`).
    pub id: String,
    /// Full token name (e.g. `"BitTorrent"`).
    pub name: String,
    /// Token symbol / abbreviation (e.g. `"BTT"`).
    pub abbr: String,
    /// Decimal precision (0–6).
    pub decimals: i32,
    /// Address of the token issuer.
    pub owner: Address,
    /// Total supply in the smallest unit.
    pub total_supply: i64,
    /// Token description URL.
    pub url: String,
}

impl AssetInfo {
    /// Construct this model from fields supplied by a node or adapter.
    pub fn new(
        id: String,
        name: String,
        abbr: String,
        decimals: i32,
        owner: Address,
        total_supply: i64,
        url: String,
    ) -> Self {
        Self {
            id,
            name,
            abbr,
            decimals,
            owner,
            total_supply,
            url,
        }
    }
}
