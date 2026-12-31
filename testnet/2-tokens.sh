#!/usr/bin/env bash
# Create the mock tokens, hand them out, and set up the mock oracle.
source "$(dirname "$0")/lib.sh"
say "2. Tokens and oracle"
issuer=$(addr issuer)

for token in BLND $POOL_TOKENS; do
  if [ -n "$(saved "$token")" ]; then say "  skip  token m$token"; continue; fi
  asset="m$token:$issuer"
  id=$(cli contract id asset --asset "$asset" --network "$NETWORK")
  # It may already exist if an earlier run stopped here.
  if ! view "$id" decimals >/dev/null 2>&1; then
    cli contract asset deploy --asset "$asset" --source "$(key issuer)" --network "$NETWORK" >/dev/null
  fi
  save "$token" "$id"
  say "  done  token m$token $id"
done

# give <account> <token> <amount>: add a trustline, then mint.
give() {
  once "$1 trusts m$2" cli tx new change-trust --line "m$2:$issuer" \
    --source "$(key "$1")" --network "$NETWORK"
  once "$1 gets $3 m$2" call issuer "$(addr "$2")" mint --to "$(addr "$1")" --amount "$(units "$3")"
}
give deployer BLND 2001000
give deployer USDC 50025
for token in $CASH; do
  give lender "$token" "$LENDER_SUPPLY"
  give borrower "$token" 5000
  give buyer "$token" 50000
done
for token in $COLLATERAL; do
  give borrower "$token" 500000
  give buyer "$token" 1   # The trustline lets the buyer receive collateral.
done

hash=$(upload "$TESTNET_DIR/oracle.wasm")
deploy oracle oracle "$hash"
assets=()
for token in $POOL_TOKENS; do assets+=("{\"Stellar\":\"$(addr "$token")\"}"); done
once "oracle token list" call deployer "$(addr oracle)" set_data --admin "$(addr deployer)" \
  --base '{"Other":"USD"}' --assets "[$(IFS=,; echo "${assets[*]}")]" --decimals 7 --resolution 300
once "oracle prices" "$TESTNET_DIR/price.sh" reset
