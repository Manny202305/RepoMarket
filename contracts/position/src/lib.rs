//! Holds the Blend position of a single repo, so repos cannot affect each other's health.
//! Only the market that deployed it can use it.
#![no_std]

mod auth;
mod blend;
mod contract;
mod storage;

pub use contract::*;
