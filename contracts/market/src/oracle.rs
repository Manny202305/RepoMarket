//! Collateral prices, from the same oracle the Blend pool uses.
use blend_contract_sdk::pool::Client as PoolClient;
use soroban_sdk::{contractclient, contracttype, panic_with_error, Address, Env, Symbol};

use crate::{errors::Error, pricing::PRICE_SCALE, types::{Config, Pair}};

pub(crate) const MAX_PRICE_AGE: u64 = 3_600;

// SEP-40 price feed, the interface Blend pools use.
#[contracttype]
#[derive(Clone)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[contractclient(name = "OracleClient")]
pub trait Oracle {
    fn lastprice(env: Env, asset: Asset) -> Option<PriceData>;
}

/// Price of one collateral token in cash, from the same oracle the Blend pool uses.
pub(crate) fn price(env: &Env, cfg: &Config, pair: &Pair) -> i128 {
    let oracle = OracleClient::new(env, &PoolClient::new(env, &cfg.pool).get_config().oracle);
    let now = env.ledger().timestamp();
    let fresh = |asset: &Address| match oracle.lastprice(&Asset::Stellar(asset.clone())) {
        Some(p) if p.price > 0 && p.timestamp <= now && now - p.timestamp <= MAX_PRICE_AGE => p.price,
        _ => panic_with_error!(env, Error::InvalidPrice),
    };
    let price = fresh(&pair.collateral) * PRICE_SCALE / fresh(&pair.cash);
    if price < pair.min_price || price > pair.max_price {
        panic_with_error!(env, Error::InvalidPrice);
    }
    price
}
