#![no_std]
#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

pub mod plug;
#[cfg(feature = "switch")]
pub mod switch;
#[cfg(feature = "thermometer")]
pub mod thermometer;

pub use plug::{Plug, Reading};
