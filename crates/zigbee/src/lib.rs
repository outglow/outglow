#![forbid(unsafe_code)]
#![no_std]
#![doc = include_str!("../README.md")]
#[cfg(test)]
use memcap as _;

#[cfg(test)]
extern crate std;

#[doc = include_str!("../docs/fwlog.md")]
#[cfg(any(feature = "fwlog", test, doc))]
pub mod fwlog;
mod fwlog_macro;
#[doc = include_str!("../docs/hal.md")]
pub mod hal;
#[doc = include_str!("../docs/mac.md")]
pub mod mac;
#[doc = include_str!("../docs/nwk.md")]
pub mod nwk;
#[doc = include_str!("../docs/stack.md")]
#[doc = include_str!("../docs/conformance.md")]
pub mod stack;
#[doc = include_str!("../docs/util.md")]
pub mod util;

pub use hal::{Hal, RxMeta, TxStatus};
pub use zb_crypto::{aes, crypto};
pub use stack::blackbox::BlackBox;
pub use stack::{LightStack, Stack};
