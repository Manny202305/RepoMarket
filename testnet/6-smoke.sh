#!/usr/bin/env bash
# Check the deployment with small repos. Takes a few minutes.
source "$(dirname "$0")/lib.sh"
say "6. Checks"
market=$(addr market) pool=$(addr pool) failed=0
trap '"$TESTNET_DIR/price.sh" reset' EXIT
"$TESTNET_DIR/price.sh" reset

check() {
  if [ "$2" = "$3" ]; then say "  PASS  $1"; else say "  FAIL  $1: expected $2, got $3"; failed=1; fi
}
# expect_error <label> <text in the error> command...
expect_error() {
  local label=$1 text=$2 result
  shift 2
  if result=$("$@" 2>&1); then result="success"; fi
  case $result in *"$text"*) say "  PASS  $label" ;; *) say "  FAIL  $label: $result"; failed=1 ;; esac
}
check_empty() {
  check "$1" 0 "$(view "$pool" get_positions --address "$(position_of "$2")" | jq '[.[] | length] | add')"
}

check "seven pairs are listed" 7 "$(view "$market" get_pairs | jq length)"

while read -r collateral cash haircut _; do
  price=$(( $(units "$(price_of "$collateral")") * ONE / $(units "$(price_of "$cash")") ))
  expected=$(( 1000 * price * (10000 - haircut) / 10000 ))
  quote=$(view "$market" quote --terms "$(terms "$collateral" "$cash" 1000 "$haircut" $((30 * DAY)))")
  check "quote: 1,000 $collateral to $cash" "$expected" "$(jq -r .principal <<< "$quote")"
done <<< "$PAIRS"

expect_error "CETES to EURC is rejected" "#9)" \
  view "$market" quote --terms "$(terms CETES EURC 1000 1200 "$DAY")"
expect_error "a haircut below the minimum is rejected" "#2)" \
  view "$market" quote --terms "$(terms USTRY USDC 1000 499 "$DAY")"

for pair in "USDC 500" "EURC 1200"; do
  read -r cash haircut <<< "$pair"
  before=$(balance USTRY borrower)
  id=$(open_repo USTRY "$cash" 1000 "$haircut" $((30 * DAY)))
  check "repo $id to $cash: collateral left the borrower" $((before - 1000 * ONE)) "$(balance USTRY borrower)"
  buy_back "$id" >/dev/null
  check "repo $id to $cash: buyback returned all collateral" "$before" "$(balance USTRY borrower)"
  check_empty "repo $id to $cash: nothing left in Blend" "$id"
done

id=$(open_repo USTRY USDC 1000 500 120)
expect_error "repo $id cannot be settled early" "#8)" settle "$id"
say "  Waiting about 4 minutes for repo $id to default..."
before=$(balance USTRY buyer)
received=$(settle_when_due "$id")
check "repo $id: the buyer received the collateral" $((before + received)) "$(balance USTRY buyer)"
check "repo $id is marked as defaulted" Defaulted "$(view "$market" get_repo --id "$id" | jq -r '.status | if type == "array" then .[0] else . end')"
check_empty "repo $id: nothing left in Blend" "$id"

id=$(open_repo USTRY USDC 1000 500 $((30 * DAY)))
position=$(position_of "$id")
"$TESTNET_DIR/price.sh" USTRY 0.97
if start_auction "$id" USTRY USDC >/dev/null; then say "  PASS  repo $id: a liquidation starts at \$0.97"; else say "  FAIL  repo $id: no liquidation"; failed=1; fi
buy_back "$id" >/dev/null
expect_error "repo $id: buying back cancelled the liquidation" "Error(" \
  view "$pool" get_auction --auction_type 0 --user "$position"
check_empty "repo $id: nothing left in Blend" "$id"

[ $failed -eq 0 ] || fail "Some checks failed."
say "All checks passed."
