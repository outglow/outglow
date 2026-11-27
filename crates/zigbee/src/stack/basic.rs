use super::{Application, AttrInfo, Core, Cx, NodeInfo, Stack, Status};
use crate::hal::Hal;
use crate::util::Long;

pub const CLUSTER: u16 = 0x0000;
pub const RESET_TO_FACTORY_DEFAULTS: u8 = 0x00;
pub const ZCL_VERSION: u8 = 8;
pub const STACK_VERSION: u8 = 2;
pub const REVISION: u16 = 3;

const T_BOOL: u8 = 0x10;
const T_U8: u8 = 0x20;
const T_U16: u8 = 0x21;
const T_ENUM8: u8 = 0x30;
const T_OCTETS: u8 = 0x41;
const T_STRING: u8 = 0x42;
const BACKUP_BATTERY: u8 = 0x80;

pub const ATTRIBUTES: [(u16, u8); 15] = [
    (0x0000, T_U8),
    (0x0001, T_U8),
    (0x0002, T_U8),
    (0x0003, T_U8),
    (0x0004, T_STRING),
    (0x0005, T_STRING),
    (0x0006, T_STRING),
    (0x0007, T_ENUM8),
    (0x0008, T_ENUM8),
    (0x0009, T_ENUM8),
    (0x000A, T_OCTETS),
    (0x000B, T_STRING),
    (0x0012, T_BOOL),
    (0x4000, T_STRING),
    (super::zcl::CLUSTER_REVISION, T_U16),
];
#[doc = include_str!("../../docs/power-source.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    Unknown,
    Mains,
    MainsThreePhase,
    Battery,
    Dc,
    EmergencyConstant,
    EmergencyTransfer,
}

impl PowerSource {
    pub const ALL: [PowerSource; 7] = [
        PowerSource::Unknown,
        PowerSource::Mains,
        PowerSource::MainsThreePhase,
        PowerSource::Battery,
        PowerSource::Dc,
        PowerSource::EmergencyConstant,
        PowerSource::EmergencyTransfer,
    ];

    pub const fn code(self) -> u8 {
        match self {
            PowerSource::Unknown => 0x00,
            PowerSource::Mains => 0x01,
            PowerSource::MainsThreePhase => 0x02,
            PowerSource::Battery => 0x03,
            PowerSource::Dc => 0x04,
            PowerSource::EmergencyConstant => 0x05,
            PowerSource::EmergencyTransfer => 0x06,
        }
    }
}
#[doc = include_str!("../../docs/basic-info.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BasicInfo {
    pub manufacturer: &'static str,
    pub model: &'static str,
    pub sw_build: &'static str,
    pub date_code: &'static str,
    pub app_version: u8,
    pub hw_version: u8,
    pub power_source: PowerSource,
    pub backup_battery: bool,
    pub device_class: u8,
    pub device_type: u8,
}

impl BasicInfo {
    pub const fn new(node: &NodeInfo) -> BasicInfo {
        BasicInfo {
            manufacturer: node.manufacturer,
            model: node.model,
            sw_build: node.sw_build,
            date_code: "",
            app_version: node.app_version,
            hw_version: node.hw_version,
            power_source: PowerSource::Unknown,
            backup_battery: false,
            device_class: 0xFF,
            device_type: 0xFF,
        }
    }

    pub const fn power_source_value(&self) -> u8 {
        self.power_source.code() | if self.backup_battery { BACKUP_BATTERY } else { 0 }
    }
}
#[doc = include_str!("../../docs/basic-attributes.md")]
#[inline]
pub fn attributes(each: &mut dyn FnMut(u16, AttrInfo)) {
    for (id, ty) in ATTRIBUTES {
        each(id, AttrInfo { ty, writable: false, reportable: false });
    }
}
#[doc = include_str!("../../docs/basic-read.md")]
#[inline]
pub fn read(info: &BasicInfo, id: u16, out: &mut Long) -> Status {
    let string = |out: &mut Long, s: &str| {
        out.u8(s.len() as u8);
        out.bytes(s.as_bytes());
    };
    match id {
        0x0000 => out.u8(ZCL_VERSION),
        0x0001 => out.u8(info.app_version),
        0x0002 => out.u8(STACK_VERSION),
        0x0003 => out.u8(info.hw_version),
        0x0004 => string(out, info.manufacturer),
        0x0005 => string(out, info.model),
        0x0006 => string(out, info.date_code),
        0x0007 => out.u8(info.power_source_value()),
        0x0008 => out.u8(info.device_class),
        0x0009 => out.u8(info.device_type),
        0x000A | 0x000B => out.u8(0),
        0x0012 => out.u8(1),
        0x4000 => string(out, info.sw_build),
        super::zcl::CLUSTER_REVISION => out.u16(REVISION),
        _ => return Status::UNSUPPORTED_ATTRIBUTE,
    }
    Status::SUCCESS
}

impl<H: Hal> Core<H> {
    pub(crate) fn reset_to_defaults(&mut self, app: &mut impl Application) -> bool {
        self.reset_default_reports();
        self.tables_dirty = true;
        let mut cx = Cx::new(self);
        app.reset_to_defaults(&mut cx);
        let held = cx.held();
        #[cfg(feature = "sense")]
        self.sense_reset();
        held
    }
}

impl<H: Hal, A: Application> Stack<H, A> {
    #[doc = include_str!("../../docs/stack-basic.md")]
    pub fn basic(&self) -> Option<BasicInfo> {
        self.app.basic(&self.core.node)
    }
}
