#![no_std]
#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

pub mod plug;

pub use plug::{Plug, Reading};
