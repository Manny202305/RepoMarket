use blend_contract_sdk::pool::Request;
use soroban_sdk::{contract, contractimpl, vec, Address, Env, Vec};

use crate::{
    auth::{allow_transfer, authorized},
    blend::{
        BORROW, DELETE_LIQUIDATION_AUCTION, REPAY, SUPPLY_COLLATERAL, USER_LIQUIDATION,
        WITHDRAW_COLLATERAL,
    },
    storage::Key,
};

#[contract]
pub struct Position;

#[contractimpl]
impl Position {
    pub fn __constructor(env: Env, market: Address, pool: Address) {
        env.storage().instance().set(&Key::Market, &market);
        env.storage().instance().set(&Key::Pool, &pool);
    }

    /// Supply `quantity` of collateral already held here, and borrow `amount` of cash to `to`.
    pub fn open(env: Env, collateral: Address, quantity: i128, cash: Address, amount: i128, to: Address) {
        let (this, pool) = authorized(&env);
        allow_transfer(&env, &collateral, &this, &pool.address, quantity);
        pool.submit(&this, &this, &to, &vec![
            &env,
            Request { request_type: SUPPLY_COLLATERAL, address: collateral, amount: quantity },
            Request { request_type: BORROW, address: cash, amount },
        ]);
    }

    /// Repay `debt` of cash already held here, and withdraw all collateral to `to`.
    pub fn close(env: Env, collateral: Address, cash: Address, debt: i128, to: Address) {
        let (this, pool) = authorized(&env);
        let mut requests: Vec<Request> = vec![&env];
        if debt > 0 {
            requests.push_back(Request { request_type: REPAY, address: cash.clone(), amount: debt });
        }
        // Blend blocks other actions while a liquidation is running, so cancel it once repaid.
        if matches!(pool.try_get_auction(&USER_LIQUIDATION, &this), Ok(Ok(_))) {
            requests.push_back(Request {
                request_type: DELETE_LIQUIDATION_AUCTION,
                address: this.clone(),
                amount: 0,
            });
        }
        // A full liquidation can leave nothing to withdraw.
        if !pool.get_positions(&this).collateral.is_empty() {
            requests.push_back(Request {
                request_type: WITHDRAW_COLLATERAL,
                address: collateral,
                amount: i64::MAX as i128, // Blend caps this at the position's balance.
            });
        }
        if requests.is_empty() {
            return;
        }
        // Must come right before `submit`: the authorization only covers the next call.
        if debt > 0 {
            allow_transfer(&env, &cash, &this, &pool.address, debt);
        }
        pool.submit(&this, &this, &to, &requests);
    }
}
