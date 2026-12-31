# Repo market on Blend

Turn tokenized Treasuries into stablecoins for a fixed term, then buy them back at a price agreed on day one.

This is a repo-style market on Stellar. [Blend](https://docs.blend.capital/) holds the collateral, lends the stablecoins and runs liquidations. Our contracts add what a repo needs on top: a haircut, a fixed repurchase price, a maturity date and a default process.

> **Status:** hackathon prototype. It runs on Stellar testnet and in local tests against Blend's real v2 contract code, with mock tokens and a mock price oracle. It is not audited.

![Architecture diagram](docs/architecture.png)

## Why

Holders of tokenized Treasuries often need cash without wanting to sell. In traditional finance, repo solves this. On Stellar, a holder can borrow from a lending pool, but at a floating rate with no end date. This project adds fixed terms while using Blend's existing liquidity.

## How it works

Example: 10,000 Treasury tokens at $1, a 5% haircut, a 5% yearly rate and a 30-day term.

1. **Open.** The borrower locks 10,000 tokens and receives 9,500 USDC from Blend. The repurchase price is set at 9,539.04 USDC.
2. **Close.** The repo ends in one of three ways:

| Ending | When | What happens |
|---|---|---|
| Buyback | Before the deadline | The borrower pays 9,539.04 USDC and gets all 10,000 tokens back |
| Default | After maturity plus a grace period | Anyone can pay the debt for collateral of equal value plus a 1% bonus. The borrower gets the rest |
| Liquidation | Collateral value falls too far | Blend auctions some or all of the collateral. The borrower owes only for what is left |

The repo rate is set above Blend's expected borrow rate. The market keeps the difference and uses it to cover the gap if Blend's rate rises.

## Supported assets

A borrower picks one approved pair of collateral and stablecoin per repo. The local suite uses mock versions of these:

| Collateral | Borrow USDC | Borrow EURC |
|---|---|---|
| USTRY (US Treasuries) | 5% haircut | 12% haircut |
| USDY (Treasury-backed note) | 5% haircut | 12% haircut |
| deJTRSY (US Treasury fund) | 5% haircut | 12% haircut |
| CETES (Mexican government debt) | 12% haircut | Not offered |

Haircuts are larger when the collateral and the debt are in different currencies, because the exchange rate can move against the borrower. These values are test settings, not risk advice.

Each pair has its own minimum haircut, repo rate and accepted price range. Tokens can have different decimals. The list is fixed at deployment, and the Blend pool must list every token in it.

## Contracts

| Contract | Role |
|---|---|
| [`contracts/market`](contracts/market/src/lib.rs) | What users call. Stores each repo and enforces its terms |
| [`contracts/position`](contracts/position/src/lib.rs) | Deployed once per repo to hold its Blend position, so one repo cannot affect another's health |

### Market interface

```rust
fn quote(env: Env, terms: Terms) -> Quote;
fn open_repo(env: Env, borrower: Address, terms: Terms, min_cash: i128) -> u64;
fn repurchase(env: Env, id: u64, max_payment: i128) -> i128;
fn settle_default(env: Env, id: u64, buyer: Address, max_payment: i128, min_collateral: i128) -> i128;

fn get_repo(env: Env, id: u64) -> Repo;
fn get_debt(env: Env, id: u64) -> i128;
fn get_config(env: Env) -> Config;
fn get_pairs(env: Env) -> Vec<Pair>;
```

```rust
struct Terms {
    collateral: Address,
    cash: Address,    // stablecoin to borrow
    quantity: i128,   // collateral tokens, in their smallest unit
    haircut_bps: u32, // 500 = 5%
    term: u64,        // seconds until maturity
}
```

`min_cash` and `min_collateral` cancel the transaction if the caller would receive less.

The grace period and default bonus apply to every pair and are also fixed at deployment.

## Run it

You need `make` and [Rust with rustup](https://rustup.rs). The Rust version and WASM target are pinned in `rust-toolchain.toml`.

```bash
make demo   # print every pair, then a buyback, a default and a liquidation, step by step
make test   # build the contracts and run all tests
make build  # build the WASM files only
```

The 30 tests cover every pair, all three endings, exchange rate moves, missing signatures, stale and out-of-range prices, an empty pool, bad debt, and many repos open at once.

## Web page

```bash
make web    # then open http://localhost:8080
```

Pick a pair, get a live quote, open a repo and buy it back on testnet. Connect [Freighter](https://www.freighter.app) set to Testnet, or use the demo wallet, which keeps a throwaway testnet key in your browser. "Get test tokens" funds either one.

The page in [`web/`](web) is plain HTML, CSS and JavaScript with no build step. The Stellar libraries in `web/vendor/` are the official `@stellar/stellar-sdk` 17.5.0 and `@stellar/freighter-api` 6.0.2 builds. To host it, run `make web` once so the contract addresses are copied in, then upload the `web` folder to any static host.

## Testnet

Live since 30 December 2026:

| Contract | Address |
|---|---|
| Repo market | [`CDV46RLJNW67IWXCQHGDEXJ7PADLSAENO6FSZ4S2GQ3R3DE74REA3SFX`](https://stellar.expert/explorer/testnet/contract/CDV46RLJNW67IWXCQHGDEXJ7PADLSAENO6FSZ4S2GQ3R3DE74REA3SFX) |
| Blend pool (our own copy of Blend) | [`CDV4BVKRYLEGGFQYGDGPKM6K6GG6L3E446CKIPW3VOYTXPRLYM5BWALX`](https://stellar.expert/explorer/testnet/contract/CDV4BVKRYLEGGFQYGDGPKM6K6GG6L3E446CKIPW3VOYTXPRLYM5BWALX) |
| Mock oracle | [`CCRNIG6WVLKPRLUNY4LPJRAW2U5JOZNC32BO3T4V7UXRN3GV5RHREQEM`](https://stellar.expert/explorer/testnet/contract/CCRNIG6WVLKPRLUNY4LPJRAW2U5JOZNC32BO3T4V7UXRN3GV5RHREQEM) |

Example transactions: [open a repo](https://stellar.expert/explorer/testnet/tx/8a83dc8408a7b764763fe5413a55d38fa7cd8be58f9f9904f14db6e1187c4c0d), [buy it back](https://stellar.expert/explorer/testnet/tx/c929cab4701985691d40d4e047fa5a64604df8b98913e6bea1ea6c27b1a3272c), [settle a default](https://stellar.expert/explorer/testnet/tx/1065ec6e1c5e7379c33fff067338c609cf627bf72e44b42ae9389b59f0c4987c), [start a liquidation](https://stellar.expert/explorer/testnet/tx/bcfc699f56777ee1a719bf2846618b697e9827949b57235024cb378cc0208d79). Every address is in [`testnet/addresses.json`](testnet/addresses.json).

The scripts in [`testnet/`](testnet) deploy mock tokens, a mock oracle, our own copy of Blend and the repo market. They need the Stellar CLI and `jq`. Running them creates public testnet accounts and contracts, and stores test keys with the Stellar CLI on your computer.

```bash
for script in testnet/[1-7]-*.sh; do "$script" || break; done
testnet/demo.sh buyback    # or: default, liquidation
```

If a script stops, run it again and it continues where it left off. See the [plan](docs/testnet-plan.md) for details.

The live contracts belong to the original deployer's keys. To deploy your own copy, delete `testnet/addresses.json` first, then run the scripts and `make web`. The web page works with the live contracts without any keys.

## Current limits

- **Testnet only, with mock tokens and prices.**
- **The page covers borrowers only.** Lending, settling defaults and liquidations use the scripts.
- **The price is not fully guaranteed.** If Blend's interest exceeds the fixed price and the market's balance of that stablecoin runs out, the borrower pays the rest.
- **Little room before liquidation.** With the test settings for US Treasuries and USDC (5% haircut, 97% collateral factor), a price drop of about 2% allows liquidation. Borrowers cannot add collateral yet.
- **Early buyback costs the full price.** There is no interest discount.
- **Market earnings cannot be withdrawn** yet.
- **Underwater defaults rely on Blend.** If collateral is worth less than the debt, buyers have no reason to settle, so closing depends on Blend's liquidation.
- **The price range check covers only our market.** Anyone can borrow from a Blend pool directly, so a public pool also needs an oracle that resists price manipulation.
- **Each stablecoin needs its own lenders.** USDC deposits cannot fund EURC repos.
- **One collateral token per repo.** Borrowers cannot combine several.
- **Restricted tokens are not supported.** Funds that approve each wallet would have to approve every position contract.
- **Prices must be under an hour old** to open a repo or settle a default. Some funds update less often.
- **This is secured lending with repo terms.** Unlike a traditional repo, legal title to the collateral does not pass to the lender.

## What's next

1. Collateral top-ups and withdrawal of market earnings
2. A manipulation-resistant oracle for the whole pool
3. More stablecoins and collateral, such as tokenized money market funds
4. Pooled trade receivables, so businesses can borrow against unpaid invoices
