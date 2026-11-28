#![allow(dead_code, unused_imports)]

pub use zigbee_sim::plain::{Net, Plain, PlainApp, NODE as IDENTITY};
pub use zigbee_sim::*;

pub type Node = zigbee_sim::Node<Plain>;
