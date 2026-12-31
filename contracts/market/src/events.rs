use soroban_sdk::{contractevent, Address};

use crate::types::Status;

#[contractevent]
pub struct RepoOpened {
    #[topic]
    pub borrower: Address,
    #[topic]
    pub id: u64,
    pub collateral: Address,
    pub cash: Address,
    pub principal: i128,
    pub repurchase_price: i128,
    pub maturity: u64,
}

#[contractevent]
pub struct RepoClosed {
    #[topic]
    pub borrower: Address,
    #[topic]
    pub id: u64,
    pub status: Status,
    pub paid: i128,
}
