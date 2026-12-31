//! Fixed-term repo market on top of a Blend pool.
//!
//! Blend holds the collateral, lends the cash and liquidates unhealthy positions.
//! This contract adds the repo terms: haircut, fixed repurchase price, maturity and default.
//! Each repo uses one approved pair of collateral and cash tokens.
#![no_std]

mod contract;
mod errors;
mod events;
mod oracle;
mod position;
mod pricing;
mod storage;
mod types;

#[cfg(test)]
mod test;

pub use contract::*;
pub use errors::*;
pub use events::*;
pub use oracle::*;
pub use position::*;
pub use types::*;
