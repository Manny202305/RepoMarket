#!/usr/bin/env bash
# Create and fund the testnet accounts.
source "$(dirname "$0")/lib.sh"
say "1. Accounts"
for account in issuer deployer lender borrower buyer; do
  if ! stellar keys address "$(key "$account")" >/dev/null 2>&1; then
    cli keys generate "$(key "$account")" --network "$NETWORK"
  fi
  save "$account" "$(cli keys address "$(key "$account")")"
  once "fund $account" cli keys fund "$(key "$account")" --network "$NETWORK"
done
