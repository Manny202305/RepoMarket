//! Calls to a repo's position contract, and its debt in Blend.
use blend_contract_sdk::pool::{Client as PoolClient, Reserve};
use soroban_sdk::{contractclient, panic_with_error, token::TokenClient, Address, Env};

use crate::{
    errors::Error,
    pricing::div_ceil,
    types::{Config, Repo},
};

const BLEND_RATE_SCALE: i128 = 1_000_000_000_000;

// Implemented by contracts/position.
#[contractclient(name = "PositionClient")]
pub trait PositionInterface {
    fn open(env: Env, collateral: Address, quantity: i128, cash: Address, amount: i128, to: Address);
    fn close(env: Env, collateral: Address, cash: Address, debt: i128, to: Address);
}

/// A position's Blend debt, as (shares, cash owed now).
pub(crate) fn debt(env: &Env, cfg: &Config, cash: &Address, position: &Address) -> (i128, i128) {
    let pool = PoolClient::new(env, &cfg.pool);
    let reserve: Reserve = pool.get_reserve(cash);
    let shares = pool.get_positions(position).liabilities.get(reserve.config.index).unwrap_or(0);
    (shares, div_ceil(shares * reserve.data.d_rate, BLEND_RATE_SCALE))
}

/// Repay Blend from this contract's balance and release the collateral to `to`.
pub(crate) fn close(env: &Env, repo: &Repo, debt: i128, to: &Address) {
    if debt > 0 {
        TokenClient::new(env, &repo.cash).transfer(&env.current_contract_address(), &repo.position, &debt);
    }
    PositionClient::new(env, &repo.position).close(&repo.collateral, &repo.cash, &debt, to);
}

/// Take `amount` from `payer`, who signed for `max`. Signing for a fixed maximum keeps the
/// signature valid while the amount changes.
pub(crate) fn collect(env: &Env, token: &Address, payer: &Address, max: i128, amount: i128) {
    if amount > max {
        panic_with_error!(env, Error::SlippageExceeded);
    }
    if amount == 0 {
        return;
    }
    let this = env.current_contract_address();
    let token = TokenClient::new(env, token);
    token.transfer(payer, &this, &max);
    if max > amount {
        token.transfer(&this, payer, &(max - amount));
    }
}
