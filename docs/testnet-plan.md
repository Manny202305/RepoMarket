# Testnet plan

Goal: run every ending of a repo on Stellar testnet with real transactions, using mock tokens and a mock oracle. The scripts are in [`testnet/`](../testnet). 

**Status: deployed on 30 December 2026.** All 23 checks pass on testnet. The first live run found a bug the local tests had missed: a payment signature became invalid when Blend's interest grew before the transaction landed. Callers now sign for a maximum payment and get the unused part back. The earlier market contract is abandoned, with one small mock repo still open in it.

## Decision: deploy our own copy of Blend

Blend is live on testnet, but a pool cannot lend until its backstop (insurance deposit) passes a threshold. At testnet balances on 30 December 2026, that was about 20,900 BLND:USDC pool tokens, or roughly 166,000 BLND and 13,000 USDC. We cannot mint those tokens.

Instead, we deploy the Blend contracts bundled in `blend-contract-sdk`, with our own mock BLND and USDC. The bundled pool WASM has the same hash as the one listed in Blend's testnet deployment. Say in the demo that this is our own instance.

If we can get enough test tokens from the Blend team, skip step 3 and use their factory and backstop.

## Accounts

Created with the Stellar CLI and funded by Friendbot. Keys stay in the CLI's own storage, never in this repository.

| Account | Role | Needs |
|---|---|---|
| `issuer` | Issues the mock tokens. Separate because a Stellar issuer cannot hold its own token | XLM |
| `deployer` | Deploys everything, administers the pool and oracle, funds the backstop | Mock BLND and USDC |
| `lender` | Supplies the pool | 100,000 USDC and 100,000 EURC |
| `borrower` | Opens repos | Each treasury, plus some USDC and EURC to pay interest |
| `buyer` | Settles defaults and fills liquidations | 50,000 USDC and 50,000 EURC |

Every account except `issuer` needs a trustline for each token they hold.

## Contracts to deploy

| Contract | Source |
|---|---|
| 7 mock tokens: BLND, USDC, EURC, USTRY, USDY, deJTRSY, CETES | Stellar assets issued by `issuer`, with their asset contracts |
| Mock oracle | Blend's `oraclemock`, saved as `testnet/oracle.wasm` (from blend-utils, MIT license) |
| Comet, emitter, backstop, pool factory, pool code | WASM files in `blend-contract-sdk` |
| Repo pool | Created through our pool factory |
| Position code | `repo_position.wasm`, uploaded only |
| Market | `repo_market.wasm` |

Give the mock tokens clear names, such as `mUSTRY`, so nobody mistakes them for real ones. All use 7 decimals on testnet. The 6-decimal case is covered by local tests.

## Steps

1. **Accounts.** Create and fund the five accounts.
2. **Tokens and oracle.** Issue the tokens, deploy their contracts, add trustlines and mint balances. Deploy the oracle, call `set_data` with the token list, then `set_price_stable` with prices in the same order.
3. **Blend.**
   1. Upload the pool code.
   2. Work out the emitter, backstop and factory addresses from fixed salts, because these contracts refer to each other.
   3. Deploy Comet and create the BLND:USDC pool.
   4. Deploy the emitter, backstop and factory at those addresses, then initialize the emitter.
4. **Pool.**
   1. Create the pool with our oracle and `max_positions` of 4. The oracle cannot be changed later.
   2. Add all six tokens **before** activating it. Adding one to a live pool takes 7 days.
   3. Deposit 50,000 backstop tokens, set the status to 3, then call `update_status`. It must return 1 (active).
   4. Supply USDC and EURC from `lender`.
5. **Market.** Upload the position code, then deploy the market with its config and seven pairs.
6. **Smoke test.** Run the checks below.

### Settings

| Token | Mock price | Collateral factor | Haircut for USDC | Haircut for EURC |
|---|---|---|---|---|
| USTRY | $1.00 | 97% | 5% | 12% |
| USDY | $1.16 | 97% | 5% | 12% |
| deJTRSY | $1.03 | 97% | 5% | 12% |
| CETES | $0.06 | 92% | 12% | Not offered |

USDC is $1.00 and EURC is $1.06. Blend charges a flat 4%, the repo rate is 5% and the default bonus is 1%. These match the local tests. The one change is the grace period: **2 minutes instead of 1 day**, so a default can happen live.

## Scripts

All in `testnet/`, using the Stellar CLI. Node.js is not needed.

| Script | Does |
|---|---|
| `config.sh` | Network, prices and settings in one place |
| `lib.sh` | Shared helpers |
| `1-accounts.sh` | Step 1 |
| `2-tokens.sh` | Step 2 |
| `3-blend.sh` | Step 3 |
| `4-pool.sh` | Step 4 |
| `5-market.sh` | Step 5 |
| `6-smoke.sh` | Runs the checks and prints pass or fail |
| `7-faucet.sh` | Sells mock tokens for almost no test XLM, so anyone can try the page |
| `price.sh` | Changes a mock price during a demo |
| `demo.sh` | Runs one demo with pauses: `buyback`, `default` or `liquidation` |

Each script saves addresses to `testnet/addresses.json` and skips finished work, so it can resume after a failure. Testnet is reset from time to time, so a full run from scratch must also work.

## Checks

- [x] `get_pairs` returns seven pairs, and `quote` matches `make demo`
- [x] USTRY to USDC: open, then buy back. The borrower gets all collateral back
- [x] USTRY to EURC: open and buy back
- [x] 2-minute repo: `settle_default` fails before the deadline and works after it
- [x] USTRY price set to $0.97: a Blend liquidation can start, and buying back cancels it
- [x] CETES to EURC is rejected
- [x] The position has no collateral or debt left after each ending

## Demo

1. **Buyback.** Open a 30-day repo and buy it back right away. The full price applies early, so this shows 9,500 USDC out and 9,539.04 USDC back without waiting.
2. **Default.** Open a 2-minute repo, wait 4 minutes, then settle it as `buyer`. Interest on 2 minutes is close to zero.
3. **Liquidation.** Drop the USTRY price to $0.97 and start an auction. The offer to liquidators improves for about 200 ledgers (around 17 minutes), so start it before presenting, or show the borrower cancelling it by buying back.

## Costs and limits

Fees charged on testnet for 1,000-token repos:

| Action | Fee |
|---|---|
| Open a repo (2 minutes or 30 days) | 0.14 to 0.28 XLM |
| Buy back | 0.02 to 0.04 XLM |
| Settle a default | 0.02 XLM |

Each uses about 7 to 9 million instructions. The testnet limit is 400 million per transaction. Mainnet fees may differ.

## Risks

| Risk | Plan |
|---|---|
| Contract code expires after about 7 days without rent | `5-market.sh` extends the market, position and pool code by about 30 days |
| Blend setup fails partway | Scripts resume from saved addresses |
| Testnet is down or reset during the demo | Record a video, and keep `make demo` ready |
| Prices look real | Label tokens and oracle as mocks everywhere |

## Not included

Real tokens, real price feeds, a front end and mainnet. For mainnet, the pool also needs an oracle with price limits, because anyone can borrow from a Blend pool directly.
