use std::collections::BTreeSet;
use std::mem::size_of;

use crate::sim::SimHal;
use zigbee::stack::memory::Part;
use zigbee::Stack;

const HAL_OF_THE_TEST: &str = "stack.core.hal";
const COUNTED_WITHOUT_THE_HAL: [&str; 2] = ["stack", "stack.core"];

#[cfg(feature = "sense")]
const SENSE: usize = 892;
#[cfg(not(feature = "sense"))]
const SENSE: usize = 0;

#[cfg(feature = "router")]
const BTT: usize = 80;
#[cfg(not(feature = "router"))]
const BTT: usize = 9;

#[cfg(feature = "sleepy")]
const AWAKE: usize = 32;
#[cfg(not(feature = "sleepy"))]
const AWAKE: usize = 0;

const WITHOUT_THE_ROUTER_S_TABLES: usize = (80 - BTT) * 8;

const NO_POINTER_SIZED_FIELD_SO_THE_SAME_ON_THE_CHIP: [Part; 31] = [
    ("stack.app", 412, 1),
    ("stack.app.scenes", 20, 8),
    ("stack.app.cmds", 12, 8),
    ("stack.core.nib", 96, 1),
    ("stack.core.scan_found", 32, 4),
    ("stack.core.neighbors", 64, 16),
    ("stack.core.routing", 3448, 1),
    ("stack.core.routing.routes", 12, 16),
    ("stack.core.routing.discoveries", 12, 6),
    ("stack.core.routing.held", 176, 10),
    ("stack.core.routing.bcast", 176, 8),
    ("stack.core.seen", 8, BTT),
    ("stack.core.aps_dups", 8, 16),
    ("stack.core.groups", 2, 8),
    ("stack.core.bindings", 16, 8),
    ("stack.core.addr_map", 16, 4),
    ("stack.core.parent.children", 40, 32),
    ("stack.core.parent.polled", 2, 32),
    ("stack.core.parent.indirect", 152, 24),
    ("stack.core.ota", 64, 1),
    ("stack.core.gp", 920, 1),
    ("stack.core.gp.proxies", 96, 5),
    ("stack.core.gp.tx", 72, 1),
    ("stack.core.touchlink", 32, 1),
    ("stack.core.reports", 24, 14),
    ("stack.core.deferred", 18, 1),
    ("stack.core.diag", 636, 1),
    ("stack.core.diag.n", 4, 46),
    ("stack.core.diag.events", 12, 30),
    ("stack.core.sense", SENSE, 1),
    ("stack.core.awake", AWAKE, 1),
];

#[cfg(feature = "sense")]
const POINTER_SIZED_FIELDS_SO_AT_MOST_THE_SIZE_ON_A_64_BIT_HOST: [(&str, usize, usize); 6] = [
    ("stack", 15408 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES, 15344 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES),
    ("stack.core", 15024 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES, 14960 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES),
    ("stack.core.node", 96, 72),
    ("stack.core.key", 184, 180),
    ("stack.core.parent", 5064, 5056),
    ("stack.core.frag", 840, 820),
];

#[cfg(not(feature = "sense"))]
const POINTER_SIZED_FIELDS_SO_AT_MOST_THE_SIZE_ON_A_64_BIT_HOST: [(&str, usize, usize); 6] = [
    ("stack", 14520 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES, 14452 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES),
    ("stack.core", 14136 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES, 14068 + AWAKE - WITHOUT_THE_ROUTER_S_TABLES),
    ("stack.core.node", 96, 72),
    ("stack.core.key", 184, 180),
    ("stack.core.parent", 5064, 5056),
    ("stack.core.frag", 840, 820),
];

const DIRECTLY_IN_THE_CORE: usize = 2;

fn measured() -> Vec<Part> {
    let all = Stack::<SimHal>::MEMORY;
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
    assert_eq!(Stack::<SimHal>::MEMORY.iter().filter(|p| p.0 == HAL_OF_THE_TEST).map(|p| (p.1, p.2)).collect::<Vec<_>>(), [(size_of::<SimHal>(), 1)]);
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
    assert_eq!(size_of::<zigbee::BlackBox>(), 5976);
    assert_eq!(zigbee::stack::blackbox::BOX_LEN, 24 + 16 * 36 + 64 * 16 + 360 * 12);
    assert_eq!(12 + zigbee::stack::RETAIN_MAX, 483);
}

