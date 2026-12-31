use soroban_sdk::{contracttype, panic_with_error, Address, Env, Vec};

use crate::{
    errors::Error,
    types::{Config, Pair, Repo, Status},
};

const SECONDS_PER_LEDGER: u64 = 5;
const TTL_MARGIN: u64 = 7 * 86_400;

#[contracttype]
pub(crate) enum Key {
    Config,
    Pairs,
    NextId,
    Repo(u64),
}

pub(crate) fn config(env: &Env) -> Config {
    env.storage().instance().get(&Key::Config).unwrap()
}

pub(crate) fn pairs(env: &Env) -> Vec<Pair> {
    env.storage().instance().get(&Key::Pairs).unwrap()
}

pub(crate) fn pair(env: &Env, collateral: &Address, cash: &Address) -> Pair {
    pairs(env)
        .iter()
        .find(|p| p.collateral == *collateral && p.cash == *cash)
        .unwrap_or_else(|| panic_with_error!(env, Error::UnsupportedPair))
}

pub(crate) fn load(env: &Env, id: u64) -> Repo {
    env.storage()
        .persistent()
        .get(&Key::Repo(id))
        .unwrap_or_else(|| panic_with_error!(env, Error::UnknownRepo))
}

pub(crate) fn active(env: &Env, id: u64) -> Repo {
    let repo = load(env, id);
    if repo.status != Status::Active {
        panic_with_error!(env, Error::NotActive);
    }
    repo
}

pub(crate) fn save(env: &Env, id: u64, repo: &Repo) {
    env.storage().persistent().set(&Key::Repo(id), repo);
}

/// Keep a repo's storage alive past its deadline. Rent grows with time, so do not use the maximum.
/// If an entry does expire it is archived, not lost, and can be restored.
pub(crate) fn extend_ttl(env: &Env, id: u64, repo: &Repo) {
    let seconds = repo.deadline - env.ledger().timestamp() + TTL_MARGIN;
    let ledgers = ((seconds / SECONDS_PER_LEDGER) as u32).min(env.storage().max_ttl());
    env.storage().persistent().extend_ttl(&Key::Repo(id), ledgers, ledgers);
    // Instances only. The shared contract code is large, so its rent is the operator's to pay.
    for contract in [env.current_contract_address(), repo.position.clone()] {
        env.deployer().extend_ttl_for_contract_instance(contract, ledgers, ledgers);
    }
}
