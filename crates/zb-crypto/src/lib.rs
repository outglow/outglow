#![forbid(unsafe_code)]
#![no_std]
#[cfg(test)]
use memcap as _;

#[cfg(test)]
extern crate std;

pub mod aes;
pub mod crypto;
