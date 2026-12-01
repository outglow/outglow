#![forbid(unsafe_code)]
#![no_std]
#![doc = include_str!("../README.md")]
#[cfg(test)]
use memcap as _;

#[cfg(test)]
extern crate std;

pub mod aes;
pub mod crypto;
