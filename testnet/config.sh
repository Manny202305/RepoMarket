# Settings for the testnet deployment. Values match the local tests, except the grace period.
NETWORK=testnet
RUN=1                        # Change after a testnet reset to get fresh contract addresses.
KEY_PREFIX=repo-testnet      # Keys are stored by the Stellar CLI, not in this project.

ONE=10000000                 # Every mock token uses 7 decimals.
DAY=86400

CASH="USDC EURC"
COLLATERAL="USTRY USDY deJTRSY CETES"
POOL_TOKENS="$COLLATERAL $CASH"   # Also the price order in the mock oracle.

price_of() {
  case $1 in
    USTRY) echo 1.00 ;; USDY) echo 1.16 ;; deJTRSY) echo 1.03 ;; CETES) echo 0.06 ;;
    USDC) echo 1.00 ;; EURC) echo 1.06 ;;
    *) fail "Unknown token: $1" ;;
  esac
}

# Share of a collateral token's value Blend lends against, 7 decimals.
collateral_factor() { [ "$1" = CETES ] && echo 9200000 || echo 9700000; }

# collateral, cash, minimum haircut (bps), lowest price, highest price (7 decimals)
PAIRS="USTRY USDC 500 5000000 20000000
USTRY EURC 1200 5000000 20000000
USDY USDC 500 5000000 20000000
USDY EURC 1200 5000000 20000000
deJTRSY USDC 500 5000000 20000000
deJTRSY EURC 1200 5000000 20000000
CETES USDC 1200 200000 2000000"

BLEND_RATE=400000            # Flat 4% a year, 7 decimals.
REPO_RATE_BPS=500
DEFAULT_BONUS_BPS=100
GRACE=120                    # Seconds. The local tests use 1 day.

LENDER_SUPPLY=100000         # Of each stablecoin.
BACKSTOP_DEPOSIT=50000       # BLND:USDC pool tokens.
KEEP_ALIVE_LEDGERS=518400    # About 30 days.
