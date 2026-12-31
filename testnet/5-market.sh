#!/usr/bin/env bash
# Build and deploy the repo market. A changed build or setting deploys a new market.
source "$(dirname "$0")/lib.sh"
say "5. Market"
make -C "$ROOT" build >&2
wasm=$ROOT/target/wasm32v1-none/release
pool=$(addr pool)
position_hash=$(upload "$wasm/repo_position.wasm")
market_hash=$(upload "$wasm/repo_market.wasm")

config=$(jq -nc --arg pool "$pool" --arg wasm "$position_hash" --argjson bonus "$DEFAULT_BONUS_BPS" \
  --argjson grace "$GRACE" '{pool: $pool, position_wasm: $wasm, default_bonus_bps: $bonus, grace: $grace}')
pairs='[]'
while read -r collateral cash haircut min max; do
  pairs=$(jq -c --arg collateral "$(addr "$collateral")" --arg cash "$(addr "$cash")" \
    --argjson haircut "$haircut" --argjson rate "$REPO_RATE_BPS" --arg min "$min" --arg max "$max" \
    '. + [{collateral: $collateral, cash: $cash, min_haircut_bps: $haircut, rate_bps: $rate,
      min_price: $min, max_price: $max}]' <<< "$pairs")
done <<< "$PAIRS"
deploy market "market:$market_hash:$config:$pairs" "$market_hash" --config "$config" --pairs "$pairs"
market=$(addr market)

extend() { cli contract extend "$@" --ledgers-to-extend "$KEEP_ALIVE_LEDGERS" --source "$(key deployer)" --network "$NETWORK"; }
once "keep $market alive" extend --id "$market"
once "keep $pool alive" extend --id "$pool"
for hash in "$position_hash" "$market_hash" "$(addr pool_hash)"; do
  once "keep code $hash alive" extend --wasm-hash "$hash"
done
