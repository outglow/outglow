#![forbid(unsafe_code)]
#![no_std]
#![doc = include_str!("../README.md")]
#[cfg(test)]
use memcap as _;

#[cfg(test)]
extern crate std;

#[doc = include_str!("../docs/hal.md")]
pub mod hal;
pub mod mac;
pub mod nwk;
#[doc = include_str!("../docs/stack.md")]
pub mod stack;
pub mod util;

pub use hal::{Hal, RxMeta, TxStatus};
pub use zb_crypto::{aes, crypto};
pub use stack::blackbox::BlackBox;
pub use stack::{LightStack, Stack};
