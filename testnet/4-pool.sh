#!/usr/bin/env bash
# Create, activate and fund the repo pool.
source "$(dirname "$0")/lib.sh"
say "4. Pool"
deployer=$(addr deployer) lender=$(addr lender) factory=$(addr factory) backstop=$(addr backstop)

if [ -z "$(saved pool)" ]; then
  pool=$(call deployer "$factory" deploy --admin "$deployer" --name "Repo" --salt "$(openssl rand -hex 32)" \
    --oracle "$(addr oracle)" --backstop_take_rate 1000000 --max_positions 4 --min_collateral "$ONE" |
    tr -d '"')
  save pool "$pool"
  say "  done  deploy pool $pool"
fi
pool=$(addr pool)

# reserve <collateral factor> <liability factor> <target use> <base rate> <r1> <r2> <r3> <reactivity>
reserve() {
  jq -nc --argjson c "$1" --argjson l "$2" --argjson util "$3" --argjson base "$4" \
    --argjson r1 "$5" --argjson r2 "$6" --argjson r3 "$7" --argjson reactivity "$8" \
    '{decimals: 7, c_factor: $c, l_factor: $l, util: $util, max_util: 9500000, r_base: $base,
      r_one: $r1, r_two: $r2, r_three: $r3, reactivity: $reactivity, index: 0,
      supply_cap: "1000000000000000", enabled: true}'
}
list_token() {
  # Queueing fails if an earlier run already did it. set_reserve then still succeeds.
  call deployer "$pool" queue_set_reserve --asset "$1" --metadata "$2" 2>/dev/null || true
  call deployer "$pool" set_reserve --asset "$1"
}
is_listed() { view "$pool" get_reserve --asset "$(addr "$token")"; }
for token in $POOL_TOKENS; do
  case " $CASH " in
    *" $token "*) config=$(reserve 0 10000000 100000 "$BLEND_RATE" 0 0 0 0) ;;
    *) config=$(reserve "$(collateral_factor "$token")" 7500000 7500000 100000 500000 5000000 15000000 20) ;;
  esac
  once "list m$token" unless is_listed list_token "$(addr "$token")" "$config"
done

once "fund the backstop" call deployer "$backstop" deposit --from "$deployer" \
  --pool_address "$pool" --amount "$(units "$BACKSTOP_DEPOSIT")"
once "leave setup mode" call deployer "$pool" set_status --pool_status 3
activate() {
  local status
  status=$(call deployer "$pool" update_status)
  [ "$status" = 1 ] || fail "The pool did not activate (status $status)."
}
once "activate the pool" activate
has_lent() { [ "$(balance "$token" lender)" -lt "$(units "$LENDER_SUPPLY")" ]; }
for token in $CASH; do
  once "lend m$token" unless has_lent call lender "$pool" submit --from "$lender" --spender "$lender" --to "$lender" \
    --requests "[{\"request_type\":0,\"address\":\"$(addr "$token")\",\"amount\":\"$(units "$LENDER_SUPPLY")\"}]"
done
