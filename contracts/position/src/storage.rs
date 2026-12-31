use soroban_sdk::contracttype;

#[contracttype]
pub(crate) enum Key {
    Market,
    Pool,
}
