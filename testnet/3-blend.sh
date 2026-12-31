#!/usr/bin/env bash
# Deploy our own copy of Blend from the contract files in blend-contract-sdk.
source "$(dirname "$0")/lib.sh"
say "3. Blend"
manifest=$(cd "$ROOT" && cargo metadata --locked --format-version 1 |
  jq -r '.packages[] | select(.name == "blend-contract-sdk") | .manifest_path')
wasm=$(dirname "$manifest")/wasm
[ -f "$wasm/pool.wasm" ] || fail "Blend's contract files were not found."
deployer=$(addr deployer) blnd=$(addr BLND) usdc=$(addr USDC)

hash=$(upload "$wasm/pool.wasm")
save pool_hash "$hash"

# Comet is the BLND:USDC pool whose tokens fund the backstop.
hash=$(upload "$wasm/comet.wasm")
deploy comet comet "$hash"
comet=$(addr comet)
holds_pool_tokens() { [ "$(balance comet deployer)" -ge "$1" ]; }
pool_created() { holds_pool_tokens 1; }
pool_joined() { holds_pool_tokens 1999000000000; }
once "create the BLND:USDC pool" unless pool_created call deployer "$comet" init --controller "$deployer" \
  --tokens "[\"$blnd\",\"$usdc\"]" --weights '["8000000","2000000"]' \
  --balances '["10000000000","250000000"]' --swap_fee 30000
once "add BLND and USDC to it" unless pool_joined call deployer "$comet" join_pool --pool_amount_out 1999000000000 \
  --max_amounts_in '["20000000000000","500000000000"]' --user "$deployer"

# These three refer to each other, so their addresses are worked out first.
emitter=$(future_address emitter) backstop=$(future_address backstop) factory=$(future_address factory)
hash=$(upload "$wasm/emitter.wasm")
deploy emitter emitter "$hash"
hash=$(upload "$wasm/backstop.wasm")
deploy backstop backstop "$hash" --backstop_token "$comet" --emitter "$emitter" \
  --blnd_token "$blnd" --usdc_token "$usdc" --pool_factory "$factory" --drop_list '[]'
hash=$(upload "$wasm/pool_factory.wasm")
deploy factory factory "$hash" --pool_init_meta \
  "{\"backstop\":\"$backstop\",\"blnd_id\":\"$blnd\",\"pool_hash\":\"$(addr pool_hash)\"}"
emitter_connected() { view "$emitter" get_backstop; }
blnd_handed_over() { view "$blnd" admin | grep -q "$emitter"; }
once "connect the emitter" unless emitter_connected call deployer "$emitter" initialize --blnd_token "$blnd" \
  --backstop "$backstop" --backstop_token "$comet"
once "emitter controls mBLND" unless blnd_handed_over call issuer "$blnd" set_admin --new_admin "$emitter"
