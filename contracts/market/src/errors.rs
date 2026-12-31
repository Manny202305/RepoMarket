use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    InvalidConfig = 1,
    InvalidTerms = 2,
    InvalidPrice = 3,
    SlippageExceeded = 4,
    UnknownRepo = 5,
    NotActive = 6,
    PastDeadline = 7,
    NotInDefault = 8,
    UnsupportedPair = 9,
}
