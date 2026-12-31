#!/usr/bin/env bash
# Set one mock price and return all others to their defaults.
# Usage: price.sh USTRY 0.97, or price.sh reset
source "$(dirname "$0")/lib.sh"
token=${1:-} new=${2:-}
if [ "$token" != reset ]; then
  case " $POOL_TOKENS " in *" $token "*) ;; *) fail "Usage: price.sh <${POOL_TOKENS// /|}> <price>, or price.sh reset" ;; esac
  [[ $new =~ ^[0-9]+(\.[0-9]+)?$ ]] && [ "$(units "$new")" -gt 0 ] || fail "Give a price above 0, such as 0.97."
fi
prices=()
for t in $POOL_TOKENS; do
  value=$(price_of "$t")
  [ "$t" != "$token" ] || value=$new
  prices+=("\"$(units "$value")\"")
done
oracle=$(addr oracle)
call deployer "$oracle" set_price_stable --prices "[$(IFS=,; echo "${prices[*]}")]" >/dev/null
if [ "$token" = reset ]; then say "Mock prices reset."; else say "Mock price of $token is now \$$new."; fi
