use blend_contract_sdk::pool::Client as PoolClient;
use soroban_sdk::{
    contract, contractimpl, panic_with_error, token::TokenClient, Address, BytesN, Env, Vec,
};

use crate::{
    errors::Error,
    events::{RepoClosed, RepoOpened},
    oracle::price,
    position::{close, collect, debt, PositionClient},
    pricing::{quote, remaining_price, unit, BPS, PRICE_SCALE},
    storage::{active, config, extend_ttl, load, pair, pairs, save, Key},
    types::{Config, Pair, Quote, Repo, Status, Terms},
};

#[contract]
pub struct RepoMarket;

#[contractimpl]
impl RepoMarket {
    pub fn __constructor(env: Env, config: Config, pairs: Vec<Pair>) {
        let pool = PoolClient::new(&env, &config.pool);
        for pair in pairs.iter() {
            if pair.collateral == pair.cash
                || i128::from(pair.min_haircut_bps) >= BPS
                || pair.min_price <= 0
                || pair.max_price < pair.min_price
            {
                panic_with_error!(&env, Error::InvalidConfig);
            }
            // Fails unless the pool lists both tokens.
            pool.get_reserve(&pair.collateral);
            pool.get_reserve(&pair.cash);
        }
        env.storage().instance().set(&Key::Config, &config);
        env.storage().instance().set(&Key::Pairs, &pairs);
        env.storage().instance().set(&Key::NextId, &1u64);
    }

    pub fn quote(env: Env, terms: Terms) -> Quote {
        quote(&env, &config(&env), &terms)
    }

    /// Lock collateral in Blend and send the borrowed cash to the borrower.
    pub fn open_repo(env: Env, borrower: Address, terms: Terms, min_cash: i128) -> u64 {
        borrower.require_auth();
        let cfg = config(&env);
        let quote = quote(&env, &cfg, &terms);
        if quote.principal < min_cash {
            panic_with_error!(&env, Error::SlippageExceeded);
        }

        let id: u64 = env.storage().instance().get(&Key::NextId).unwrap();
        env.storage().instance().set(&Key::NextId, &(id + 1));

        let this = env.current_contract_address();
        let mut salt = [0u8; 32];
        salt[24..].copy_from_slice(&id.to_be_bytes());
        let position = env
            .deployer()
            .with_current_contract(BytesN::from_array(&env, &salt))
            .deploy_v2(cfg.position_wasm.clone(), (this.clone(), cfg.pool.clone()));

        // Via the market, so the borrower's signature does not depend on the position's address.
        let collateral = TokenClient::new(&env, &terms.collateral);
        collateral.transfer(&borrower, &this, &terms.quantity);
        collateral.transfer(&this, &position, &terms.quantity);
        PositionClient::new(&env, &position).open(
            &terms.collateral, &terms.quantity, &terms.cash, &quote.principal, &borrower,
        );

        let maturity = env.ledger().timestamp() + terms.term;
        let repo = Repo {
            debt_shares: debt(&env, &cfg, &terms.cash, &position).0,
            borrower: borrower.clone(),
            position,
            collateral: terms.collateral.clone(),
            quantity: terms.quantity,
            cash: terms.cash.clone(),
            principal: quote.principal,
            repurchase_price: quote.repurchase_price,
            maturity,
            deadline: maturity + cfg.grace,
            status: Status::Active,
        };
        save(&env, id, &repo);
        extend_ttl(&env, id, &repo);

        RepoOpened {
            borrower,
            id,
            collateral: terms.collateral,
            cash: terms.cash,
            principal: quote.principal,
            repurchase_price: quote.repurchase_price,
            maturity,
        }
        .publish(&env);
        id
    }

    /// Pay the agreed price and get the collateral back, any time before the deadline.
    ///
    /// The amount can grow with Blend's interest between signing and execution, so the borrower
    /// signs for `max_payment` and gets the unused part back.
    pub fn repurchase(env: Env, id: u64, max_payment: i128) -> i128 {
        let mut repo = active(&env, id);
        repo.borrower.require_auth();
        if env.ledger().timestamp() >= repo.deadline {
            panic_with_error!(&env, Error::PastDeadline);
        }
        let cfg = config(&env);
        let cash = TokenClient::new(&env, &repo.cash);
        let this = env.current_contract_address();
        let (shares, debt) = debt(&env, &cfg, &repo.cash, &repo.position);

        // If Blend's floating interest exceeds the fixed price, this contract's balance of
        // that token covers the gap. The borrower pays only what that balance cannot.
        let paid = remaining_price(&repo, shares).max(debt - cash.balance(&this));

        repo.status = Status::Repurchased;
        save(&env, id, &repo);
        collect(&env, &repo.cash, &repo.borrower, max_payment, paid);
        close(&env, &repo, debt, &repo.borrower);
        RepoClosed { borrower: repo.borrower, id, status: repo.status, paid }.publish(&env);
        paid
    }

    /// After the deadline, anyone can pay the debt for collateral of equal value plus a bonus.
    /// The borrower receives the rest. Returns the collateral sent to the buyer.
    /// As in `repurchase`, the buyer gets the unused part of `max_payment` back.
    pub fn settle_default(
        env: Env, id: u64, buyer: Address, max_payment: i128, min_collateral: i128,
    ) -> i128 {
        buyer.require_auth();
        let mut repo = active(&env, id);
        if env.ledger().timestamp() < repo.deadline {
            panic_with_error!(&env, Error::NotInDefault);
        }
        let cfg = config(&env);
        let this = env.current_contract_address();
        let (shares, debt) = debt(&env, &cfg, &repo.cash, &repo.position);
        let paid = remaining_price(&repo, shares).max(debt);
        let price = price(&env, &cfg, &pair(&env, &repo.collateral, &repo.cash));

        repo.status = Status::Defaulted;
        save(&env, id, &repo);
        collect(&env, &repo.cash, &buyer, max_payment, paid);

        let collateral = TokenClient::new(&env, &repo.collateral);
        let before = collateral.balance(&this);
        close(&env, &repo, debt, &this);
        let released = collateral.balance(&this) - before;

        let with_bonus = paid * (BPS + i128::from(cfg.default_bonus_bps)) / BPS;
        let owed = with_bonus * PRICE_SCALE * unit(&env, &repo.collateral)
            / (price * unit(&env, &repo.cash));
        let to_buyer = owed.min(released);
        if to_buyer < min_collateral {
            panic_with_error!(&env, Error::SlippageExceeded);
        }
        if to_buyer > 0 {
            collateral.transfer(&this, &buyer, &to_buyer);
        }
        if released > to_buyer {
            collateral.transfer(&this, &repo.borrower, &(released - to_buyer));
        }
        RepoClosed { borrower: repo.borrower, id, status: repo.status, paid }.publish(&env);
        to_buyer
    }

    pub fn get_repo(env: Env, id: u64) -> Repo {
        load(&env, id)
    }

    /// Current Blend debt of a repo, including accrued interest.
    pub fn get_debt(env: Env, id: u64) -> i128 {
        let repo = load(&env, id);
        debt(&env, &config(&env), &repo.cash, &repo.position).1
    }

    pub fn get_config(env: Env) -> Config {
        config(&env)
    }

    /// Every approved collateral and cash combination.
    pub fn get_pairs(env: Env) -> Vec<Pair> {
        pairs(&env)
    }
}
