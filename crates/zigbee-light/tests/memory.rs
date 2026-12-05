use zigbee_light::LightApp;
use std::collections::BTreeSet;
use std::mem::size_of;

use crate::sim::SimHal;
use zigbee::stack::memory::Part;
use zigbee::Stack;

const HAL_OF_THE_TEST: &str = "stack.core.hal";
const COUNTED_WITHOUT_THE_HAL: [&str; 2] = ["stack", "stack.core"];

#[cfg(feature = "router")]
const BTT: usize = 80;
#[cfg(not(feature = "router"))]
const BTT: usize = 9;

#[cfg(feature = "sleepy")]
const AWAKE: usize = 36;
#[cfg(not(feature = "sleepy"))]
const AWAKE: usize = 0;

#[cfg(feature = "sleepy")]
const WINDOW: usize = 4;
#[cfg(not(feature = "sleepy"))]
const WINDOW: usize = 0;
const WINDOW_ON_A_HOST: usize = 2 * WINDOW;
const SECOND_REPORTS_RECORD: usize = 11 * 28;
const OWED_IN_A_U16: usize = 14 * 4;
const SECOND_BINDINGS_RECORD: usize = (zigbee::stack::limits::BINDINGS - 8) * 16;

#[cfg(feature = "sleepy")]
const POLL: usize = 24;
#[cfg(not(feature = "sleepy"))]
const POLL: usize = 0;

#[cfg(feature = "router")]
mod role {
    pub const NEIGHBORS: (usize, usize) = (64, 16);
    pub const ROUTING: usize = 3448;
    pub const ROUTES: (usize, usize) = (12, 16);
    pub const DISCOVERIES: (usize, usize) = (12, 6);
    pub const HELD: (usize, usize) = (176, 10);
    pub const BCAST: (usize, usize) = (176, 8);
    pub const APS_DUPS: usize = 16;
    pub const ADDR_MAP: usize = 4;
    pub const BLACK_BOX: usize = 5976;
    pub const WITHOUT_THE_ROUTER: usize = 0;
}
#[cfg(not(feature = "router"))]
mod role {
    pub const NEIGHBORS: (usize, usize) = (48, 0);
    pub const ROUTING: usize = 0;
    pub const ROUTES: (usize, usize) = (0, 0);
    pub const DISCOVERIES: (usize, usize) = (0, 0);
    pub const HELD: (usize, usize) = (0, 0);
    pub const BCAST: (usize, usize) = (0, 0);
    pub const APS_DUPS: usize = 4;
    pub const ADDR_MAP: usize = 2;
    pub const BLACK_BOX: usize = 5400;
    pub const WITHOUT_THE_ROUTER: usize = 4592;
}
use role::*;

#[cfg(feature = "parent")]
const CHILDREN: (usize, usize, usize) = (40, 32, 24);
#[cfg(not(feature = "parent"))]
const CHILDREN: (usize, usize, usize) = (0, 0, 0);
#[cfg(feature = "parent")]
const INDIRECT: usize = 152;
#[cfg(not(feature = "parent"))]
const INDIRECT: usize = 0;
#[cfg(feature = "parent")]
const PARENT: (usize, usize) = (5064, 5056);
#[cfg(not(feature = "parent"))]
const PARENT: (usize, usize) = (1, 1);
#[cfg(feature = "parent")]
const WITHOUT_THE_PARENT: usize = 0;
#[cfg(not(feature = "parent"))]
const WITHOUT_THE_PARENT: usize = 5056;
#[cfg(feature = "zcl-client")]
const CLIENT: (usize, usize) = (448, 364);
#[cfg(not(feature = "zcl-client"))]
const CLIENT: (usize, usize) = (0, 0);
#[cfg(feature = "finding-binding")]
const FIND_BIND: (usize, usize) = (88, 68);
#[cfg(not(feature = "finding-binding"))]
const FIND_BIND: (usize, usize) = (0, 0);

#[cfg(feature = "green-power-proxy")]
mod proxy {
    pub const GP: usize = 920;
    pub const PROXIES: (usize, usize) = (96, 5);
    pub const TX: usize = 72;
    pub const WITHOUT_THE_PROXY: usize = 0;
}
#[cfg(not(feature = "green-power-proxy"))]
mod proxy {
    pub const GP: usize = 0;
    pub const PROXIES: (usize, usize) = (0, 0);
    pub const TX: usize = 0;
    pub const WITHOUT_THE_PROXY: usize = 920;
}
use proxy::*;

#[cfg(feature = "diagnostics")]
const DIAG: (usize, usize, usize) = (636, 46, 12);
#[cfg(not(feature = "diagnostics"))]
const DIAG: (usize, usize, usize) = (12, 0, 0);
const WITHOUT_THE_DIAGNOSTICS: usize = 636 - DIAG.0;

#[cfg(all(feature = "fragmentation", feature = "router"))]
const FRAG: (usize, usize) = (840, 820);
#[cfg(all(feature = "fragmentation", not(feature = "router")))]
const FRAG: (usize, usize) = (840 - 280, 820 - 272);
#[cfg(not(feature = "fragmentation"))]
const FRAG: (usize, usize) = (0, 0);
const WITHOUT_THE_FRAGMENTATION: (usize, usize) = (840 - FRAG.0, 820 - FRAG.1);

#[cfg(feature = "ota-client")]
const OTA_CLIENT: usize = 72;
#[cfg(not(feature = "ota-client"))]
const OTA_CLIENT: usize = 0;
#[cfg(all(feature = "ota-client", feature = "sleepy"))]
const OTA_POLICY: usize = 28;
#[cfg(not(all(feature = "ota-client", feature = "sleepy")))]
const OTA_POLICY: usize = 0;
const OTA: usize = OTA_CLIENT + OTA_POLICY;

#[cfg(feature = "touchlink-target")]
const TOUCHLINK: usize = 32;
#[cfg(not(feature = "touchlink-target"))]
const TOUCHLINK: usize = 0;

#[cfg(feature = "groups")]
const GROUPS: usize = 8;
#[cfg(not(feature = "groups"))]
const GROUPS: usize = 0;

const WITHOUT_THE_ROUTER_S_TABLES: usize = (80 - BTT) * 8;
const WITHOUT_THE_CLIENTS_AND_TARGETS: usize = 72 - OTA_CLIENT + 32 - TOUCHLINK + 2 * (8 - GROUPS);

const NO_POINTER_SIZED_FIELD_SO_THE_SAME_ON_THE_CHIP: [Part; 34] = [
    ("stack.app", 372, 1),
    ("stack.app.scenes", 20, 8),
    ("stack.app.cmds", 12, 8),
    ("stack.core.nib", 96, 1),
    ("stack.core.scan_found", 32, 4),
    ("stack.core.neighbors", NEIGHBORS.0, NEIGHBORS.1),
    ("stack.core.upstream", 128, 1),
    ("stack.core.upstream.heard", 24, 4),
    ("stack.core.routing", ROUTING, 1),
    ("stack.core.routing.routes", ROUTES.0, ROUTES.1),
    ("stack.core.routing.discoveries", DISCOVERIES.0, DISCOVERIES.1),
    ("stack.core.routing.held", HELD.0, HELD.1),
    ("stack.core.routing.bcast", BCAST.0, BCAST.1),
    ("stack.core.seen", 8, BTT),
    ("stack.core.aps_dups", 8, APS_DUPS),
    ("stack.core.groups", 2, GROUPS),
    ("stack.core.bindings", 16, zigbee::stack::limits::BINDINGS),
    ("stack.core.addr_map", 16, ADDR_MAP),
    ("stack.core.parent.children", CHILDREN.0, CHILDREN.1),
    ("stack.core.parent.polled", 2, CHILDREN.1),
    ("stack.core.parent.indirect", INDIRECT, CHILDREN.2),
    ("stack.core.ota", OTA, 1),
    ("stack.core.gp", GP, 1),
    ("stack.core.gp.proxies", PROXIES.0, PROXIES.1),
    ("stack.core.gp.tx", TX, 1),
    ("stack.core.touchlink", TOUCHLINK, 1),
    ("stack.core.reports", 28, 25),
    ("stack.core.deferred", 18, 1),
    ("stack.core.diag", DIAG.0, 1),
    ("stack.core.diag.n", 4, DIAG.1),
    ("stack.core.diag.events", DIAG.2, 30),
    ("stack.core.awake", AWAKE, 1),
    ("stack.core.window", WINDOW, 1),
    ("stack.core.poll", POLL, 1),
];

const POINTER_SIZED_FIELDS_SO_AT_MOST_THE_SIZE_ON_A_64_BIT_HOST: [(&str, usize, usize); 7] = [
    ("stack", 14784 + SECOND_REPORTS_RECORD + OWED_IN_A_U16 + SECOND_BINDINGS_RECORD + OTA_POLICY + AWAKE + POLL + WINDOW_ON_A_HOST + CLIENT.0 + FIND_BIND.0 - WITHOUT_THE_ROUTER_S_TABLES - WITHOUT_THE_PARENT - WITHOUT_THE_ROUTER - WITHOUT_THE_PROXY - WITHOUT_THE_FRAGMENTATION.0 - WITHOUT_THE_DIAGNOSTICS - WITHOUT_THE_CLIENTS_AND_TARGETS, 14704 + SECOND_REPORTS_RECORD + OWED_IN_A_U16 + SECOND_BINDINGS_RECORD + OTA_POLICY + AWAKE + POLL + WINDOW + CLIENT.1 + FIND_BIND.1 - WITHOUT_THE_ROUTER_S_TABLES - WITHOUT_THE_PARENT - WITHOUT_THE_ROUTER - WITHOUT_THE_PROXY - WITHOUT_THE_FRAGMENTATION.1 - WITHOUT_THE_DIAGNOSTICS - WITHOUT_THE_CLIENTS_AND_TARGETS),
    ("stack.core", 14400 + SECOND_REPORTS_RECORD + OWED_IN_A_U16 + SECOND_BINDINGS_RECORD + OTA_POLICY + AWAKE + POLL + WINDOW_ON_A_HOST + CLIENT.0 + FIND_BIND.0 - WITHOUT_THE_ROUTER_S_TABLES - WITHOUT_THE_PARENT - WITHOUT_THE_ROUTER - WITHOUT_THE_PROXY - WITHOUT_THE_FRAGMENTATION.0 - WITHOUT_THE_DIAGNOSTICS - WITHOUT_THE_CLIENTS_AND_TARGETS, 14320 + SECOND_REPORTS_RECORD + OWED_IN_A_U16 + SECOND_BINDINGS_RECORD + OTA_POLICY + AWAKE + POLL + WINDOW + CLIENT.1 + FIND_BIND.1 - WITHOUT_THE_ROUTER_S_TABLES - WITHOUT_THE_PARENT - WITHOUT_THE_ROUTER - WITHOUT_THE_PROXY - WITHOUT_THE_FRAGMENTATION.1 - WITHOUT_THE_DIAGNOSTICS - WITHOUT_THE_CLIENTS_AND_TARGETS),
    ("stack.core.client", CLIENT.0, CLIENT.1),
    ("stack.core.node", 96, 72),
    ("stack.core.key", 184, 180),
    ("stack.core.parent", PARENT.0, PARENT.1),
    ("stack.core.frag", FRAG.0, FRAG.1),
];

const DIRECTLY_IN_THE_CORE: usize = 2;

fn measured() -> Vec<Part> {
    let stack = Stack::<SimHal, LightApp>::MEMORY;
    let app = stack.iter().position(|p| p.0 == "stack.app").unwrap() + 1;
    let all: Vec<Part> = stack[..app].iter().chain(&LightApp::MEMORY).chain(&stack[app..]).copied().collect();
    let hal: usize = all.iter().filter(|p| p.0 == HAL_OF_THE_TEST).map(|p| p.1).sum();
    let without = |name: &str, octets: usize| octets - hal * usize::from(COUNTED_WITHOUT_THE_HAL.contains(&name));
    all.iter().filter(|p| p.0 != HAL_OF_THE_TEST).map(|&(name, each, count)| (name, without(name, each), count)).collect()
}

fn octets(parts: &[Part], name: &str) -> usize {
    parts.iter().filter(|p| p.0 == name).map(|p| p.1 * p.2).sum()
}

#[test]
fn parts_without_pointer_sized_fields_are_pinned_to_the_octet() {
    let now = measured();
    for (name, each, count) in &now {
        println!("{name}\t{each} B x {count}\t{} B", each * count);
    }
    let pinned: Vec<Part> = now.iter().filter(|p| NO_POINTER_SIZED_FIELD_SO_THE_SAME_ON_THE_CHIP.iter().any(|q| q.0 == p.0)).copied().collect();
    assert_eq!(pinned, NO_POINTER_SIZED_FIELD_SO_THE_SAME_ON_THE_CHIP);
}

#[test]
fn parts_with_pointer_sized_fields_are_held_to_an_upper_bound() {
    let now = measured();
    for (name, on_a_64_bit_host, on_the_chip) in POINTER_SIZED_FIELDS_SO_AT_MOST_THE_SIZE_ON_A_64_BIT_HOST {
        let is = octets(&now, name);
        println!("{name}\t{is} B here, at most {on_a_64_bit_host} B, {on_the_chip} B on the chip");
        assert!((on_the_chip..=on_a_64_bit_host).contains(&is), "{name}: {is} B is not between the {on_the_chip} B of the chip and the {on_a_64_bit_host} B of a 64-bit host");
    }
}

#[test]
fn every_part_is_pinned_one_way() {
    let exact = NO_POINTER_SIZED_FIELD_SO_THE_SAME_ON_THE_CHIP.iter().map(|p| p.0);
    let bounded = POINTER_SIZED_FIELDS_SO_AT_MOST_THE_SIZE_ON_A_64_BIT_HOST.iter().map(|p| p.0);
    let pinned: Vec<&str> = exact.chain(bounded).collect();
    let names: BTreeSet<&str> = pinned.iter().copied().collect();
    assert_eq!(names.len(), pinned.len());
    assert_eq!(names, measured().iter().map(|p| p.0).collect());
    assert_eq!(Stack::<SimHal, LightApp>::MEMORY.iter().filter(|p| p.0 == HAL_OF_THE_TEST).map(|p| (p.1, p.2)).collect::<Vec<_>>(), [(size_of::<SimHal>(), 1)]);
}

#[test]
fn the_parts_of_the_core_fit_in_it() {
    let now = measured();
    let direct = |p: &&Part| p.0.matches('.').count() == DIRECTLY_IN_THE_CORE && p.0.starts_with("stack.core.");
    let parts: usize = now.iter().filter(direct).map(|p| p.1 * p.2).sum();
    let core = octets(&now, "stack.core");
    assert!(parts <= core, "{parts} B of parts in a core of {core} B");
    assert!(core - parts < 512, "{} B of the core are in no part of the table", core - parts);
    let padding = octets(&now, "stack") - core - octets(&now, "stack.app");
    assert!(padding < size_of::<u64>(), "{padding} B of the stack are neither its core nor its application");
}

#[test]
fn the_statics_beside_the_stack_are_pinned_to_the_octet() {
    assert_eq!(size_of::<zigbee::BlackBox>(), if cfg!(feature = "blackbox") { BLACK_BOX } else { 0 });
    #[cfg(feature = "blackbox")]
    assert_eq!(zigbee::stack::blackbox::BOX_LEN, 24 + NEIGHBORS.1 * 36 + 64 * 16 + 360 * 12);
    assert_eq!(12 + zigbee::stack::RETAIN_MAX, if cfg!(feature = "diagnostics") { 483 } else { 12 });
}

