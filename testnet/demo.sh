#!/usr/bin/env bash
# Show one ending of a repo. Usage: demo.sh buyback|default|liquidation
source "$(dirname "$0")/lib.sh"
market=$(addr market)
pause() { [ ! -t 0 ] || read -r -p "  Press Return to continue..."; }
wallet() { echo "  Borrower holds $(show "$(balance USTRY borrower)") mUSTRY and $(show "$(balance USDC borrower)") mUSDC"; }
open_demo() {
  local quote
  wallet
  quote=$(view "$market" quote --terms "$(terms USTRY USDC 10000 500 "$1")")
  echo "  Quote for 10,000 mUSTRY: $(show "$(jq -r .principal <<< "$quote")") mUSDC now, buy back for $(show "$(jq -r .repurchase_price <<< "$quote")")"
  pause
  id=$(open_repo USTRY USDC 10000 500 "$1")
  echo "  Opened repo $id"
  wallet
  pause
}

case ${1:-} in
  buyback)
    echo "BUYBACK: a 30-day repo, bought back early"
    open_demo $((30 * DAY))
    paid=$(buy_back "$id")
    echo "  Paid $(show "$paid") mUSDC and got the collateral back"
    wallet ;;
  default)
    echo "DEFAULT: a 2-minute repo the borrower never buys back"
    open_demo 120
    echo "  Waiting for the deadline..."
    received=$(settle_when_due "$id")
    echo "  A buyer paid the debt and received $(show "$received") mUSTRY. The rest went to the borrower."
    wallet ;;
  liquidation)
    echo "LIQUIDATION: the Treasury price drops"
    trap '"$TESTNET_DIR/price.sh" reset' EXIT
    "$TESTNET_DIR/price.sh" reset
    open_demo $((30 * DAY))
    "$TESTNET_DIR/price.sh" USTRY 0.97
    start_auction "$id" USTRY USDC >/dev/null
    echo "  Blend is now auctioning repo $id's collateral"
    pause
    buy_back "$id" >/dev/null
    echo "  The borrower bought it back, which cancelled the auction"
    wallet ;;
  *) fail "Usage: demo.sh buyback|default|liquidation" ;;
esac
echo "  See it on https://stellar.expert/explorer/testnet/contract/$market"
