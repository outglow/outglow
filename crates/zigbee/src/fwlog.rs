use crate::hal::{trace, ResetCause, Trace};
use crate::stack::{ble_ev, ev as diag, CommissioningStatus, Link, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

impl Level {
    pub const ALL: [Level; 4] = [Level::Error, Level::Warn, Level::Info, Level::Debug];

    pub const fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    Sys,
    Net,
    Neighbor,
    Route,
    Child,
    Security,
    Nv,
    Zcl,
    Light,
    Report,
    Ota,
    Frame,
    Mac,
    Flash,
    Ble,
}

impl Sub {
    pub const ALL: [Sub; 15] = [
        Sub::Sys,
        Sub::Net,
        Sub::Neighbor,
        Sub::Route,
        Sub::Child,
        Sub::Security,
        Sub::Nv,
        Sub::Zcl,
        Sub::Light,
        Sub::Report,
        Sub::Ota,
        Sub::Frame,
        Sub::Mac,
        Sub::Flash,
        Sub::Ble,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Sub::Sys => "sys",
            Sub::Net => "net",
            Sub::Neighbor => "nbr",
            Sub::Route => "route",
            Sub::Child => "child",
            Sub::Security => "sec",
            Sub::Nv => "nv",
            Sub::Zcl => "zcl",
            Sub::Light => "light",
            Sub::Report => "report",
            Sub::Ota => "ota",
            Sub::Frame => "frame",
            Sub::Mac => "mac",
            Sub::Flash => "flash",
            Sub::Ble => "ble",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Detail,
    Seq,
    Src,
    Peer,
    Aux,
}

impl Slot {
    pub const fn name(self) -> &'static str {
        match self {
            Slot::Detail => "detail",
            Slot::Seq => "seq",
            Slot::Src => "src",
            Slot::Peer => "peer",
            Slot::Aux => "aux",
        }
    }

    pub const fn bits(self) -> u32 {
        match self {
            Slot::Detail | Slot::Seq => 8,
            Slot::Src | Slot::Peer => 16,
            Slot::Aux => 32,
        }
    }

    pub fn of(self, t: &Trace) -> u32 {
        match self {
            Slot::Detail => t.detail as u32,
            Slot::Seq => t.seq as u32,
            Slot::Src => t.src as u32,
            Slot::Peer => t.peer as u32,
            Slot::Aux => t.aux,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Dec,
    Hex,
    Addr,
    Signed,
    Enum(&'static str),
    Cluster,
    Command,
    TxAux,
    Ticks,
}

impl Show {
    pub const fn name(self) -> &'static str {
        match self {
            Show::Dec => "dec",
            Show::Hex => "hex",
            Show::Addr => "addr",
            Show::Signed => "signed",
            Show::Enum(_) => "enum",
            Show::Cluster => "cluster",
            Show::Command => "command",
            Show::TxAux => "txaux",
            Show::Ticks => "ticks",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arg {
    pub name: &'static str,
    pub slot: Slot,
    pub show: Show,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Def {
    pub id: u8,
    pub name: &'static str,
    pub level: Level,
    pub levels: &'static [(u8, Level)],
    pub sub: Sub,
    pub text: &'static str,
    pub args: &'static [Arg],
}

impl Def {
    pub fn level_of(&self, detail: u8) -> Level {
        self.levels.iter().find(|l| l.0 == detail).map_or(self.level, |l| l.1)
    }
}

pub const DIAG: u8 = 0x80;

pub mod why {
    pub const BOOT: u8 = 0;
    pub const RETRY: u8 = 1;
    pub const SEARCH: u8 = 2;
    pub const HOME_FOUND: u8 = 3;
    pub const NEXT_CHANNEL: u8 = 4;
    pub const ASSOCIATING: u8 = 5;
    pub const POLLED: u8 = 6;
    pub const ASSOCIATED: u8 = 7;
    pub const REJOINED: u8 = 8;
    pub const NETWORK_KEY: u8 = 9;
    pub const RESUMED: u8 = 10;
    pub const JOIN: u8 = 11;
    pub const COLD_START: u8 = 12;
    pub const NO_PARENT: u8 = 13;
    pub const PARENT_LOST: u8 = 14;
    pub const PARENT_LAPSED: u8 = 15;
    pub const LEFT_TO_REJOIN: u8 = 16;
    pub const PARENT_LEFT: u8 = 17;
    pub const ADDRESS_CONFLICT: u8 = 18;
    pub const KEY_STALE: u8 = 19;
}

pub mod ota {
    pub const RETRIES: u8 = 0;
    pub const ABORTED: u8 = 1;
    pub const REFUSED: u8 = 2;
    pub const NO_SERVER: u8 = 3;
    pub const NO_ROOM: u8 = 4;
    pub const BUSY: u8 = 5;
}

pub mod rreq {
    pub const STRANGER: u8 = 0;
    pub const NOT_LISTED: u8 = 1;
    pub const NOT_CHEAPER: u8 = 2;
    pub const NO_ROOM: u8 = 3;
}

pub mod rrep {
    pub const TAKEN: u8 = 0;
    pub const RELAYED: u8 = 1;
    pub const NOT_OURS: u8 = 2;
    pub const NO_ROUTE: u8 = 3;
    pub const NOT_CHEAPER: u8 = 4;
}

pub mod ring {
    pub const MAGIC: u32 = 0x5452_4345;
    pub const HEAD: usize = 4;
    pub const FIRST: usize = 8;
    pub const ENTRY: usize = 16;
    pub const ENTRIES: usize = 512;
    pub const LEN: usize = FIRST + ENTRIES * ENTRY;
    pub const TICKS_PER_US: u32 = 16;

    pub const fn at(index: u32) -> usize {
        FIRST + (index as usize % ENTRIES) * ENTRY
    }

    pub fn encode(tick: u32, t: &super::Trace) -> [u32; 4] {
        let ([s0, s1], [p0, p1]) = (t.src.to_le_bytes(), t.peer.to_le_bytes());
        [tick, u32::from_le_bytes([t.kind, t.detail, t.seq, 0]), u32::from_le_bytes([s0, s1, p0, p1]), t.aux]
    }

    pub fn decode(w: [u32; 4]) -> (u32, super::Trace) {
        let [kind, detail, seq, _] = w[1].to_le_bytes();
        let [s0, s1, p0, p1] = w[2].to_le_bytes();
        (w[0], super::Trace { kind, detail, seq, src: u16::from_le_bytes([s0, s1]), peer: u16::from_le_bytes([p0, p1]), aux: w[3] })
    }
}

pub type Values = &'static [(u32, &'static str)];

pub const ENUMS: &[(&str, Values)] = &[
    (
        "state",
        &[
            (State::Down as u32, "down"),
            (State::Scan as u32, "scan"),
            (State::AssocPoll as u32, "association poll"),
            (State::AssocWait as u32, "association wait"),
            (State::WaitKey as u32, "waiting for the key"),
            (State::Up as u32, "up"),
            (State::Rejoin as u32, "on its network, rejoining"),
        ],
    ),
    (
        "why",
        &[
            (why::BOOT as u32, "boot"),
            (why::RETRY as u32, "no network yet, tries again in a few seconds"),
            (why::SEARCH as u32, "looking for its network"),
            (why::HOME_FOUND as u32, "back on its network"),
            (why::NEXT_CHANNEL as u32, "next channel"),
            (why::ASSOCIATING as u32, "association request sent"),
            (why::POLLED as u32, "polled for the response"),
            (why::ASSOCIATED as u32, "associated"),
            (why::REJOINED as u32, "rejoined"),
            (why::NETWORK_KEY as u32, "network key"),
            (why::RESUMED as u32, "network restored from NV"),
            (why::JOIN as u32, "looks for a network to join"),
            (why::COLD_START as u32, "started on its network, rejoins it first"),
            (why::NO_PARENT as u32, "no parent answered, rejoins again later"),
            (why::PARENT_LOST as u32, "its parent failed it too often in a row, looks for a parent in a scan of its network"),
            (why::PARENT_LAPSED as u32, "its parent may have forgotten it and it has a frame to send, rejoins it first"),
            (why::LEFT_TO_REJOIN as u32, "told by its parent to leave and rejoin, looks for a parent in a scan of its network"),
            (why::PARENT_LEFT as u32, "its parent left the network, looks for a parent in a scan of its network"),
            (why::ADDRESS_CONFLICT as u32, "another device has its address: waits for its parent to give it a new one, then rejoins through a scan for one"),
            (why::KEY_STALE as u32, "its parent speaks under a newer network key, or answers no longer come: rejoins it first, then through the Trust Center"),
        ],
    ),
    (
        "tx",
        &[
            (trace::TX_OK as u32, "ok"),
            (trace::TX_NO_ACK as u32, "no ACK"),
            (trace::TX_BUSY as u32, "channel busy"),
            (trace::TX_FOR_CHILD as u32, "held for a sleepy child"),
            (trace::TX_TOO_LONG as u32, "too long, not sent"),
            (trace::TX_COUNTER_HELD as u32, "its frame counter not stored in NV, not sent"),
        ],
    ),
    (
        "drop",
        &[
            (trace::DROP_RADIUS as u32, "radius spent"),
            (trace::DROP_SOURCE_ROUTE as u32, "bad source route index"),
            (trace::DROP_ROUTE_REPLY as u32, "route reply not ours"),
            (trace::DROP_UNAUTHENTICATED_CHILD as u32, "unauthenticated child"),
            (trace::DROP_TOO_LONG as u32, "too long to hold"),
            (trace::DROP_NO_OTHER_ROUTER as u32, "towards a concentrator, no other router"),
            (trace::DROP_NO_ROUTE as u32, "no route"),
            (trace::DROP_ROUTE_RECORD as u32, "route record with no way on"),
            (trace::DROP_UNREPORTED as u32, "failed, reported to nobody"),
            (trace::DROP_CHANNEL_BUSY as u32, "channel busy"),
            (trace::DROP_PARENT_LINK as u32, "not acknowledged by the parent (parent link failure)"),
            (trace::DROP_PARENT_LAPSED as u32, "its parent may have forgotten it, rejoins first"),
            (trace::DROP_NO_PARENT as u32, "no parent: rejoining, or waiting for its next try"),
        ],
    ),
    (
        "held",
        &[(trace::FAIL_EXPIRED as u32, "expired"), (trace::FAIL_EVICTED as u32, "evicted"), (trace::FAIL_NO_ROOM as u32, "no room")],
    ),
    (
        "rx",
        &[
            (trace::RX_REPLAY as u32, "replayed frame counter"),
            (trace::RX_BAD_MIC as u32, "bad MIC"),
            (trace::RX_UNKNOWN_KEY as u32, "unknown key"),
            (trace::RX_ECHO as u32, "our own frame"),
            (trace::RX_OWN_ADDRESS as u32, "from our address"),
            (trace::RX_NOT_SECURED as u32, "not secured"),
            (trace::RX_NOT_UP as u32, "not in a network"),
            (trace::RX_NOT_A_CHILD as u32, "not a child of ours"),
            (trace::RX_FOR_ANOTHER as u32, "for another device, and an end device relays nothing"),
            (trace::RX_FROM_END_DEVICE as u32, "sent by an end device to its parent"),
            (trace::RX_ROUTER_COMMAND as u32, "a command for routers only"),
            (trace::RX_NOT_FROM_PARENT as u32, "a leave request an end device takes only from its parent"),
        ],
    ),
    ("bcast", &[(1, "dropped, broadcast table full"), (2, "sent at once, broadcast queue full")]),
    (
        "nwkstatus",
        &[
            (crate::nwk::STATUS_NO_ROUTE as u32, "no route"),
            (crate::nwk::STATUS_TREE_LINK_FAILURE as u32, "tree link failure"),
            (crate::nwk::STATUS_LINK_FAILURE as u32, "link failure"),
            (crate::nwk::STATUS_SOURCE_ROUTE_FAILURE as u32, "source route failure"),
            (crate::nwk::STATUS_MANY_TO_ONE_FAILURE as u32, "many-to-one route failure"),
            (crate::nwk::STATUS_ADDRESS_CONFLICT as u32, "address conflict"),
            (crate::nwk::STATUS_UNKNOWN_COMMAND as u32, "unknown command"),
        ],
    ),
    ("reset", &[(ResetCause::PowerOn as u32, "power on"), (ResetCause::Watchdog as u32, "watchdog"), (ResetCause::Software as u32, "software")]),
    (
        "nv",
        &[
            (crate::hal::NvItem::Network as u32, "Network"),
            (crate::hal::NvItem::Counters as u32, "Counters"),
            (crate::hal::NvItem::Tables as u32, "Tables"),
            (crate::hal::NvItem::Children as u32, "Children"),
            (crate::stack::LightApp::SCENES.get() as u32, "Scenes (light)"),
            (crate::hal::NvItem::Proxy0 as u32, "Proxy0"),
            (crate::hal::NvItem::OtaProgress as u32, "OtaProgress"),
            (crate::hal::NvItem::Proxy1 as u32, "Proxy1"),
            (crate::hal::NvItem::Proxy2 as u32, "Proxy2"),
            (crate::hal::NvItem::Proxy3 as u32, "Proxy3"),
            (crate::hal::NvItem::Proxy4 as u32, "Proxy4"),
            (crate::hal::NvItem::GpKeys as u32, "GpKeys"),
            (crate::hal::NvItem::Children1 as u32, "Children1"),
            (crate::hal::NvItem::Children2 as u32, "Children2"),
            (crate::hal::NvItem::Diagnostics as u32, "Diagnostics"),
            (crate::hal::NvItem::Boot as u32, "Boot"),
            (crate::hal::NvItem::Reports as u32, "Reports"),
            (crate::stack::LightApp::SETTINGS.get() as u32, "Settings (light)"),
            (19, "Sense (light)"),
        ],
    ),
    (
        "bdb",
        &[
            (CommissioningStatus::Success as u32, "success"),
            (CommissioningStatus::InProgress as u32, "in progress"),
            (CommissioningStatus::NotAaCapable as u32, "not capable of the method"),
            (CommissioningStatus::NoNetwork as u32, "no network found"),
            (CommissioningStatus::TargetFailure as u32, "target failure"),
            (CommissioningStatus::FormationFailure as u32, "formation failure"),
            (CommissioningStatus::NoIdentifyQueryResponse as u32, "no identify query response"),
            (CommissioningStatus::BindingTableFull as u32, "binding table full"),
            (CommissioningStatus::NoScanResponse as u32, "no scan response"),
            (CommissioningStatus::NotPermitted as u32, "not permitted"),
            (CommissioningStatus::TclkExFailure as u32, "trust centre link key exchange failed"),
            (CommissioningStatus::NotOnANetwork as u32, "not on a network"),
            (CommissioningStatus::OnANetwork as u32, "on a network"),
        ],
    ),
    ("link", &[(Link::Up as u32, "up"), (Link::Searching as u32, "searching"), (Link::Down as u32, "down")]),
    ("flash", &[(0, "program"), (1, "erase")]),
    ("ble", &[(0, "advertising"), (1, "connection event"), (2, "mesh send"), (3, "mesh listen")]),
    ("onoff", &[(0, "off"), (1, "on")]),
    ("colour", &[(0, "hue and saturation"), (1, "xy"), (2, "colour temperature")]),
    ("route", &[(crate::stack::ROUTE_ACTIVE as u32, "active"), (crate::stack::ROUTE_DISCOVERY as u32, "being discovered")]),
    (
        "rreq",
        &[
            (rreq::STRANGER as u32, "the sender is not its neighbour (R22 3.6.3.5.2)"),
            (rreq::NOT_LISTED as u32, "outgoing cost 0, no link status of the sender lists it (R22 3.6.3.5.2)"),
            (rreq::NOT_CHEAPER as u32, "a copy no cheaper than one taken"),
            (rreq::NO_ROOM as u32, "no room in the route discovery table"),
        ],
    ),
    (
        "rrep",
        &[
            (rrep::TAKEN as u32, "its route is found"),
            (rrep::RELAYED as u32, "passed on towards the originator"),
            (rrep::NOT_OURS as u32, "no discovery of it under way"),
            (rrep::NO_ROUTE as u32, "no route entry waits for it"),
            (rrep::NOT_CHEAPER as u32, "no cheaper than one taken"),
        ],
    ),
    ("rejoin", &[(0, "unsecured"), (1, "secured")]),
    ("start", &[(0, "cold"), (1, "warm")]),
    ("good", &[(0, "bad"), (1, "good")]),
    ("childhow", &[(0, "associated"), (1, "rejoined unsecured"), (2, "rejoined secured")]),
    ("device", &[(0, "end device"), (1, "router")]),
    ("keyhow", &[(0, "while joining"), (1, "for a key update")]),
    ("keepalive", &[(1, "a data poll"), (2, "an end device timeout request")]),
    ("tclk", &[(0, "received"), (1, "refused: the same as the old one"), (2, "verified"), (3, "given up")]),
    (
        "otafail",
        &[
            (ota::RETRIES as u32, "no answer to its block requests"),
            (ota::ABORTED as u32, "the server aborted"),
            (ota::REFUSED as u32, "no image for it"),
            (ota::NO_SERVER as u32, "no server found"),
            (ota::NO_ROOM as u32, "the image does not fit"),
            (ota::BUSY as u32, "the staging area is taken by another transfer"),
        ],
    ),
];

#[cfg(any(feature = "fwlog", doc))]
macro_rules! put {
    ($t:ident, Detail, $v:expr) => {
        $t.detail = $v as u8
    };
    ($t:ident, Seq, $v:expr) => {
        $t.seq = $v as u8
    };
    ($t:ident, Src, $v:expr) => {
        $t.src = $v as u16
    };
    ($t:ident, Peer, $v:expr) => {
        $t.peer = $v as u16
    };
    ($t:ident, Aux, $v:expr) => {
        $t.aux = $v as u32
    };
}

macro_rules! events {
    ($($name:ident = $id:expr, $level:ident $([$($dv:expr => $dl:ident),*])?, $sub:ident, $fun:ident($($arg:ident: $ty:ty => $slot:ident($show:expr)),*), $text:literal;)*) => {
        pub mod id {
            #[allow(unused_imports)]
            use super::*;
            $(pub const $name: u8 = $id;)*
        }

        pub const EVENTS: &[Def] = {
            #[allow(unused_imports)]
            use Show::*;
            &[$(Def {
                id: $id,
                name: stringify!($name),
                level: Level::$level,
                levels: &[$($(($dv, Level::$dl)),*)?],
                sub: Sub::$sub,
                text: $text,
                args: &[$(Arg { name: stringify!($arg), slot: Slot::$slot, show: $show }),*],
            }),*]
        };

        #[cfg(any(feature = "fwlog", doc))]
        #[allow(clippy::unnecessary_cast, clippy::too_many_arguments)]
        pub mod ev {
            #[allow(unused_imports)]
            use super::*;
            $(
                #[inline(always)]
                pub fn $fun($($arg: $ty),*) -> Trace {
                    #[allow(unused_mut)]
                    let mut t = Trace { kind: id::$name, ..Trace::default() };
                    $(put!(t, $slot, $arg);)*
                    t
                }
            )*

            #[inline(always)]
            pub fn diag(kind: u8, a: u16, b: u16) -> Trace {
                Trace { kind: DIAG.wrapping_add(kind), src: a, peer: b, ..Trace::default() }
            }
        }
    };
}

events! {
    RELAY = trace::RELAY, Debug, Frame, relay(seq: u8 => Seq(Dec), src: u16 => Src(Addr), from: u16 => Peer(Addr), radius: u32 => Aux(Dec)),
        "relays seq {seq} of {src} heard from {from}, radius {radius}";
    TX = trace::TX, Debug [1 => Warn, 2 => Warn, 4 => Warn], Frame, tx(status: u8 => Detail(Enum("tx")), seq: u8 => Seq(Dec), src: u16 => Src(Addr), to: u16 => Peer(Addr), radio: u32 => Aux(TxAux)),
        "sent seq {seq} of {src} to {to}: {status}{radio}";
    DROP = trace::DROP, Warn, Frame, drop(why: u8 => Detail(Enum("drop")), seq: u8 => Seq(Dec), src: u16 => Src(Addr), at: u16 => Peer(Addr), aux: u32 => Aux(Dec)),
        "dropped seq {seq} of {src} at {at}: {why}";
    HOLD = trace::HOLD, Debug, Frame, hold(retries: u8 => Detail(Dec), seq: u8 => Seq(Dec), src: u16 => Src(Addr), next: u16 => Peer(Addr)),
        "holds seq {seq} of {src} for {next}, {retries} retries left";
    HELD_FAIL = trace::HELD_FAIL, Warn, Frame, held_fail(why: u8 => Detail(Enum("held")), seq: u8 => Seq(Dec), src: u16 => Src(Addr), next: u16 => Peer(Addr)),
        "gave up held seq {seq} of {src} for {next}: {why}";
    NWK_STATUS = trace::NWK_STATUS, Info, Frame, nwk_status(status: u8 => Seq(Enum("nwkstatus")), to: u16 => Src(Addr), about: u16 => Peer(Addr)),
        "network status to {to}: {status} about {about}";
    RX_DROP = trace::RX_DROP, Debug [2 => Warn, 3 => Warn], Frame, rx_drop(why: u8 => Detail(Enum("rx")), seq: u8 => Seq(Dec), src: u16 => Src(Addr), from: u16 => Peer(Addr)),
        "rejected seq {seq} of {src} from {from}: {why}";
    BROADCAST = trace::BROADCAST, Warn, Frame, broadcast(what: u8 => Detail(Enum("bcast")), seq: u8 => Seq(Dec), src: u16 => Src(Addr)),
        "broadcast seq {seq} of {src}: {what}";
    FLASH = 16, Debug, Flash, flash(op: u8 => Detail(Enum("flash")), sector: u16 => Peer(Hex), took: u32 => Aux(Ticks)),
        "flash {op} of sector {sector} took {took}";
    BLE = 17, Debug, Ble, ble(what: u8 => Detail(Enum("ble")), took: u32 => Aux(Ticks)),
        "radio lent to BLE for {what}, {took}";
    MAC = 18, Debug [1 => Warn, 2 => Warn], Mac, mac(status: u8 => Detail(Enum("tx")), seq: u8 => Seq(Dec), len: u16 => Src(Dec), to: u16 => Peer(Addr), radio: u32 => Aux(TxAux)),
        "MAC seq {seq} to {to}, {len} B: {status}{radio}";

    STATE = 0x20, Info, Net, state(from: State => Detail(Enum("state")), to: State => Seq(Enum("state")), why: u8 => Src(Enum("why"))),
        "state {from} → {to}: {why}";
    JOIN_TRY = 0x21, Info, Net, join_try(channel: u8 => Detail(Dec), lqi: u8 => Seq(Dec), parent: u16 => Src(Addr), pan: u16 => Peer(Hex)),
        "asks {parent} on channel {channel} (PAN {pan}, LQI {lqi}) to let it join";
    ASSOCIATED = 0x22, Info, Net, associated(short: u16 => Src(Addr), parent: u16 => Peer(Addr)),
        "associated as {short} with {parent}, waits for the network key";
    JOIN_REFUSED = 0x23, Warn, Net, join_refused(status: u8 => Detail(Hex), parent: u16 => Peer(Addr)),
        "association refused by {parent}: status {status}";
    NETWORK = 0x24, Info, Net, network(channel: u8 => Detail(Dec), depth: u8 => Seq(Dec), short: u16 => Src(Addr), pan: u16 => Peer(Hex), update: u8 => Aux(Dec)),
        "network: {short} on channel {channel}, PAN {pan}, depth {depth}, update {update}";
    BEACON = 0x25, Debug, Net, beacon(channel: u8 => Detail(Dec), lqi: u8 => Seq(Dec), short: u16 => Src(Addr), pan: u16 => Peer(Hex), permit: bool => Aux(Enum("onoff"))),
        "beacon of {short} on channel {channel}, PAN {pan}, LQI {lqi}, joining {permit}";
    SCAN = 0x26, Debug, Net, scan(channel: u8 => Detail(Dec)),
        "beacon request on channel {channel}";
    PARENT = 0x2f, Info, Neighbor, parent(lqi: u8 => Seq(Dec), short: u16 => Src(Addr)),
        "neighbour {short} added as its parent, LQI {lqi}";
    COMMISSIONING = 0x27, Info [CommissioningStatus::NoNetwork as u8 => Warn, CommissioningStatus::NotPermitted as u8 => Warn, CommissioningStatus::TclkExFailure as u8 => Warn], Net, commissioning(status: CommissioningStatus => Detail(Enum("bdb"))),
        "commissioning: {status}";
    TIMEOUT_ASKED = 0x29, Info, Net, timeout_asked(value: u8 => Detail(Dec), parent: u16 => Peer(Addr)),
        "asks its parent {parent} to keep it for the timeout of enumeration {value}";
    TIMEOUT_ANSWER = 0x2a, Info [1 => Warn], Net, timeout_answer(status: u8 => Detail(Hex), info: u8 => Seq(Hex), parent: u16 => Peer(Addr)),
        "its parent {parent} answers the timeout request with status {status}, parent information {info}";
    TIMEOUT_UNANSWERED = 0x2b, Warn, Net, timeout_unanswered(parent: u16 => Peer(Addr)),
        "its parent {parent} did not answer the timeout request, the timeout is taken as not set";
    KEEPALIVE = 0x2c, Debug, Net, keepalive(how: u8 => Detail(Enum("keepalive")), parent: u16 => Peer(Addr)),
        "keeps its place at its parent {parent} by {how}";
    KEEPALIVE_FAILED = 0x2d, Warn, Net, keepalive_failed(failures: u8 => Detail(Dec), parent: u16 => Peer(Addr)),
        "its parent {parent} did not take the keepalive: parent link failure, {failures} in a row";
    PARENT_LAPSED = 0x2e, Warn, Net, parent_lapsed(parent: u16 => Peer(Addr)),
        "no keepalive taken for its whole timeout: its parent {parent} may have forgotten it, the next frame starts with a rejoin";
    PARENT_LOST = 0x37, Warn, Net, parent_lost(failures: u8 => Detail(Dec), parent: u16 => Peer(Addr)),
        "its parent {parent} failed it {failures} times in a row: taken for lost";
    APP_LINK = 0x28, Info, Net, app_link(from: Link => Detail(Enum("link")), to: Link => Seq(Enum("link"))),
        "the application is told the link is {to} (was {from})";
    LINK = 0x30, Debug, Neighbor, link(out: u8 => Detail(Dec), lqi: u8 => Seq(Dec), short: u16 => Src(Addr), measured: u8 => Peer(Dec), incoming: u8 => Aux(Dec)),
        "link status of {short}: outgoing cost {out}, incoming cost {incoming} (LQI {lqi}, as advertised), measured cost {measured} (0 before 16 attempts)";
    ROUTE = 0x31, Info, Route, route(status: u8 => Detail(Enum("route")), many_to_one: bool => Seq(Dec), dst: u16 => Src(Addr), next: u16 => Peer(Addr)),
        "route to {dst} via {next}: {status}";
    ROUTE_EXPIRED = 0x32, Debug, Route, route_expired(dst: u16 => Src(Addr)),
        "route discovery for {dst} ran out";
    ROUTE_DROPPED = 0x33, Info, Route, route_dropped(dst: u16 => Src(Addr), next: u16 => Peer(Addr)),
        "route to {dst} via {next} dropped";
    ROUTE_REQUEST_DROPPED = 0x35, Debug, Route, route_request_dropped(why: u8 => Detail(Enum("rreq")), id: u8 => Seq(Dec), src: u16 => Src(Addr), from: u16 => Peer(Addr), dst: u16 => Aux(Addr)),
        "route request {id} of {src} for {dst} heard from {from} dropped: {why}";
    ROUTE_REPLY = 0x36, Debug, Route, route_reply(what: u8 => Detail(Enum("rrep")), cost: u8 => Seq(Dec), resp: u16 => Src(Addr), from: u16 => Peer(Addr), orig: u16 => Aux(Addr)),
        "route reply of {resp} for {orig} heard from {from}, path cost {cost}: {what}";
    ADDRESS = 0x34, Warn, Net, address(old: u16 => Src(Addr), new: u16 => Peer(Addr)),
        "its address {old} is taken, now {new}";
    CHILD_JOINED = 0x38, Info, Child, child_joined(how: u8 => Detail(Enum("childhow")), router: bool => Seq(Enum("device")), short: u16 => Src(Addr)),
        "child {short} ({router}) {how}";
    CHILD_GONE = 0x39, Info, Child, child_gone(short: u16 => Src(Addr)),
        "child {short} removed";
    CHILD_AGED = 0x3a, Warn, Child, child_aged(short: u16 => Src(Addr), silent_s: u32 => Aux(Dec)),
        "child {short} silent for {silent_s} s, aged out";
    KEY = 0x40, Info, Security, key(how: u8 => Detail(Enum("keyhow")), seq: u8 => Seq(Dec)),
        "network key {seq} from the trust centre {how}";
    TCLK = 0x41, Info [1 => Warn, 3 => Warn], Security, tclk(what: u8 => Detail(Enum("tclk"))),
        "trust centre link key {what}";
    COUNTERS = 0x42, Info, Security, counters(nwk: u32 => Aux(Dec)),
        "outgoing frame counters continue past the stored mark: NWK at {nwk}";
    COUNTERS_AHEAD = 0x43, Debug, Security, counters_ahead(nwk: u32 => Aux(Dec)),
        "frame counters stored ahead up to {nwk}";
    NV_STORE = 0x48, Debug, Nv, nv_store(item: u8 => Detail(Enum("nv")), len: u16 => Src(Dec)),
        "NV record {item} written, {len} B";
    NV_PAIR = 0x49, Debug, Nv, nv_pair(a: u8 => Detail(Enum("nv")), b: u8 => Seq(Enum("nv")), len: u16 => Src(Dec)),
        "NV records {a} and {b} written, {len} B";
    NV_ERASE = 0x4a, Warn, Nv, nv_erase(),
        "NV erased but for the frame counters";
    ZCL = 0x50, Info, Zcl, zcl(cmd: u8 => Detail(Command), ep: u8 => Seq(Dec), src: u16 => Src(Addr), cluster: u16 => Peer(Cluster), fc: u8 => Aux(Hex)),
        "{cluster}: {cmd} from {src} to endpoint {ep}";
    LIGHT = 0x51, Info, Light, light(on: bool => Detail(Enum("onoff")), level: u8 => Seq(Dec), mireds: u16 => Src(Dec), mode: u8 => Peer(Enum("colour"))),
        "light {on}, level {level}, {mireds} mireds, {mode}";
    REPORT = 0x52, Debug, Report, report(ep: u8 => Detail(Dec), cluster: u16 => Src(Cluster), attr: u16 => Peer(Hex), value: u32 => Aux(Dec)),
        "report of {cluster} attribute {attr} = {value} from endpoint {ep}";
    REPORT_HELD = 0x53, Info, Report, report_held(ep: u8 => Detail(Dec), bindings: u8 => Seq(Hex), cluster: u16 => Src(Cluster)),
        "report of {cluster} from endpoint {ep} held for bindings {bindings}, their addresses unknown";
    REPORT_LATE = 0x54, Info, Report, report_late(ep: u8 => Detail(Dec), cluster: u16 => Src(Cluster), dst: u16 => Peer(Addr), attr: u16 => Aux(Hex)),
        "held report of {cluster} attribute {attr} from endpoint {ep} sent to {dst}, its address learnt";
    OTA_QUERY = 0x58, Debug, Ota, ota_query(),
        "OTA: asks for a newer image";
    OTA_START = 0x59, Info, Ota, ota_start(kib: u16 => Src(Dec), at_kib: u16 => Peer(Dec), version: u32 => Aux(Hex)),
        "OTA: downloads version {version}, {kib} KiB, from {at_kib} KiB";
    OTA_PROGRESS = 0x5a, Info, Ota, ota_progress(percent: u8 => Detail(Dec), offset: u32 => Aux(Dec)),
        "OTA: {percent} % ({offset} B)";
    OTA_END = 0x5b, Info [0 => Error], Ota, ota_end(good: bool => Detail(Enum("good"))),
        "OTA: downloaded image {good}, upgrade end sent";
    OTA_WAIT = 0x5c, Info, Ota, ota_wait(seconds: u32 => Aux(Dec)),
        "OTA: the server says upgrade in {seconds} s";
    OTA_APPLY = 0x5d, Warn, Ota, ota_apply(),
        "OTA: activates the new image and restarts";
    OTA_FAIL = 0x5e, Info [0 => Warn, 1 => Warn, 4 => Warn], Ota, ota_fail(why: u8 => Detail(Enum("otafail"))),
        "OTA: stops, {why}";
    BOOT = 0x60, Info, Sys, boot(cause: ResetCause => Detail(Enum("reset")), warm: bool => Seq(Enum("start")), step: u8 => Src(Dec), factory_reset: bool => Peer(Enum("onoff"))),
        "boot after {cause} ({warm} start), power cycle step {step}, factory reset {factory_reset}";
    LOOP_SLOW = 0x61, Warn [1 => Error], Sys, loop_slow(late: bool => Detail(Dec), ms: u16 => Src(Dec), watchdog_ms: u16 => Peer(Dec)),
        "main loop took {ms} ms (watchdog at {watchdog_ms} ms)";

    DIAG_START = DIAG + diag::START, Info, Sys, diag_start(cause: u16 => Src(Enum("reset")), resets: u16 => Peer(Dec)),
        "stack starts after {cause}, reset {resets}";
    DIAG_UP = DIAG + diag::UP, Info, Net, diag_up(short: u16 => Src(Addr), parent: u16 => Peer(Addr)),
        "network up as {short}, parent {parent}";
    DIAG_REJOIN = DIAG + diag::REJOIN, Warn, Net, diag_rejoin(secure: u16 => Src(Enum("rejoin"))),
        "rejoins, {secure}";
    DIAG_LEFT = DIAG + diag::LEFT, Warn, Net, diag_left(short: u16 => Src(Addr)),
        "left the network as {short}";
    DIAG_NEIGHBOR_ADDED = DIAG + diag::NEIGHBOR_ADDED, Info, Neighbor, diag_neighbor_added(short: u16 => Src(Addr), lqi: u16 => Peer(Dec)),
        "neighbour {short} added, LQI {lqi}";
    DIAG_NEIGHBOR_STALE = DIAG + diag::NEIGHBOR_STALE, Warn, Neighbor, diag_neighbor_stale(short: u16 => Src(Addr), lqi: u16 => Peer(Dec)),
        "neighbour {short} silent, LQI {lqi}";
    DIAG_NEIGHBOR_REMOVED = DIAG + diag::NEIGHBOR_REMOVED, Info, Neighbor, diag_neighbor_removed(short: u16 => Src(Addr), lqi: u16 => Peer(Dec)),
        "neighbour {short} removed, LQI {lqi}";
    DIAG_ROUTE_DISCOVERY = DIAG + diag::ROUTE_DISCOVERY, Info, Route, diag_route_discovery(dst: u16 => Src(Addr)),
        "route discovery for {dst}";
    DIAG_STATUS_RX = DIAG + diag::STATUS_RX, Warn, Net, diag_status_rx(status: u16 => Src(Enum("nwkstatus")), about: u16 => Peer(Addr)),
        "network status received: {status} about {about}";
    DIAG_STATUS_TX = DIAG + diag::STATUS_TX, Info, Net, diag_status_tx(status: u16 => Src(Enum("nwkstatus")), about: u16 => Peer(Addr)),
        "network status sent: {status} about {about}";
    DIAG_KEY_SWITCH = DIAG + diag::KEY_SWITCH, Info, Security, diag_key_switch(seq: u16 => Src(Dec)),
        "switched to network key {seq}";
    DIAG_CHANNEL = DIAG + diag::CHANNEL, Warn, Net, diag_channel(channel: u16 => Src(Dec)),
        "moves to channel {channel}";
    DIAG_PAN = DIAG + diag::PAN, Warn, Net, diag_pan(pan: u16 => Src(Hex)),
        "PAN identifier now {pan}";
    DIAG_CONFLICT = DIAG + diag::CONFLICT, Warn, Net, diag_conflict(short: u16 => Src(Addr)),
        "address conflict on {short}";
    DIAG_BLE_CONNECT = DIAG + ble_ev::CONNECT, Info, Ble, diag_ble_connect(n: u16 => Src(Dec)),
        "BLE connection {n}";
    DIAG_BLE_DISCONNECT = DIAG + ble_ev::DISCONNECT, Info, Ble, diag_ble_disconnect(n: u16 => Src(Dec)),
        "BLE disconnection {n}";
    DIAG_BLE_LOST = DIAG + ble_ev::LOST, Warn, Ble, diag_ble_lost(n: u16 => Src(Dec)),
        "BLE link lost ({n})";
    DIAG_TX_FAIL = DIAG + diag::TX_FAIL, Warn, Frame, diag_tx_fail(to: u16 => Src(Addr), status: u16 => Peer(Enum("tx"))),
        "delivery to {to} failed: {status}";
    DIAG_IDENTIFY = DIAG + diag::IDENTIFY, Info, Zcl, diag_identify(),
        "identifies itself";
}

pub fn def(id: u8) -> Option<&'static Def> {
    EVENTS.iter().find(|d| d.id == id)
}

pub fn values(name: &str) -> Option<Values> {
    ENUMS.iter().find(|e| e.0 == name).map(|e| e.1)
}

#[cfg(test)]
mod tests;
