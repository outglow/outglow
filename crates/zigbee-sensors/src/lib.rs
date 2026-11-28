#![forbid(unsafe_code)]
#![no_std]
#![doc = include_str!("../README.md")]

#[cfg(feature = "humidity")]
pub mod humidity;
#[cfg(feature = "ias-zone")]
pub mod ias_zone;
#[cfg(feature = "illuminance")]
pub mod illuminance;
#[cfg(feature = "occupancy")]
pub mod occupancy;
#[cfg(feature = "temperature")]
pub mod temperature;

#[cfg(feature = "humidity")]
pub use humidity::Humidity;
#[cfg(feature = "ias-zone")]
pub use ias_zone::IasZone;
#[cfg(feature = "illuminance")]
pub use illuminance::Illuminance;
#[cfg(feature = "occupancy")]
pub use occupancy::Occupancy;
#[cfg(feature = "temperature")]
pub use temperature::Temperature;

pub const CLUSTER_REVISION: u16 = 0xFFFD;
pub const MEASURED_VALUE: u16 = 0x0000;
pub const MIN_MEASURED_VALUE: u16 = 0x0001;
pub const MAX_MEASURED_VALUE: u16 = 0x0002;
pub const TOLERANCE: u16 = 0x0003;
pub const TOLERANCE_MAX: u16 = 0x0800;
pub const REPORT_MIN_S: u16 = 10;
pub const REPORT_MAX_S: u16 = 3600;
