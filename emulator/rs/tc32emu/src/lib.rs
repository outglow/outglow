mod activity;
mod adc;
mod aes;
pub mod aes128;
pub mod bigint;
mod config;
mod cpu;
mod error;
mod flash;
mod i2c;
pub mod isa;
mod machine;
mod pke;
mod pins;
mod pm;
mod pwmir;
mod qdec;
mod rbg;
mod run;
mod spi;
mod uart;

#[cfg(test)]
mod tests;

pub use activity::{k32_on, Activity, Sleep, Slept, WakeSource};
pub use adc::{ADC_MODES, ADC_VBAT_CODE, VDD_MV, VREF_1P2_MV};
pub use config::{parse_go_int, parse_go_uint, Config, CHIPS};
pub use cpu::Stepped;
pub use error::{emu_err, other_err, stop_err, Error};
pub use flash::{Flash, FlashOp, FlashTally, OnWriteFn, ProtectedAddrs};
pub use i2c::I2cDevice;
pub use machine::*;
pub use pins::{PinFunction, PwmPin, PwmState, PWM_PINS};
pub use pm::{AnalogKept, Chip, KeptOver, RegBlock, Retention, RETENTION_16K, RETENTION_32K, RETENTION_8K};
pub use rbg::RBG_MODES;
pub use run::Range;
pub use spi::{SpiDevice, SPI_FIFO_MAX};
