//! Repo terms: how much cash is lent and what is owed back.
use soroban_sdk::{panic_with_error, token::TokenClient, Address, Env};

use crate::{
    errors::Error,
    oracle::price,
    storage::pair,
    types::{Config, Quote, Repo, Terms},
};

pub(crate) const BPS: i128 = 10_000;
const YEAR: i128 = 365 * 86_400;
pub(crate) const PRICE_SCALE: i128 = 10_000_000;
const MAX_TERM: u64 = 365 * 86_400;

pub(crate) fn quote(env: &Env, cfg: &Config, terms: &Terms) -> Quote {
    let pair = pair(env, &terms.collateral, &terms.cash);
    if terms.quantity <= 0
        || terms.haircut_bps < pair.min_haircut_bps
        || i128::from(terms.haircut_bps) >= BPS
        || terms.term == 0
        || terms.term > MAX_TERM
    {
        panic_with_error!(env, Error::InvalidTerms);
    }
    let price = price(env, cfg, &pair);
    let value = terms.quantity * price * unit(env, &terms.cash)
        / (PRICE_SCALE * unit(env, &terms.collateral));
    let principal = value * (BPS - i128::from(terms.haircut_bps)) / BPS;
    if principal <= 0 {
        panic_with_error!(env, Error::InvalidTerms);
    }
    let interest = div_ceil(principal * i128::from(pair.rate_bps) * i128::from(terms.term), BPS * YEAR);
    Quote { price, principal, repurchase_price: principal + interest }
}

/// One whole token in its smallest unit. Tokens can have different decimals.
pub(crate) fn unit(env: &Env, token: &Address) -> i128 {
    10i128.pow(TokenClient::new(env, token).decimals())
}

/// The agreed price, reduced in proportion to any debt Blend has already liquidated.
pub(crate) fn remaining_price(repo: &Repo, shares: i128) -> i128 {
    div_ceil(repo.repurchase_price * shares, repo.debt_shares)
}

pub(crate) fn div_ceil(a: i128, b: i128) -> i128 {
    (a + b - 1) / b
}
