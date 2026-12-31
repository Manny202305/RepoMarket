#!/usr/bin/env bash
# Sell mock tokens for almost nothing on Stellar's built-in exchange, so anyone can try the page.
source "$(dirname "$0")/lib.sh"
say "7. Test tokens for the page"
issuer=$(addr issuer)
for token in $POOL_TOKENS; do
  once "sell m$token" cli tx new manage-sell-offer --selling "m$token:$issuer" --buying native \
    --amount "$(units 100000000)" --price 1:100000 --source "$(key issuer)" --network "$NETWORK"
done
