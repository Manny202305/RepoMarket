use soroban_sdk::{contracttype, Address, BytesN};

#[contracttype]
#[derive(Clone)]
pub struct Config {
    pub pool: Address,
    /// Compiled position contract, deployed once per repo.
    pub position_wasm: BytesN<32>,
    /// Extra collateral a buyer receives for settling a default.
    pub default_bonus_bps: u32,
    /// Seconds after maturity before a repo is in default.
    pub grace: u64,
}

/// Terms for borrowing one cash token against one collateral token.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pair {
    pub collateral: Address,
    pub cash: Address,
    /// Smallest haircut a borrower can choose. Use a larger one across currencies.
    pub min_haircut_bps: u32,
    /// Annual repo rate. Set it above the pool's borrow rate for this cash token.
    pub rate_bps: u32,
    /// Accepted price range of one collateral token in cash, 7 decimals.
    pub min_price: i128,
    pub max_price: i128,
}

#[contracttype]
#[derive(Clone)]
pub struct Terms {
    pub collateral: Address,
    pub cash: Address,
    pub quantity: i128,
    pub haircut_bps: u32,
    /// Seconds until maturity.
    pub term: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Quote {
    /// Price of one collateral token in cash, 7 decimals.
    pub price: i128,
    /// Cash received at opening.
    pub principal: i128,
    pub repurchase_price: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Status {
    Active,
    Repurchased,
    Defaulted,
}

#[contracttype]
#[derive(Clone)]
pub struct Repo {
    pub borrower: Address,
    pub position: Address,
    pub collateral: Address,
    pub quantity: i128,
    pub cash: Address,
    pub principal: i128,
    pub repurchase_price: i128,
    /// Blend debt shares at opening. Fewer remain if Blend liquidates part of the repo.
    pub debt_shares: i128,
    pub maturity: u64,
    pub deadline: u64,
    pub status: Status,
}
