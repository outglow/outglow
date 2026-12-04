use super::reporting::DEFAULT_REPORTS;

#[cfg(feature = "router")]
mod role {
    pub const NEIGHBORS: usize = 16;
    pub const HEARD: usize = 4;
    pub const ROUTES: usize = 16;
    pub const DISCOVERIES: usize = 6;
    pub const BTT: usize = 80;
    pub const HELD: usize = 10;
    pub const BCAST: usize = 8;
    pub const APS_DUPS: usize = 16;
    pub const GROUPS: usize = 8;
    pub const BINDINGS: usize = 16;
    pub const ADDR_MAP: usize = 4;
    pub const CANDIDATES: usize = 4;
    pub const MAX_TRANSFER: usize = 250;
    pub use super::children::{CHILDREN, INDIRECT};
    pub use super::acked::APS_ACKED;
}

#[cfg(not(feature = "router"))]
mod role {
    pub const NEIGHBORS: usize = 0;
    pub const HEARD: usize = 4;
    pub const ROUTES: usize = 0;
    pub const DISCOVERIES: usize = 0;
    pub const BTT: usize = 9;
    pub const HELD: usize = 0;
    pub const BCAST: usize = 0;
    pub const APS_DUPS: usize = 4;
    pub const GROUPS: usize = 8;
    pub const BINDINGS: usize = 8;
    pub const ADDR_MAP: usize = 2;
    pub const CANDIDATES: usize = 4;
    pub const MAX_TRANSFER: usize = 250;
    pub use super::children::{CHILDREN, INDIRECT};
    pub use super::acked::APS_ACKED;
}

#[cfg(feature = "parent")]
mod children {
    pub const CHILDREN: usize = 32;
    pub const INDIRECT: usize = 24;
}

#[cfg(not(feature = "parent"))]
mod children {
    pub const CHILDREN: usize = 0;
    pub const INDIRECT: usize = 0;
}

#[cfg(feature = "zcl-client")]
mod acked {
    pub const APS_ACKED: usize = 2;
}

#[cfg(not(feature = "zcl-client"))]
mod acked {
    pub const APS_ACKED: usize = 0;
}

mod set {
    include!(concat!(env!("OUT_DIR"), "/limits.rs"));
}

const fn or(set: Option<usize>, role: usize) -> usize {
    match set {
        Some(n) => n,
        None => role,
    }
}

pub const NEIGHBORS: usize = or(set::NEIGHBORS, role::NEIGHBORS);
pub const HEARD: usize = or(set::HEARD, role::HEARD);
pub const ROUTES: usize = or(set::ROUTES, role::ROUTES);
pub const DISCOVERIES: usize = or(set::DISCOVERIES, role::DISCOVERIES);
pub const BTT: usize = or(set::BTT, role::BTT);
pub const HELD: usize = or(set::HELD, role::HELD);
pub const BCAST: usize = or(set::BCAST, role::BCAST);
pub const APS_DUPS: usize = or(set::APS_DUPS, role::APS_DUPS);
pub const GROUPS: usize = or(set::GROUPS, role::GROUPS);
pub const BINDINGS: usize = or(set::BINDINGS, role::BINDINGS);
pub const ADDR_MAP: usize = or(set::ADDR_MAP, role::ADDR_MAP);
pub const CHILDREN: usize = or(set::CHILDREN, role::CHILDREN);
pub const INDIRECT: usize = or(set::INDIRECT, role::INDIRECT);
pub const CANDIDATES: usize = or(set::CANDIDATES, role::CANDIDATES);
pub const APS_ACKED: usize = or(set::APS_ACKED, role::APS_ACKED);
pub const MAX_TRANSFER: usize = or(set::MAX_TRANSFER, role::MAX_TRANSFER);

pub const INDIRECT_PER_CHILD: usize = 4;
pub const PENDING_SHORTS: usize = CHILDREN + INDIRECT;
#[cfg(feature = "green-power-proxy")]
pub const PROXIES: usize = 5;
#[cfg(not(feature = "green-power-proxy"))]
pub const PROXIES: usize = 0;
#[cfg(feature = "groups")]
pub const GROUP_TABLE: usize = GROUPS;
#[cfg(not(feature = "groups"))]
pub const GROUP_TABLE: usize = 0;
pub const SINKS: usize = 2;
pub const SINK_GROUPS: usize = 2;
pub const GP_SEEN: usize = 4;
pub const GP_PENDING: usize = 2;
pub const EVENTS: usize = 30;
pub const LINK_FRAMES: usize = 64;
pub const RING: usize = 64;
pub const ROWS: usize = 360;

#[cfg(feature = "zcl-client")]
pub const TRANSACTIONS: usize = 4;
#[cfg(not(feature = "zcl-client"))]
pub const TRANSACTIONS: usize = 0;
pub const CLIENT_ENDPOINTS: usize = if TRANSACTIONS == 0 { 0 } else { 4 };

pub(crate) const TABLES_BINDINGS: usize = if BINDINGS < 8 { BINDINGS } else { 8 };
pub(crate) const BINDINGS1: usize = BINDINGS - TABLES_BINDINGS;
const TABLES_LEN: usize = 1 + 2 * GROUPS + 12 * TABLES_BINDINGS + 6 * DEFAULT_REPORTS + 3 + 1;

const _: () = assert!(NEIGHBORS < 17, "a held frame marks the neighbours that relayed it in a u16");
const _: () = assert!(NEIGHBORS.is_multiple_of(super::diag::NEIGHBORS_PER_PAGE), "the diagnostics show whole pages of neighbours");
const _: () = assert!(TABLES_LEN <= super::nv::ITEM_MAX, "groups, bindings and the default reports fit the record NvItem::Tables");
const _: () = assert!(1 + 12 * BINDINGS1 <= super::nv::ITEM_MAX, "the bindings past the first eight fit the record NvItem::Bindings1");
const _: () = assert!(PROXIES < 6, "five records (NvItem::proxy) hold the proxy table");
const _: () = assert!(INDIRECT <= u8::MAX as usize, "the frames kept for one child are counted in a u8");
const _: () = assert!(cfg!(feature = "router") || ROUTES + DISCOVERIES + HELD + BCAST == 0, "without the feature router there is no routing table, no discovery and no frame held or queued for others");
const _: () = assert!(!cfg!(feature = "fragmentation") || MAX_TRANSFER > super::aps::SINGLE_MAX, "a fragmented transfer is longer than one frame");
const _: () = assert!(cfg!(feature = "zcl-client") || APS_ACKED == 0, "without the feature zcl-client nothing is sent with an APS acknowledgement");
const _: () = assert!(cfg!(feature = "parent") || CHILDREN + INDIRECT == 0, "without the feature parent there are no children and no frames kept for them");

#[cfg(feature = "profile-router-light")]
const _: () = assert!(
    GROUPS == 8 && TABLES_BINDINGS == 8 && BINDINGS == 16 && DEFAULT_REPORTS == 3 && CHILDREN == 32 && PROXIES == 5 && TABLES_LEN == 135,
    "the bulb's NV records keep their layout: 8 groups, 8 bindings in Tables and 8 in Bindings1, 3 default reports, 32 children, 5 proxies"
);

#[cfg(test)]
mod tests;
