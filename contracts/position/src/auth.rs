use blend_contract_sdk::pool::Client as PoolClient;
use soroban_sdk::{
    auth::{ContractContext, InvokerContractAuthEntry, SubContractInvocation},
    vec, Address, Env, IntoVal, Symbol,
};

use crate::storage::Key;

/// Require the market's authorization. Returns this contract's address and the pool.
pub(crate) fn authorized(env: &Env) -> (Address, PoolClient<'_>) {
    let market: Address = env.storage().instance().get(&Key::Market).unwrap();
    market.require_auth();
    let pool: Address = env.storage().instance().get(&Key::Pool).unwrap();
    (env.current_contract_address(), PoolClient::new(env, &pool))
}

/// Let the pool pull tokens from this contract during the next call.
pub(crate) fn allow_transfer(env: &Env, token: &Address, from: &Address, to: &Address, amount: i128) {
    env.authorize_as_current_contract(vec![
        env,
        InvokerContractAuthEntry::Contract(SubContractInvocation {
            context: ContractContext {
                contract: token.clone(),
                fn_name: Symbol::new(env, "transfer"),
                args: (from.clone(), to.clone(), amount).into_val(env),
            },
            sub_invocations: vec![env],
        }),
    ]);
}
