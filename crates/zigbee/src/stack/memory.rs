use core::mem::size_of;

use super::{
    Application, diag, gp, join, ota, parent, touchlink, Binding, Core, Deferred, Discovery, Held, NodeInfo, Neighbor, Nib, Report, Route, Seen, Stack, ADDR_MAP,
    APS_DUPS, BCAST, BINDINGS, BTT, CHILDREN, DISCOVERIES, GROUP_TABLE, HEARD, HELD, INDIRECT, NEIGHBORS, REPORTS, ROUTES,
};
use crate::aes::Aes128;
use crate::hal::Hal;

pub type Part = (&'static str, usize, usize);

pub const PARTS: usize = 40;
#[doc = include_str!("../../docs/memory-outside-profiles.md")]
pub const OUTSIDE_PROFILES: usize = size_of::<super::finding_binding::FindBind>() + size_of::<super::sender::Sender>();
pub const OUTSIDE_PROFILES_PADDING: usize = 2 * (core::mem::align_of::<u64>() - 1);

impl<H: Hal, A: Application> Stack<H, A> {
    pub const MEMORY: [Part; PARTS] = [
        ("stack", size_of::<Stack<H, A>>(), 1),
        ("stack.core", size_of::<Core<H>>(), 1),
        ("stack.core.hal", size_of::<H>(), 1),
        ("stack.app", size_of::<A>(), 1),
        ("stack.core.node", size_of::<NodeInfo>(), 1),
        ("stack.core.nib", size_of::<Nib>(), 1),
        ("stack.core.key", size_of::<Aes128>(), 1),
        ("stack.core.scan_found", size_of::<Option<join::Candidate>>(), join::CANDIDATES),
        ("stack.core.neighbors", size_of::<Neighbor>(), NEIGHBORS),
        ("stack.core.upstream", size_of::<super::upstream::Upstream>(), 1),
        ("stack.core.upstream.heard", size_of::<Option<super::upstream::Heard>>(), HEARD),
        ("stack.core.routing", size_of::<super::routing::Routing>(), 1),
        ("stack.core.routing.routes", size_of::<Route>(), ROUTES),
        ("stack.core.routing.discoveries", size_of::<Discovery>(), DISCOVERIES),
        ("stack.core.routing.held", size_of::<Held>(), HELD),
        ("stack.core.routing.bcast", size_of::<Held>(), BCAST),
        ("stack.core.seen", size_of::<Seen>(), BTT),
        ("stack.core.aps_dups", size_of::<Seen>(), APS_DUPS),
        ("stack.core.groups", size_of::<u16>(), GROUP_TABLE),
        ("stack.core.bindings", size_of::<Binding>(), BINDINGS),
        ("stack.core.addr_map", size_of::<(u64, u16)>(), ADDR_MAP),
        ("stack.core.parent", size_of::<parent::Parent>(), 1),
        ("stack.core.parent.children", size_of::<parent::Child>(), CHILDREN),
        ("stack.core.parent.polled", size_of::<u16>(), CHILDREN),
        ("stack.core.parent.indirect", size_of::<parent::Indirect>(), INDIRECT),
        ("stack.core.ota", size_of::<ota::Ota>(), 1),
        ("stack.core.gp", size_of::<gp::Gp>(), 1),
        ("stack.core.gp.proxies", size_of::<gp::ProxyEntry>(), gp::PROXIES),
        ("stack.core.gp.tx", size_of::<Option<gp::Queued>>(), 1),
        ("stack.core.touchlink", size_of::<Option<touchlink::Transaction>>(), 1),
        ("stack.core.frag", size_of::<super::frag::Frag>(), 1),
        ("stack.core.reports", size_of::<Report>(), REPORTS),
        ("stack.core.deferred", size_of::<Option<Deferred>>(), 1),
        ("stack.core.diag", size_of::<diag::Diag>(), 1),
        ("stack.core.diag.n", size_of::<u32>(), diag::COUNTERS),
        ("stack.core.diag.events", size_of::<diag::Event>(), diag::EVENTS),
        ("stack.core.awake", size_of::<super::awake::Awake>(), 1),
        ("stack.core.window", size_of::<super::window::Window>(), 1),
        ("stack.core.poll", size_of::<super::poll::Poll>(), 1),
        ("stack.core.client", size_of::<super::client::Client>(), 1),
    ];
}
