# Shared helpers. Sourced by every script.
set -euo pipefail
TESTNET_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(dirname "$TESTNET_DIR")
ADDRESSES=$TESTNET_DIR/addresses.json
DONE=$TESTNET_DIR/.done
LOG=$TESTNET_DIR/last-run.log
export PATH="$PATH:$HOME/.cargo/bin"

fail() { echo "ERROR: $*" >&2; exit 1; }
say() { echo "$*" >&2; }

source "$TESTNET_DIR/config.sh"
[ "$NETWORK" = testnet ] || fail "These scripts only run on testnet."
command -v stellar >/dev/null || fail "Install the Stellar CLI first."
command -v jq >/dev/null || fail "Install jq first."
[ -f "$ADDRESSES" ] || echo '{}' > "$ADDRESSES"
touch "$DONE"

# Run the Stellar CLI. Its messages go to the log, and to the screen if it fails.
cli() {
  local err status=0
  err=$(mktemp)
  stellar "$@" 2>"$err" || status=$?
  { echo "\$ stellar $*"; cat "$err"; } >> "$LOG"
  [ $status -eq 0 ] || cat "$err" >&2
  rm -f "$err"
  return $status
}

save() {
  jq --arg k "$1" --arg v "$2" '.[$k] = $v' "$ADDRESSES" > "$ADDRESSES.tmp"
  mv "$ADDRESSES.tmp" "$ADDRESSES"
}
saved() { jq -r --arg k "$1" '.[$k] // empty' "$ADDRESSES"; }
addr() {
  local value
  value=$(saved "$1")
  [ -n "$value" ] || fail "No address for '$1'. Run the earlier numbered scripts first."
  echo "$value"
}

# Do a step only once: once "label" command...
once() {
  local label=$1
  shift
  if grep -qxF "$label" "$DONE"; then say "  skip  $label"; return; fi
  "$@" >/dev/null
  echo "$label" >> "$DONE"
  say "  done  $label"
}

# unless <check> command...: skip the command if the check shows it already took effect.
# Covers a transaction that landed just before the connection dropped.
unless() {
  local check=$1
  shift
  if "$check" >/dev/null 2>&1; then return; fi
  "$@"
}

key() { echo "$KEY_PREFIX-$1"; }

# call <account> <contract address> <function> [args]: sends a transaction.
call() {
  local account=$1 contract=$2
  shift 2
  cli contract invoke --id "$contract" --source "$(key "$account")" --network "$NETWORK" -- "$@"
}
# view <contract address> <function> [args]: reads without sending a transaction.
view() {
  local contract=$1
  shift
  cli contract invoke --id "$contract" --source "$(key deployer)" --network "$NETWORK" \
    --send=no -- "$@"
}

# Upload a contract file and print its hash, which is the file's SHA-256.
upload() {
  local hash
  hash=$(shasum -a 256 "$1" | cut -d' ' -f1)
  once "upload $(basename "$1") $hash" cli contract upload --wasm "$1" \
    --source "$(key deployer)" --network "$NETWORK"
  echo "$hash"
}

salt() { printf '%s' "$RUN:$1" | shasum -a 256 | cut -d' ' -f1; }
# The address a contract will have, known before it is deployed.
future_address() {
  cli contract id wasm --salt "$(salt "$1")" --source "$(key deployer)" --network "$NETWORK"
}
# deploy <name> <salt label> <wasm hash> [constructor args]
deploy() {
  local name=$1 label=$2 hash=$3 id
  shift 3
  id=$(future_address "$label")
  if [ "$(saved "$name")" = "$id" ]; then say "  skip  deploy $name"; return; fi
  if ! stellar contract info interface --id "$id" --network "$NETWORK" >/dev/null 2>&1; then
    cli contract deploy --wasm-hash "$hash" --salt "$(salt "$label")" \
      --source "$(key deployer)" --network "$NETWORK" -- "$@" >/dev/null
  fi
  save "$name" "$id"
  say "  done  deploy $name $id"
}

# Whole or decimal tokens to the smallest unit, and back.
units() { awk -v n="$1" 'BEGIN { printf "%.0f", n * 10000000 }'; }
show() { awk -v n="$1" 'BEGIN { printf "%.2f", n / 10000000 }'; }

balance() { view "$(addr "$1")" balance --id "$(addr "$2")" | tr -d '"'; }

# terms <collateral> <cash> <whole tokens> <haircut bps> <seconds>
terms() {
  jq -nc --arg collateral "$(addr "$1")" --arg cash "$(addr "$2")" --arg quantity "$(units "$3")" \
    --argjson haircut "$4" --argjson term "$5" \
    '{collateral: $collateral, cash: $cash, quantity: $quantity, haircut_bps: $haircut, term: $term}'
}
# Open a repo as the borrower and print its id.
open_repo() {
  call borrower "$(addr market)" open_repo --borrower "$(addr borrower)" --terms "$(terms "$@")" \
    --min_cash 0 | tr -d '"'
}
position_of() { view "$(addr market)" get_repo --id "$1" | jq -r .position; }

# The most to pay for a repo: its price or current debt, plus 0.1% for interest until it lands.
# The contract returns whatever it does not need.
max_payment() {
  local price debt
  price=$(view "$(addr market)" get_repo --id "$1" | jq -r .repurchase_price)
  debt=$(view "$(addr market)" get_debt --id "$1" | tr -d '"')
  [ "$debt" -le "$price" ] || price=$debt
  echo $((price + price / 1000))
}
buy_back() {
  call borrower "$(addr market)" repurchase --id "$1" --max_payment "$(max_payment "$1")" | tr -d '"'
}
settle() {
  call buyer "$(addr market)" settle_default --id "$1" --buyer "$(addr buyer)" \
    --max_payment "$(max_payment "$1")" --min_collateral 0
}
# Settle a repo as soon as its deadline has passed.
settle_when_due() {
  local result
  for _ in $(seq 1 40); do
    if result=$(settle "$1" 2>&1); then echo "$result" | tail -1 | tr -d '"'; return; fi
    case $result in *"#8)"*) sleep 15 ;; *) fail "$result" ;; esac   # 8 = NotInDefault
  done
  fail "Repo $1 was still not in default after 10 minutes."
}
# Offer a repo's whole position to liquidators: start_auction <id> <collateral> <cash>
start_auction() {
  local position
  position=$(position_of "$1")
  call buyer "$(addr pool)" new_auction --auction_type 0 --user "$position" \
    --bid "[\"$(addr "$3")\"]" --lot "[\"$(addr "$2")\"]" --percent 100
}
