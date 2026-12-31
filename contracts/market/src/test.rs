//! Runs against the real Blend v2 contracts shipped with blend-contract-sdk.
extern crate std;

mod demo;
mod edge_cases;
mod multi_asset;

use crate::{oracle::MAX_PRICE_AGE, *};
use blend_contract_sdk::{
    pool::{self, ReserveConfig, Request},
    testutils::{default_reserve_config, BlendFixture},
};
use soroban_sdk::{
    contract, contractimpl,
    testutils::{Address as _, BytesN as _, Ledger, MockAuth, MockAuthInvoke},
    token::{StellarAssetClient, TokenClient},
    vec, Address, BytesN, Env, IntoVal, String,
};

const POSITION_WASM: &[u8] =
    include_bytes!("../../../target/wasm32v1-none/release/repo_position.wasm");

const ONE: i128 = 10_000_000;
const DAY: u64 = 86_400;
const START: u64 = 1_700_000_000;

#[contract]
struct MockOracle;

#[contractimpl]
impl MockOracle {
    pub fn decimals(_env: Env) -> u32 {
        7
    }
    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        match asset {
            Asset::Stellar(a) => env.storage().persistent().get(&a),
            Asset::Other(_) => None,
        }
    }
    pub fn set(env: Env, asset: Address, price: i128) {
        let timestamp = env.ledger().timestamp();
        env.storage().persistent().set(&asset, &PriceData { price, timestamp });
    }
}

/// A token with 6 decimals, since Stellar tokens do not all use 7.
#[contract]
struct SixDecimalToken;

#[contractimpl]
impl SixDecimalToken {
    pub fn decimals(_env: Env) -> u32 {
        6
    }
    pub fn balance(env: Env, id: Address) -> i128 {
        env.storage().persistent().get(&id).unwrap_or(0)
    }
    pub fn mint(env: Env, to: Address, amount: i128) {
        let balance = Self::balance(env.clone(), to.clone());
        env.storage().persistent().set(&to, &(balance + amount));
    }
    pub fn transfer(env: Env, from: Address, to: Address, amount: i128) {
        from.require_auth();
        let balance = Self::balance(env.clone(), from.clone());
        assert!(amount >= 0 && balance >= amount);
        env.storage().persistent().set(&from, &(balance - amount));
        Self::mint(env, to, amount);
    }
}

struct Setup {
    env: Env,
    pool: Address,
    oracle: Address,
    /// Main collateral, priced at $1 to keep the numbers readable.
    treasury: Address,
    usdy: Address,
    cetes: Address,
    /// Uses 6 decimals.
    dejtrsy: Address,
    usdc: Address,
    eurc: Address,
    market: Address,
    lender: Address,
    borrower: Address,
    buyer: Address,
}

impl Setup {
    /// A pool charging a flat `blend_rate` (7 decimals), holding `liquidity` of each stablecoin.
    fn new(blend_rate: u32, liquidity: i128) -> Self {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().set_timestamp(START);
        env.ledger().set_sequence_number(1_000);

        let [admin, lender, borrower, buyer] = core::array::from_fn(|_| Address::generate(&env));
        let [blnd, usdc, eurc, treasury, usdy, cetes] = core::array::from_fn(|_| {
            env.register_stellar_asset_contract_v2(admin.clone()).address()
        });
        let blend = BlendFixture::deploy(&env, &admin, &blnd, &usdc);
        let oracle = env.register(MockOracle, ());
        let dejtrsy = env.register(SixDecimalToken, ());

        let pool = blend.pool_factory.deploy(
            &admin, &String::from_str(&env, "Repo"), &BytesN::random(&env), &oracle,
            &0_1000000, &4, &ONE,
        );
        let client = pool::Client::new(&env, &pool);
        let collateral = |c_factor, decimals| ReserveConfig {
            c_factor, decimals, ..default_reserve_config()
        };
        let cash = ReserveConfig {
            c_factor: 0, l_factor: 1_0000000, util: 0_0100000,
            r_base: blend_rate, r_one: 0, r_two: 0, r_three: 0, reactivity: 0,
            ..default_reserve_config()
        };
        for (asset, config) in [
            (&treasury, collateral(0_9700000, 7)),
            (&usdy, collateral(0_9700000, 7)),
            (&cetes, collateral(0_9200000, 7)),
            (&dejtrsy, collateral(0_9700000, 6)),
            (&usdc, cash.clone()),
            (&eurc, cash),
        ] {
            client.queue_set_reserve(asset, &config);
            client.set_reserve(asset);
        }
        blend.backstop.deposit(&admin, &pool, &(50_000 * ONE));
        client.set_status(&3);
        assert_eq!(client.update_status(), 1);

        for token in [&usdc, &eurc] {
            StellarAssetClient::new(&env, token).mint(&lender, &liquidity);
            client.submit(&lender, &lender, &lender, &vec![
                &env, Request { request_type: 0, address: token.clone(), amount: liquidity },
            ]);
            StellarAssetClient::new(&env, token).mint(&borrower, &(1_000 * ONE));
            StellarAssetClient::new(&env, token).mint(&buyer, &(50_000 * ONE));
        }
        for token in [&treasury, &usdy] {
            StellarAssetClient::new(&env, token).mint(&borrower, &(20_000 * ONE));
        }
        StellarAssetClient::new(&env, &cetes).mint(&borrower, &(400_000 * ONE));
        SixDecimalTokenClient::new(&env, &dejtrsy).mint(&borrower, &20_000_000_000);

        let config = Config {
            pool: pool.clone(),
            position_wasm: env.deployer().upload_contract_wasm(POSITION_WASM),
            default_bonus_bps: 100,
            grace: DAY,
        };
        let mut pairs = vec![&env];
        // Collateral, haircut for USDC, haircut for EURC, lowest and highest price.
        for (collateral, usd, eur, min_price, max_price) in [
            (&treasury, 500, 1_200, ONE / 2, 2 * ONE),
            (&usdy, 500, 1_200, ONE / 2, 2 * ONE),
            (&dejtrsy, 500, 1_200, ONE / 2, 2 * ONE),
            (&cetes, 1_200, 0, ONE / 50, ONE / 5), // USDC only
        ] {
            for (cash, min_haircut_bps) in [(&usdc, usd), (&eurc, eur)] {
                if min_haircut_bps > 0 {
                    pairs.push_back(Pair {
                        collateral: collateral.clone(),
                        cash: cash.clone(),
                        min_haircut_bps,
                        rate_bps: 500,
                        min_price,
                        max_price,
                    });
                }
            }
        }
        let market = env.register(RepoMarket, (config, pairs));
        let s = Self {
            env, pool, oracle, treasury, usdy, cetes, dejtrsy, usdc, eurc, market, lender, borrower,
            buyer,
        };
        s.set_price(ONE);
        s
    }

    fn market(&self) -> RepoMarketClient<'_> {
        RepoMarketClient::new(&self.env, &self.market)
    }
    fn pool(&self) -> pool::Client<'_> {
        pool::Client::new(&self.env, &self.pool)
    }
    fn balance(&self, token: &Address, owner: &Address) -> i128 {
        TokenClient::new(&self.env, token).balance(owner)
    }
    fn terms(&self) -> Terms {
        Terms {
            collateral: self.treasury.clone(),
            cash: self.usdc.clone(),
            quantity: 10_000 * ONE,
            haircut_bps: 500,
            term: 30 * DAY,
        }
    }
    fn open(&self) -> u64 {
        self.market().open_repo(&self.borrower, &self.terms(), &0)
    }
    /// Set the main treasury's price and refresh all others.
    fn set_price(&self, price: i128) {
        let oracle = MockOracleClient::new(&self.env, &self.oracle);
        for (token, price) in [
            (&self.treasury, price),
            (&self.usdy, 1_1600000),
            (&self.dejtrsy, 1_0300000),
            (&self.cetes, 0_0600000),
            (&self.usdc, ONE),
            (&self.eurc, 1_0600000),
        ] {
            oracle.set(token, &price);
        }
    }
    /// Move to a time and refresh prices at $1.
    fn warp(&self, time: u64) {
        self.env.ledger().set_timestamp(time);
        self.set_price(ONE);
    }
    /// The most a repo can cost to close right now.
    fn max_payment(&self, id: &u64) -> i128 {
        self.market().get_repo(id).repurchase_price.max(self.market().get_debt(id))
    }
    fn assert_position_empty(&self, id: u64) {
        let p = self.pool().get_positions(&self.market().get_repo(&id).position);
        assert!(p.liabilities.is_empty() && p.collateral.is_empty() && p.supply.is_empty());
    }
}

#[test]
fn open_and_repurchase() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let q = s.market().quote(&s.terms());
    assert_eq!(q.principal, 9_500 * ONE);
    assert_eq!(q.repurchase_price, 95_390_410_959); // 9,500 + 5% for 30 days

    let id = s.open();
    let repo = s.market().get_repo(&id);
    // The cash comes from Blend and the collateral sits in Blend.
    assert_eq!(s.balance(&s.usdc, &s.pool), 90_500 * ONE);
    assert_eq!(s.balance(&s.treasury, &s.pool), 10_000 * ONE);
    assert_eq!(s.balance(&s.usdc, &s.borrower), 10_500 * ONE);
    assert_eq!(s.balance(&s.treasury, &s.market), 0);
    assert!(s.pool().get_positions(&s.borrower).liabilities.is_empty());

    s.warp(repo.maturity);
    let debt = s.market().get_debt(&id);
    assert!(debt > 9_500 * ONE && debt < q.repurchase_price);
    assert_eq!(s.market().repurchase(&id, &s.max_payment(&id)), q.repurchase_price);

    assert_eq!(s.balance(&s.treasury, &s.borrower), 20_000 * ONE);
    assert_eq!(s.balance(&s.usdc, &s.borrower), 10_500 * ONE - q.repurchase_price);
    assert_eq!(s.balance(&s.usdc, &s.market), q.repurchase_price - debt);
    assert_eq!(s.balance(&s.usdc, &repo.position), 0);
    s.assert_position_empty(id);
    assert_eq!(s.market().get_repo(&id).status, Status::Repurchased);
    assert_eq!(s.market().try_repurchase(&id, &s.max_payment(&id)), Err(Ok(Error::NotActive.into())));
}

/// Without blanket auth mocking: only the borrower's own signature is provided.
#[test]
fn borrower_signature_is_enough() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let (terms, qty) = (s.terms(), s.terms().quantity);
    s.env.set_auths(&[]);
    assert!(s.market().try_open_repo(&s.borrower, &terms, &0).is_err());

    let id = s.market().mock_auths(&[MockAuth {
        address: &s.borrower,
        invoke: &MockAuthInvoke {
            contract: &s.market,
            fn_name: "open_repo",
            args: (&s.borrower, &terms, 0i128).into_val(&s.env),
            sub_invokes: &[MockAuthInvoke {
                contract: &s.treasury,
                fn_name: "transfer",
                args: (&s.borrower, &s.market, qty).into_val(&s.env),
                sub_invokes: &[],
            }],
        },
    }]).open_repo(&s.borrower, &terms, &0);

    s.env.set_auths(&[]);
    assert!(s.market().try_repurchase(&id, &s.max_payment(&id)).is_err());
    let repo = s.market().get_repo(&id);
    // Nobody can drive the position except the market.
    let position = PositionClient::new(&s.env, &repo.position);
    assert!(position.try_close(&s.treasury, &s.usdc, &0, &s.buyer).is_err());

    s.market().mock_auths(&[MockAuth {
        address: &s.borrower,
        invoke: &MockAuthInvoke {
            contract: &s.market,
            fn_name: "repurchase",
            args: (id, repo.repurchase_price).into_val(&s.env),
            sub_invokes: &[MockAuthInvoke {
                contract: &s.usdc,
                fn_name: "transfer",
                args: (&s.borrower, &s.market, repo.repurchase_price).into_val(&s.env),
                sub_invokes: &[],
            }],
        },
    }]).repurchase(&id, &s.max_payment(&id));
    s.assert_position_empty(id);
}

#[test]
fn default_pays_buyer_and_returns_the_rest() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    let repo = s.market().get_repo(&id);
    s.warp(repo.deadline - 1);
    assert_eq!(
        s.market().try_settle_default(&id, &s.buyer, &s.max_payment(&id), &0),
        Err(Ok(Error::NotInDefault.into()))
    );
    s.warp(repo.deadline);
    assert_eq!(s.market().try_repurchase(&id, &s.max_payment(&id)), Err(Ok(Error::PastDeadline.into())));

    let bought = s.market().settle_default(&id, &s.buyer, &s.max_payment(&id), &0);
    assert_eq!(bought, repo.repurchase_price * 101 / 100);
    assert_eq!(s.balance(&s.treasury, &s.buyer), bought);
    assert_eq!(s.balance(&s.treasury, &s.borrower), 20_000 * ONE - bought);
    assert_eq!(s.balance(&s.usdc, &s.buyer), 50_000 * ONE - repo.repurchase_price);
    assert_eq!(s.balance(&s.treasury, &s.market), 0);
    s.assert_position_empty(id);
    assert_eq!(s.market().get_repo(&id).status, Status::Defaulted);
}

/// Blend charges 10% while the repo charges 5%.
#[test]
fn market_cash_covers_rate_gap_first() {
    for funded in [true, false] {
        let s = Setup::new(0_1000000, 100_000 * ONE);
        let id = s.open();
        let repo = s.market().get_repo(&id);
        if funded {
            StellarAssetClient::new(&s.env, &s.usdc).mint(&s.market, &(100 * ONE));
        }
        s.warp(repo.maturity);
        let debt = s.market().get_debt(&id);
        assert!(debt > repo.repurchase_price);
        let paid = s.market().repurchase(&id, &s.max_payment(&id));
        assert_eq!(paid, if funded { repo.repurchase_price } else { debt });
        s.assert_position_empty(id);
    }
}

#[test]
fn repos_have_separate_positions() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let (a, b) = (s.open(), s.open());
    let (ra, rb) = (s.market().get_repo(&a), s.market().get_repo(&b));
    assert_ne!(ra.position, rb.position);
    let before = s.pool().get_positions(&rb.position);
    s.market().repurchase(&a, &s.max_payment(&a));
    s.assert_position_empty(a);
    let after = s.pool().get_positions(&rb.position);
    assert_eq!(before.collateral, after.collateral);
    assert_eq!(before.liabilities, after.liabilities);
}

/// Start a Blend liquidation of the repo and have a keeper fill `percent` of it.
fn liquidate(s: &Setup, repo: &Repo, percent: i128) {
    liquidate_at(s, repo, percent, 9_700_000, 201); // $0.97: below Blend's requirement
}

/// Blend auctions offer more collateral until block 200, then ask for less debt.
fn liquidate_at(s: &Setup, repo: &Repo, percent: i128, price: i128, blocks: u32) {
    s.set_price(price);
    s.pool().new_auction(
        &0, &repo.position, &vec![&s.env, s.usdc.clone()], &vec![&s.env, s.treasury.clone()], &100,
    );
    if percent == 0 {
        return;
    }
    s.env.ledger().set_sequence_number(1_000 + blocks);
    let keeper = Address::generate(&s.env);
    StellarAssetClient::new(&s.env, &s.usdc).mint(&keeper, &(20_000 * ONE));
    s.pool().submit(&keeper, &keeper, &keeper, &vec![
        &s.env,
        Request { request_type: 6, address: repo.position.clone(), amount: percent },
        Request { request_type: 5, address: s.usdc.clone(), amount: 15_000 * ONE },
    ]);
}

#[test]
fn partial_blend_liquidation_shrinks_the_repo() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    let repo = s.market().get_repo(&id);
    liquidate(&s, &repo, 50);

    let paid = s.market().repurchase(&id, &s.max_payment(&id));
    assert!((paid - repo.repurchase_price / 2).abs() <= 2, "{paid}");
    let returned = s.balance(&s.treasury, &s.borrower) - 10_000 * ONE;
    assert!(returned > 4_000 * ONE && returned < 6_000 * ONE, "{returned}");
    s.assert_position_empty(id);
}

#[test]
fn full_blend_liquidation_leaves_nothing_to_pay() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    liquidate(&s, &s.market().get_repo(&id), 100);
    assert_eq!(s.market().get_debt(&id), 0);
    assert_eq!(s.market().repurchase(&id, &s.max_payment(&id)), 0);
    s.assert_position_empty(id);
}

#[test]
fn repurchase_cancels_a_running_liquidation() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    let repo = s.market().get_repo(&id);
    liquidate(&s, &repo, 0);
    assert_eq!(s.market().repurchase(&id, &s.max_payment(&id)), repo.repurchase_price);
    assert!(s.pool().try_get_auction(&0, &repo.position).is_err());
    assert_eq!(s.balance(&s.treasury, &s.borrower), 20_000 * ONE);
    s.assert_position_empty(id);
}

#[test]
fn empty_pool_blocks_new_repos() {
    let s = Setup::new(0_0400000, 5_000 * ONE);
    assert!(s.market().try_open_repo(&s.borrower, &s.terms(), &0).is_err());
    assert_eq!(s.balance(&s.treasury, &s.borrower), 20_000 * ONE);
}

#[test]
fn bad_terms_and_prices_are_rejected() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let m = s.market();
    for terms in [
        Terms { quantity: 0, ..s.terms() },
        Terms { haircut_bps: 499, ..s.terms() },
        Terms { haircut_bps: 10_000, ..s.terms() },
        Terms { term: 0, ..s.terms() },
    ] {
        assert_eq!(m.try_quote(&terms), Err(Ok(Error::InvalidTerms.into())));
    }
    assert_eq!(
        m.try_open_repo(&s.borrower, &s.terms(), &(9_500 * ONE + 1)),
        Err(Ok(Error::SlippageExceeded.into()))
    );
    s.set_price(100 * ONE); // a manipulated price must not unlock cash
    assert_eq!(m.try_quote(&s.terms()), Err(Ok(Error::InvalidPrice.into())));
    s.set_price(ONE);
    s.env.ledger().set_timestamp(START + MAX_PRICE_AGE + 1);
    assert_eq!(m.try_quote(&s.terms()), Err(Ok(Error::InvalidPrice.into())));
}

#[test]
fn lender_earns_interest_from_blend() {
    let s = Setup::new(0_0400000, 100_000 * ONE);
    let id = s.open();
    s.warp(s.market().get_repo(&id).maturity);
    s.market().repurchase(&id, &s.max_payment(&id));
    s.pool().submit(&s.lender, &s.lender, &s.lender, &vec![
        &s.env, Request { request_type: 1, address: s.usdc.clone(), amount: 200_000 * ONE },
    ]);
    assert!(s.balance(&s.usdc, &s.lender) > 100_000 * ONE);
}
