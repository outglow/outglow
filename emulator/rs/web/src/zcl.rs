use std::fmt::Write as _;

use scenarios::frames::{zcl_value, Zcl};
use scenarios::session::{aps_cmd_name, nwk_cmd_name};

use crate::layout::{ATTRS_LEN, ATTRS_TRUNCATED, ATTR_NONE};

pub const CLUSTERS: [(u16, &str); 28] = [
    (0x0000, "Basic"),
    (0x0001, "Power Configuration"),
    (0x0002, "Device Temperature"),
    (0x0003, "Identify"),
    (0x0004, "Groups"),
    (0x0005, "Scenes"),
    (0x0006, "On/Off"),
    (0x0007, "On/Off Switch Configuration"),
    (0x0008, "Level Control"),
    (0x000A, "Time"),
    (0x000C, "Analog Input"),
    (0x000D, "Analog Output"),
    (0x000E, "Analog Value"),
    (0x000F, "Binary Input"),
    (0x0010, "Binary Output"),
    (0x0011, "Binary Value"),
    (0x0014, "Multistate Value"),
    (0x0019, "OTA Upgrade"),
    (0x0020, "Poll Control"),
    (0x0021, "Green Power"),
    (0x0300, "Color Control"),
    (0x0400, "Illuminance Measurement"),
    (0x0402, "Temperature Measurement"),
    (0x0406, "Occupancy Sensing"),
    (0x0B05, "Diagnostics"),
    (0x1000, "Touchlink"),
    (0x0B04, "Electrical Measurement"),
    (0x0702, "Metering"),
];

pub const GENERAL: [(u8, &str); 23] = [
    (0x00, "Read Attributes"),
    (0x01, "Read Attributes Response"),
    (0x02, "Write Attributes"),
    (0x03, "Write Attributes Undivided"),
    (0x04, "Write Attributes Response"),
    (0x05, "Write Attributes No Response"),
    (0x06, "Configure Reporting"),
    (0x07, "Configure Reporting Response"),
    (0x08, "Read Reporting Configuration"),
    (0x09, "Read Reporting Configuration Response"),
    (0x0A, "Report Attributes"),
    (0x0B, "Default Response"),
    (0x0C, "Discover Attributes"),
    (0x0D, "Discover Attributes Response"),
    (0x0E, "Read Attributes Structured"),
    (0x0F, "Write Attributes Structured"),
    (0x10, "Write Attributes Structured Response"),
    (0x11, "Discover Commands Received"),
    (0x12, "Discover Commands Received Response"),
    (0x13, "Discover Commands Generated"),
    (0x14, "Discover Commands Generated Response"),
    (0x15, "Discover Attributes Extended"),
    (0x16, "Discover Attributes Extended Response"),
];

pub const TO_SERVER: u8 = 0;
pub const TO_CLIENT: u8 = 1;

const fn c(cluster: u16, dir: u8, cmd: u8, name: &'static str) -> (u16, u8, u8, &'static str) {
    (cluster, dir, cmd, name)
}

pub const SPECIFIC: [(u16, u8, u8, &str); 89] = [
    c(0x0003, TO_SERVER, 0x00, "Identify"),
    c(0x0003, TO_SERVER, 0x01, "Identify Query"),
    c(0x0003, TO_SERVER, 0x40, "Trigger Effect"),
    c(0x0003, TO_CLIENT, 0x00, "Identify Query Response"),
    c(0x0004, TO_SERVER, 0x00, "Add Group"),
    c(0x0004, TO_SERVER, 0x01, "View Group"),
    c(0x0004, TO_SERVER, 0x02, "Get Group Membership"),
    c(0x0004, TO_SERVER, 0x03, "Remove Group"),
    c(0x0004, TO_SERVER, 0x04, "Remove All Groups"),
    c(0x0004, TO_SERVER, 0x05, "Add Group If Identifying"),
    c(0x0004, TO_CLIENT, 0x00, "Add Group Response"),
    c(0x0004, TO_CLIENT, 0x01, "View Group Response"),
    c(0x0004, TO_CLIENT, 0x02, "Get Group Membership Response"),
    c(0x0004, TO_CLIENT, 0x03, "Remove Group Response"),
    c(0x0005, TO_SERVER, 0x00, "Add Scene"),
    c(0x0005, TO_SERVER, 0x01, "View Scene"),
    c(0x0005, TO_SERVER, 0x02, "Remove Scene"),
    c(0x0005, TO_SERVER, 0x03, "Remove All Scenes"),
    c(0x0005, TO_SERVER, 0x04, "Store Scene"),
    c(0x0005, TO_SERVER, 0x05, "Recall Scene"),
    c(0x0005, TO_SERVER, 0x06, "Get Scene Membership"),
    c(0x0005, TO_SERVER, 0x40, "Enhanced Add Scene"),
    c(0x0005, TO_SERVER, 0x41, "Enhanced View Scene"),
    c(0x0005, TO_SERVER, 0x42, "Copy Scene"),
    c(0x0005, TO_CLIENT, 0x00, "Add Scene Response"),
    c(0x0005, TO_CLIENT, 0x01, "View Scene Response"),
    c(0x0005, TO_CLIENT, 0x02, "Remove Scene Response"),
    c(0x0005, TO_CLIENT, 0x03, "Remove All Scenes Response"),
    c(0x0005, TO_CLIENT, 0x04, "Store Scene Response"),
    c(0x0005, TO_CLIENT, 0x06, "Get Scene Membership Response"),
    c(0x0005, TO_CLIENT, 0x40, "Enhanced Add Scene Response"),
    c(0x0005, TO_CLIENT, 0x41, "Enhanced View Scene Response"),
    c(0x0005, TO_CLIENT, 0x42, "Copy Scene Response"),
    c(0x0006, TO_SERVER, 0x00, "Off"),
    c(0x0006, TO_SERVER, 0x01, "On"),
    c(0x0006, TO_SERVER, 0x02, "Toggle"),
    c(0x0006, TO_SERVER, 0x40, "Off With Effect"),
    c(0x0006, TO_SERVER, 0x41, "On With Recall Global Scene"),
    c(0x0006, TO_SERVER, 0x42, "On With Timed Off"),
    c(0x0008, TO_SERVER, 0x00, "Move To Level"),
    c(0x0008, TO_SERVER, 0x01, "Move"),
    c(0x0008, TO_SERVER, 0x02, "Step"),
    c(0x0008, TO_SERVER, 0x03, "Stop"),
    c(0x0008, TO_SERVER, 0x04, "Move To Level With On/Off"),
    c(0x0008, TO_SERVER, 0x05, "Move With On/Off"),
    c(0x0008, TO_SERVER, 0x06, "Step With On/Off"),
    c(0x0008, TO_SERVER, 0x07, "Stop With On/Off"),
    c(0x0008, TO_SERVER, 0x08, "Move To Closest Frequency"),
    c(0x0019, TO_CLIENT, 0x00, "Image Notify"),
    c(0x0019, TO_SERVER, 0x01, "Query Next Image Request"),
    c(0x0019, TO_CLIENT, 0x02, "Query Next Image Response"),
    c(0x0019, TO_SERVER, 0x03, "Image Block Request"),
    c(0x0019, TO_SERVER, 0x04, "Image Page Request"),
    c(0x0019, TO_CLIENT, 0x05, "Image Block Response"),
    c(0x0019, TO_SERVER, 0x06, "Upgrade End Request"),
    c(0x0019, TO_CLIENT, 0x07, "Upgrade End Response"),
    c(0x0300, TO_SERVER, 0x00, "Move To Hue"),
    c(0x0300, TO_SERVER, 0x01, "Move Hue"),
    c(0x0300, TO_SERVER, 0x02, "Step Hue"),
    c(0x0300, TO_SERVER, 0x03, "Move To Saturation"),
    c(0x0300, TO_SERVER, 0x04, "Move Saturation"),
    c(0x0300, TO_SERVER, 0x05, "Step Saturation"),
    c(0x0300, TO_SERVER, 0x06, "Move To Hue And Saturation"),
    c(0x0300, TO_SERVER, 0x07, "Move To Color"),
    c(0x0300, TO_SERVER, 0x08, "Move Color"),
    c(0x0300, TO_SERVER, 0x09, "Step Color"),
    c(0x0300, TO_SERVER, 0x0A, "Move To Color Temperature"),
    c(0x0300, TO_SERVER, 0x40, "Enhanced Move To Hue"),
    c(0x0300, TO_SERVER, 0x41, "Enhanced Move Hue"),
    c(0x0300, TO_SERVER, 0x42, "Enhanced Step Hue"),
    c(0x0300, TO_SERVER, 0x43, "Enhanced Move To Hue And Saturation"),
    c(0x0300, TO_SERVER, 0x44, "Color Loop Set"),
    c(0x0300, TO_SERVER, 0x47, "Stop Move Step"),
    c(0x0300, TO_SERVER, 0x4B, "Move Color Temperature"),
    c(0x0300, TO_SERVER, 0x4C, "Step Color Temperature"),
    c(0x1000, TO_SERVER, 0x00, "Scan Request"),
    c(0x1000, TO_SERVER, 0x02, "Device Information Request"),
    c(0x1000, TO_SERVER, 0x06, "Identify Request"),
    c(0x1000, TO_SERVER, 0x07, "Reset To Factory New Request"),
    c(0x1000, TO_SERVER, 0x10, "Network Start Request"),
    c(0x1000, TO_SERVER, 0x12, "Network Join Router Request"),
    c(0x1000, TO_SERVER, 0x14, "Network Join End Device Request"),
    c(0x1000, TO_SERVER, 0x16, "Network Update Request"),
    c(0x1000, TO_CLIENT, 0x01, "Scan Response"),
    c(0x1000, TO_CLIENT, 0x03, "Device Information Response"),
    c(0x1000, TO_CLIENT, 0x11, "Network Start Response"),
    c(0x1000, TO_CLIENT, 0x13, "Network Join Router Response"),
    c(0x1000, TO_CLIENT, 0x15, "Network Join End Device Response"),
    c(0x0020, TO_CLIENT, 0x00, "Check-in"),
];

pub const GLOBAL: u16 = 0xFFFF;

const fn a(cluster: u16, attr: u16, name: &'static str) -> (u16, u16, &'static str) {
    (cluster, attr, name)
}

pub const ATTR_NAMES: [(u16, u16, &str); 93] = [
    a(GLOBAL, 0xFFFD, "ClusterRevision"),
    a(GLOBAL, 0xFFFE, "AttributeReportingStatus"),
    a(0x0000, 0x0000, "ZCLVersion"),
    a(0x0000, 0x0001, "ApplicationVersion"),
    a(0x0000, 0x0002, "StackVersion"),
    a(0x0000, 0x0003, "HWVersion"),
    a(0x0000, 0x0004, "ManufacturerName"),
    a(0x0000, 0x0005, "ModelIdentifier"),
    a(0x0000, 0x0006, "DateCode"),
    a(0x0000, 0x0007, "PowerSource"),
    a(0x0000, 0x0008, "GenericDeviceClass"),
    a(0x0000, 0x0009, "GenericDeviceType"),
    a(0x0000, 0x000A, "ProductCode"),
    a(0x0000, 0x000B, "ProductURL"),
    a(0x0000, 0x4000, "SWBuildID"),
    a(0x0001, 0x0020, "BatteryVoltage"),
    a(0x0001, 0x0021, "BatteryPercentageRemaining"),
    a(0x0001, 0x0031, "BatterySize"),
    a(0x0001, 0x0033, "BatteryQuantity"),
    a(0x0001, 0x0034, "BatteryRatedVoltage"),
    a(0x0001, 0x0035, "BatteryAlarmMask"),
    a(0x0001, 0x0036, "BatteryVoltageMinThreshold"),
    a(0x0001, 0x0037, "BatteryVoltageThreshold1"),
    a(0x0001, 0x0038, "BatteryVoltageThreshold2"),
    a(0x0001, 0x0039, "BatteryVoltageThreshold3"),
    a(0x0001, 0x003E, "BatteryAlarmState"),
    a(0x0003, 0x0000, "IdentifyTime"),
    a(0x0004, 0x0000, "NameSupport"),
    a(0x0005, 0x0000, "SceneCount"),
    a(0x0005, 0x0001, "CurrentScene"),
    a(0x0005, 0x0002, "CurrentGroup"),
    a(0x0005, 0x0003, "SceneValid"),
    a(0x0005, 0x0004, "NameSupport"),
    a(0x0005, 0x0005, "LastConfiguredBy"),
    a(0x0006, 0x0000, "OnOff"),
    a(0x0006, 0x4000, "GlobalSceneControl"),
    a(0x0006, 0x4001, "OnTime"),
    a(0x0006, 0x4002, "OffWaitTime"),
    a(0x0006, 0x4003, "StartUpOnOff"),
    a(0x0008, 0x0000, "CurrentLevel"),
    a(0x0008, 0x0001, "RemainingTime"),
    a(0x0008, 0x0002, "MinLevel"),
    a(0x0008, 0x0003, "MaxLevel"),
    a(0x0008, 0x000F, "Options"),
    a(0x0008, 0x0010, "OnOffTransitionTime"),
    a(0x0008, 0x0011, "OnLevel"),
    a(0x0008, 0x0012, "OnTransitionTime"),
    a(0x0008, 0x0013, "OffTransitionTime"),
    a(0x0008, 0x0014, "DefaultMoveRate"),
    a(0x0008, 0x4000, "StartUpCurrentLevel"),
    a(0x0019, 0x0000, "UpgradeServerID"),
    a(0x0019, 0x0001, "FileOffset"),
    a(0x0019, 0x0002, "CurrentFileVersion"),
    a(0x0019, 0x0006, "ImageUpgradeStatus"),
    a(0x0019, 0x0007, "ManufacturerID"),
    a(0x0019, 0x0008, "ImageTypeID"),
    a(0x0300, 0x0000, "CurrentHue"),
    a(0x0300, 0x0001, "CurrentSaturation"),
    a(0x0300, 0x0002, "RemainingTime"),
    a(0x0300, 0x0003, "CurrentX"),
    a(0x0300, 0x0004, "CurrentY"),
    a(0x0300, 0x0007, "ColorTemperatureMireds"),
    a(0x0300, 0x0008, "ColorMode"),
    a(0x0300, 0x000F, "Options"),
    a(0x0300, 0x0010, "NumberOfPrimaries"),
    a(0x0300, 0x4000, "EnhancedCurrentHue"),
    a(0x0300, 0x4001, "EnhancedColorMode"),
    a(0x0300, 0x4002, "ColorLoopActive"),
    a(0x0300, 0x400A, "ColorCapabilities"),
    a(0x0300, 0x400B, "ColorTempPhysicalMinMireds"),
    a(0x0300, 0x400C, "ColorTempPhysicalMaxMireds"),
    a(0x0300, 0x400D, "CoupleColorTempToLevelMinMireds"),
    a(0x0300, 0x4010, "StartUpColorTemperatureMireds"),
    a(0x0402, 0x0000, "MeasuredValue"),
    a(0x0402, 0x0001, "MinMeasuredValue"),
    a(0x0402, 0x0002, "MaxMeasuredValue"),
    a(0x0402, 0x0003, "Tolerance"),
    a(0x0406, 0x0000, "Occupancy"),
    a(0x0406, 0x0001, "OccupancySensorType"),
    a(0x0B05, 0x0000, "NumberOfResets"),
    a(0x0B05, 0x0100, "MacRxBcast"),
    a(0x0B05, 0x0101, "MacTxBcast"),
    a(0x0B05, 0x0102, "MacRxUcast"),
    a(0x0B05, 0x0103, "MacTxUcast"),
    a(0x0B05, 0x0104, "MacTxUcastRetry"),
    a(0x0B05, 0x0105, "MacTxUcastFail"),
    a(0x0B05, 0x0106, "APSRxBcast"),
    a(0x0B05, 0x0107, "APSTxBcast"),
    a(0x0B05, 0x0108, "APSRxUcast"),
    a(0x0B05, 0x0109, "APSTxUcastSuccess"),
    a(0x0B05, 0x011B, "AverageMACRetryPerAPSMessageSent"),
    a(0x0B05, 0x011C, "LastMessageLQI"),
    a(0x0B05, 0x011D, "LastMessageRSSI"),
];

pub const STATUS: [(u8, &str); 30] = [
    (0x00, "SUCCESS"),
    (0x01, "FAILURE"),
    (0x7E, "NOT_AUTHORIZED"),
    (0x80, "MALFORMED_COMMAND"),
    (0x81, "UNSUP_CLUSTER_COMMAND"),
    (0x82, "UNSUP_GENERAL_COMMAND"),
    (0x83, "UNSUP_MANUF_CLUSTER_COMMAND"),
    (0x84, "UNSUP_MANUF_GENERAL_COMMAND"),
    (0x85, "INVALID_FIELD"),
    (0x86, "UNSUPPORTED_ATTRIBUTE"),
    (0x87, "INVALID_VALUE"),
    (0x88, "READ_ONLY"),
    (0x89, "INSUFFICIENT_SPACE"),
    (0x8A, "DUPLICATE_EXISTS"),
    (0x8B, "NOT_FOUND"),
    (0x8C, "UNREPORTABLE_ATTRIBUTE"),
    (0x8D, "INVALID_DATA_TYPE"),
    (0x8E, "INVALID_SELECTOR"),
    (0x8F, "WRITE_ONLY"),
    (0x92, "LIMIT_REACHED"),
    (0x94, "TIMEOUT"),
    (0x95, "ABORT"),
    (0x96, "INVALID_IMAGE"),
    (0x97, "WAIT_FOR_DATA"),
    (0x98, "NO_IMAGE_AVAILABLE"),
    (0x99, "REQUIRE_MORE_IMAGE"),
    (0x9A, "NOTIFICATION_PENDING"),
    (0xC0, "HARDWARE_FAILURE"),
    (0xC1, "SOFTWARE_FAILURE"),
    (0xC3, "UNSUPPORTED_CLUSTER"),
];

pub const TYPES: [(u8, &str); 37] = [
    (0x00, "nodata"),
    (0x08, "data8"),
    (0x09, "data16"),
    (0x0A, "data24"),
    (0x0B, "data32"),
    (0x10, "bool"),
    (0x18, "map8"),
    (0x19, "map16"),
    (0x1A, "map24"),
    (0x1B, "map32"),
    (0x20, "uint8"),
    (0x21, "uint16"),
    (0x22, "uint24"),
    (0x23, "uint32"),
    (0x24, "uint40"),
    (0x25, "uint48"),
    (0x26, "uint56"),
    (0x27, "uint64"),
    (0x28, "int8"),
    (0x29, "int16"),
    (0x2A, "int24"),
    (0x2B, "int32"),
    (0x30, "enum8"),
    (0x31, "enum16"),
    (0x38, "semi"),
    (0x39, "single"),
    (0x41, "octstr"),
    (0x42, "string"),
    (0xE0, "ToD"),
    (0xE1, "date"),
    (0xE2, "UTC"),
    (0xE8, "clusterId"),
    (0xE9, "attribId"),
    (0xEA, "bacOID"),
    (0xF0, "EUI64"),
    (0xF1, "key128"),
    (0xFF, "unknown"),
];

pub const ZDO: [(u16, &str); 30] = [
    (0x0000, "NWK_addr_req"),
    (0x0001, "IEEE_addr_req"),
    (0x0002, "Node_Desc_req"),
    (0x0003, "Power_Desc_req"),
    (0x0004, "Simple_Desc_req"),
    (0x0005, "Active_EP_req"),
    (0x0006, "Match_Desc_req"),
    (0x0013, "Device_annce"),
    (0x0021, "Bind_req"),
    (0x0022, "Unbind_req"),
    (0x0031, "Mgmt_Lqi_req"),
    (0x0032, "Mgmt_Rtg_req"),
    (0x0033, "Mgmt_Bind_req"),
    (0x0034, "Mgmt_Leave_req"),
    (0x0036, "Mgmt_Permit_Joining_req"),
    (0x0038, "Mgmt_NWK_Update_req"),
    (0x8000, "NWK_addr_rsp"),
    (0x8001, "IEEE_addr_rsp"),
    (0x8002, "Node_Desc_rsp"),
    (0x8003, "Power_Desc_rsp"),
    (0x8004, "Simple_Desc_rsp"),
    (0x8005, "Active_EP_rsp"),
    (0x8006, "Match_Desc_rsp"),
    (0x8021, "Bind_rsp"),
    (0x8022, "Unbind_rsp"),
    (0x8031, "Mgmt_Lqi_rsp"),
    (0x8032, "Mgmt_Rtg_rsp"),
    (0x8034, "Mgmt_Leave_rsp"),
    (0x8036, "Mgmt_Permit_Joining_rsp"),
    (0x8038, "Mgmt_NWK_Update_notify"),
];

pub const MAC_CMDS: [(u8, &str); 9] = [
    (0x01, "Association Request"),
    (0x02, "Association Response"),
    (0x03, "Disassociation Notification"),
    (0x04, "Data Request"),
    (0x05, "PAN ID Conflict Notification"),
    (0x06, "Orphan Notification"),
    (0x07, "Beacon Request"),
    (0x08, "Coordinator Realignment"),
    (0x09, "GTS Request"),
];

fn analog(t: u8) -> bool {
    matches!(t, 0x20..=0x2F | 0x38..=0x3A | 0xE0..=0xE2)
}

struct Out {
    b: Vec<u8>,
    count: u8,
}

impl Out {
    fn entry(&mut self, attr: u16, status: u8, ty: u8, dir: u8, value: &[u8]) {
        let value = &value[..value.len().min(u8::MAX as usize)];
        self.b.extend_from_slice(&attr.to_le_bytes());
        self.b.extend_from_slice(&[status, ty, dir, value.len() as u8]);
        self.b.extend_from_slice(value);
        self.count = self.count.saturating_add(1);
    }
}

fn u16_at(p: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*p.get(i)?, *p.get(i + 1)?]))
}

fn value_at(t: u8, p: &[u8], i: usize) -> Option<usize> {
    zcl_value(t, p, i).ok().map(|(_, j)| j)
}

fn entries(cmd: u8, p: &[u8], o: &mut Out, head: &mut [u8; ATTRS_LEN]) -> bool {
    let mut i = 0;
    let all_ok = |head: &mut [u8; ATTRS_LEN]| {
        head[5] = 0;
        true
    };
    match cmd {
        0x00 => {
            while let Some(attr) = u16_at(p, i) {
                o.entry(attr, ATTR_NONE, ATTR_NONE, ATTR_NONE, &[]);
                i += 2;
            }
        }
        0x01 => {
            while let (Some(attr), Some(&st)) = (u16_at(p, i), p.get(i + 2)) {
                i += 3;
                if st != 0 {
                    o.entry(attr, st, ATTR_NONE, ATTR_NONE, &[]);
                    continue;
                }
                let Some(&t) = p.get(i) else { return false };
                let Some(j) = value_at(t, p, i + 1) else { return false };
                o.entry(attr, 0, t, ATTR_NONE, &p[i + 1..j]);
                i = j;
            }
        }
        0x02 | 0x03 | 0x05 | 0x0A => {
            while let (Some(attr), Some(&t)) = (u16_at(p, i), p.get(i + 2)) {
                let Some(j) = value_at(t, p, i + 3) else { return false };
                o.entry(attr, ATTR_NONE, t, ATTR_NONE, &p[i + 3..j]);
                i = j;
            }
        }
        0x04 => {
            if p == [0] {
                return all_ok(head);
            }
            while let (Some(&st), Some(attr)) = (p.get(i), u16_at(p, i + 1)) {
                o.entry(attr, st, ATTR_NONE, ATTR_NONE, &[]);
                i += 3;
            }
        }
        0x06 => {
            while let (Some(&dir), Some(attr)) = (p.get(i), u16_at(p, i + 1)) {
                i += 3;
                if dir == 0 {
                    let (Some(&t), Some(min), Some(max)) = (p.get(i), u16_at(p, i + 1), u16_at(p, i + 3)) else { return false };
                    let mut j = i + 5;
                    if analog(t) {
                        let Some(k) = value_at(t, p, j) else { return false };
                        j = k;
                    }
                    let mut v = min.to_le_bytes().to_vec();
                    v.extend_from_slice(&max.to_le_bytes());
                    v.extend_from_slice(&p[i + 5..j]);
                    o.entry(attr, ATTR_NONE, t, dir, &v);
                    i = j;
                } else {
                    let Some(timeout) = u16_at(p, i) else { return false };
                    o.entry(attr, ATTR_NONE, ATTR_NONE, dir, &timeout.to_le_bytes());
                    i += 2;
                }
            }
        }
        0x07 => {
            if p == [0] {
                return all_ok(head);
            }
            while let (Some(&st), Some(&dir), Some(attr)) = (p.get(i), p.get(i + 1), u16_at(p, i + 2)) {
                o.entry(attr, st, ATTR_NONE, dir, &[]);
                i += 4;
            }
        }
        0x08 => {
            while let (Some(&dir), Some(attr)) = (p.get(i), u16_at(p, i + 1)) {
                o.entry(attr, ATTR_NONE, ATTR_NONE, dir, &[]);
                i += 3;
            }
        }
        0x0B => {
            let (Some(&of), Some(&st)) = (p.first(), p.get(1)) else { return false };
            head[5] = st;
            head[6] = of;
            i = 2;
        }
        0x0D => {
            let Some(&complete) = p.first() else { return false };
            head[5] = complete;
            i = 1;
            while let (Some(attr), Some(&t)) = (u16_at(p, i), p.get(i + 2)) {
                o.entry(attr, ATTR_NONE, t, ATTR_NONE, &[]);
                i += 3;
            }
        }
        _ => return false,
    }
    i == p.len()
}

pub const DECODED: [u8; 12] = [0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x0A, 0x0B, 0x0D];

pub fn attrs_body(frame_seq: u32, z: &Zcl) -> Option<Vec<u8>> {
    if z.specific || !DECODED.contains(&z.cmd) {
        return None;
    }
    let mut head = [0u8; ATTRS_LEN];
    head[0..4].copy_from_slice(&frame_seq.to_le_bytes());
    head[5] = ATTR_NONE;
    head[6] = ATTR_NONE;
    let mut o = Out { b: Vec::new(), count: 0 };
    if !entries(z.cmd, &z.payload, &mut o, &mut head) {
        head[7] |= ATTRS_TRUNCATED;
    }
    head[4] = o.count;
    let mut b = head.to_vec();
    b.extend_from_slice(&o.b);
    Some(b)
}

fn table<K: std::fmt::Display>(out: &mut String, name: &str, doc: &str, items: impl IntoIterator<Item = (K, String)>) {
    let _ = writeln!(out, "\n// {doc}\nexport const {name}: Readonly<Record<number, string>> = {{");
    for (k, v) in items {
        let _ = writeln!(out, "  {k}: {v:?},");
    }
    let _ = writeln!(out, "}};");
}

pub fn names_ts() -> String {
    let mut o = String::new();
    o.push_str("// Generated from emulator/rs/web/src/zcl.rs by its test names_gen_ts_is_current;\n");
    o.push_str("// WEBEMU_WRITE_PROTOCOL=1 cargo test --manifest-path emulator/rs/web/Cargo.toml rewrites it.\n");
    let hex4 = |v: u16| format!("0x{v:04x}");
    let hex2 = |v: u8| format!("0x{v:02x}");
    table(&mut o, "CLUSTER", "cluster id to name", CLUSTERS.iter().map(|x| (hex4(x.0), x.1.to_string())));
    table(&mut o, "ZCL_GENERAL", "foundation command id to name", GENERAL.iter().map(|x| (hex2(x.0), x.1.to_string())));
    let _ = writeln!(o, "\nexport const TO_SERVER = {TO_SERVER};\nexport const TO_CLIENT = {TO_CLIENT};");
    table(
        &mut o,
        "ZCL_SPECIFIC",
        "cluster-specific command by cluster * 512 + direction * 256 + command (direction 0 to the server, 1 to the client)",
        SPECIFIC.iter().map(|x| (x.0 as u32 * 512 + x.1 as u32 * 256 + x.2 as u32, x.3.to_string())),
    );
    let _ = writeln!(o, "\nexport const GLOBAL = {GLOBAL};");
    table(
        &mut o,
        "ZCL_ATTR",
        "attribute by cluster * 65536 + attribute; the cluster GLOBAL holds those of every cluster",
        ATTR_NAMES.iter().map(|x| (x.0 as u64 * 65536 + x.1 as u64, x.2.to_string())),
    );
    table(&mut o, "ZCL_STATUS", "ZCL status code to name", STATUS.iter().map(|x| (hex2(x.0), x.1.to_string())));
    table(&mut o, "ZCL_TYPE", "ZCL data type to name", TYPES.iter().map(|x| (hex2(x.0), x.1.to_string())));
    table(&mut o, "ZDO", "ZDO cluster to name", ZDO.iter().map(|x| (hex4(x.0), x.1.to_string())));
    table(&mut o, "MAC_CMD", "MAC command to name", MAC_CMDS.iter().map(|x| (hex2(x.0), x.1.to_string())));
    table(&mut o, "NWK_CMD", "NWK command to name, from scenarios", (0..=255u8).filter_map(|c| nwk_cmd_name(c).map(|n| (hex2(c), n.to_string()))));
    table(&mut o, "APS_CMD", "APS command to name, from scenarios", (0..=255u8).filter_map(|c| aps_cmd_name(c).map(|n| (hex2(c), n.to_string()))));
    o
}
