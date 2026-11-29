use super::basic::BasicInfo;
use super::bdb::{Commissioning, CommissioningStatus, JoinLinkKey, Mode};
use super::zdo::PowerDescriptor;
use super::{zcl, zcl_codes, Core, Dest, Event, Handle, Holder, Link, NodeInfo, OtaState, PollRate, SendError, SendOptions, State};
use crate::hal::{AppItem, Hal, TxStatus, Wake};
use crate::util::Long;
#[doc = include_str!("../../docs/status.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status(pub u8);

impl Status {
    pub const SUCCESS: Status = Status(zcl::SUCCESS);
    pub const FAILURE: Status = Status(zcl::FAILURE);
    pub const MALFORMED_COMMAND: Status = Status(zcl::MALFORMED_COMMAND);
    pub const UNSUP_COMMAND: Status = Status(zcl::UNSUP_COMMAND);
    pub const INVALID_FIELD: Status = Status(zcl::INVALID_FIELD);
    pub const UNSUPPORTED_ATTRIBUTE: Status = Status(zcl::UNSUPPORTED_ATTRIBUTE);
    pub const INVALID_VALUE: Status = Status(zcl::INVALID_VALUE);
    pub const READ_ONLY: Status = Status(zcl::READ_ONLY);
    pub const INSUFFICIENT_SPACE: Status = Status(zcl::INSUFFICIENT_SPACE);
    pub const NOT_FOUND: Status = Status(zcl::NOT_FOUND);
    pub const UNREPORTABLE_ATTRIBUTE: Status = Status(zcl::UNREPORTABLE_ATTRIBUTE);
    pub const INVALID_DATA_TYPE: Status = Status(zcl::INVALID_DATA_TYPE);
    pub const UNSUPPORTED_CLUSTER: Status = Status(zcl::UNSUPPORTED_CLUSTER);
    pub const NOT_AUTHORIZED: Status = Status(zcl::NOT_AUTHORIZED);
}
#[doc = include_str!("../../docs/peer.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    pub short: u16,
    pub ep: u8,
    pub ext: Option<u64>,
}
#[doc = include_str!("../../docs/request.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Global(u8),
    Command(u8),
    Bind,
    Unbind,
}
#[doc = include_str!("../../docs/endpoint.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub id: u8,
    pub profile: u16,
    pub device_id: u16,
    pub device_version: u8,
    pub in_clusters: &'static [u16],
    pub out_clusters: &'static [u16],
}
#[doc = include_str!("../../docs/attr.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attr {
    pub ep: u8,
    pub cluster: u16,
    pub id: u16,
    pub mfr: Option<u16>,
}
#[doc = include_str!("../../docs/attr-info.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttrInfo {
    pub ty: u8,
    pub writable: bool,
    pub reportable: bool,
}
#[doc = include_str!("../../docs/report-default.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReportDefault {
    pub at: Attr,
    pub min_s: u16,
    pub max_s: u16,
    pub change: u32,
}

impl ReportDefault {
    #[doc = include_str!("../../docs/report-default-new.md")]
    pub const fn new(at: Attr, min_s: u16, max_s: u16, change: u32) -> ReportDefault {
        assert!(max_s == 0 || (max_s >= 0x003D && max_s <= 0xFFFE), "BDB 6.7: the maximum interval of a default report is 0 or 0x003D to 0xFFFE");
        assert!(max_s == 0 || min_s <= max_s, "the minimum interval of a default report is not past its maximum");
        ReportDefault { at, min_s, max_s, change }
    }
}
#[doc = include_str!("../../docs/zcl-command.md")]
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ZclCommand<'a> {
    pub src: u16,
    pub src_ep: u8,
    pub ep: u8,
    pub cluster: u16,
    pub mfr: Option<u16>,
    pub id: u8,
    pub seq: u8,
    pub unicast: bool,
    pub to_client: bool,
    pub global: bool,
    pub payload: &'a [u8],
}

impl ZclCommand<'_> {
    #[doc = include_str!("../../docs/zcl-command-respond.md")]
    pub fn respond(&self, rsp: &mut Long, id: u8) {
        let toward = if self.to_client { 0 } else { zcl_codes::FC_TO_CLIENT };
        let fc = zcl_codes::FC_CLUSTER | zcl_codes::FC_NO_DEFAULT_RESPONSE | toward;
        match self.mfr {
            Some(code) => {
                rsp.u8(fc | zcl_codes::FC_MANUFACTURER);
                rsp.u16(code);
            }
            None => rsp.u8(fc),
        }
        rsp.bytes(&[self.seq, id]);
    }
}
#[doc = include_str!("../../docs/application.md")]
pub trait Application {
    fn endpoint(&self, index: usize) -> Option<Endpoint>;

    fn attributes(&self, ep: u8, cluster: u16, mfr: Option<u16>, each: &mut dyn FnMut(u16, AttrInfo));

    fn read<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, out: &mut Long);

    #[doc = include_str!("../../docs/app-check.md")]
    fn check(&self, _at: Attr, _value: &[u8]) -> Status {
        Status::SUCCESS
    }

    fn write<H: Hal>(&mut self, cx: &mut Cx<'_, H>, at: Attr, value: &[u8]);

    fn commands(&self, _ep: u8, _cluster: u16, _generated: bool) -> &[u8] {
        &[]
    }

    fn command<H: Hal>(&mut self, cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long) -> Option<Status>;

    fn manufacturer(&self, _ep: u8, _cluster: u16, _code: u16) -> bool {
        false
    }

    fn tick<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _now: u32) {}

    fn restore<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _joined: bool) {}

    #[doc = include_str!("../../docs/app-factory-reset.md")]
    fn factory_reset<H: Hal>(&mut self, _cx: &mut Cx<'_, H>) {}

    fn settled(&self) -> bool {
        true
    }

    fn ready(&self) -> bool {
        true
    }

    fn tables_bytes(&self) -> [u8; 3] {
        [0; 3]
    }

    fn tables_bytes_loaded(&mut self, _bytes: [Option<u8>; 3]) {}
    #[doc = include_str!("../../docs/app-raw-frame.md")]
    fn raw_frame<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _mpdu: &[u8], _rssi: i8) -> bool {
        false
    }
    #[doc = include_str!("../../docs/app-next-deadline.md")]
    fn next_deadline(&self, _now: u32, _joined: bool) -> Option<u32> {
        None
    }
    #[doc = include_str!("../../docs/app-wants-poll.md")]
    fn wants_poll(&self, _joined: bool) -> bool {
        false
    }
    #[doc = include_str!("../../docs/app-announces.md")]
    fn announces(&self, _at: Attr) -> bool {
        false
    }
    #[doc = include_str!("../../docs/app-spreads-reports.md")]
    fn spreads_reports(&self) -> bool {
        true
    }
    #[doc = include_str!("../../docs/app-default-reports.md")]
    fn default_reports(&self) -> &'static [ReportDefault] {
        &[]
    }
    #[doc = include_str!("../../docs/app-commissioning.md")]
    fn commissioning(&self) -> Commissioning {
        Commissioning::AUTO
    }
    #[doc = include_str!("../../docs/app-commissioned.md")]
    fn commissioned<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _status: CommissioningStatus) {}
    #[doc = include_str!("../../docs/app-event.md")]
    fn event<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _event: Event<'_>) {}
    #[doc = include_str!("../../docs/app-ota-allowed.md")]
    fn ota_allowed(&self, _stage: super::OtaStage) -> bool {
        true
    }
    #[doc = include_str!("../../docs/app-basic.md")]
    fn basic(&self, _node: &NodeInfo) -> Option<BasicInfo> {
        None
    }
    #[doc = include_str!("../../docs/app-power-descriptor.md")]
    fn power_descriptor(&self, node: &NodeInfo) -> PowerDescriptor {
        PowerDescriptor::of(node)
    }
    #[doc = include_str!("../../docs/app-reset-to-defaults.md")]
    fn reset_to_defaults<H: Hal>(&mut self, _cx: &mut Cx<'_, H>) {}
    #[doc = include_str!("../../docs/app-accepts.md")]
    fn accepts(&self, _ep: u8, _cluster: u16, _request: Request, _from: Peer) -> bool {
        true
    }
    #[doc = include_str!("../../docs/app-woke.md")]
    fn woke<H: Hal>(&mut self, _cx: &mut Cx<'_, H>, _why: Wake) {}

    #[doc(hidden)]
    fn dump_state(&self, _w: &mut dyn core::fmt::Write) -> core::fmt::Result {
        Ok(())
    }
}

#[doc = include_str!("../../docs/diag-counter.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagCounter {
    First,
    Second,
}

pub(crate) fn endpoints(app: &impl Application) -> impl Iterator<Item = Endpoint> + '_ {
    (0..).map_while(|index| app.endpoint(index))
}
#[doc = include_str!("../../docs/cx.md")]
pub struct Cx<'a, H: Hal> {
    core: &'a mut Core<H>,
    held: bool,
}

impl<'a, H: Hal> Cx<'a, H> {
    pub(crate) fn new(core: &'a mut Core<H>) -> Self {
        Cx { core, held: false }
    }

    pub(crate) fn held(&self) -> bool {
        self.held
    }

    pub fn now(&mut self) -> u32 {
        self.core.hal.now_ms()
    }

    pub fn joined(&self) -> bool {
        self.core.state == State::Up
    }

    pub fn link(&self) -> Link {
        Link::of(self.core.state)
    }

    pub fn stay_awake(&mut self, who: Holder, ms: u32) {
        self.core.stay_awake(who, ms);
    }

    pub fn release(&mut self, who: Holder) {
        self.core.awake.release(who);
    }

    pub fn set_poll(&mut self, rate: PollRate) {
        self.core.awake.set_rate(rate);
    }
    #[doc = include_str!("../../docs/cx-poll-at-most.md")]
    pub fn poll_at_most(&mut self, ms: Option<u32>) {
        self.core.awake.poll_at_most(ms);
    }
    #[doc = include_str!("../../docs/cx-sender.md")]
    pub fn sender(&self) -> Option<Peer> {
        self.core.sender()
    }
    #[doc = include_str!("../../docs/cx-short-of.md")]
    pub fn short_of(&self, ext: u64) -> Option<u16> {
        self.core.resolve(ext)
    }
    #[doc = include_str!("../../docs/cx-ext-of.md")]
    pub fn ext_of(&self, short: u16) -> Option<u64> {
        self.core.ext_known(short)
    }
    #[doc = include_str!("../../docs/cx-ask-address.md")]
    pub fn ask_address(&mut self, ext: u64) {
        self.core.zdo_nwk_addr_request(ext);
    }

    pub fn has_binding(&self, ep: u8, cluster: u16) -> bool {
        self.bindings_of(ep, cluster).next().is_some()
    }

    pub fn bound_to(&self, ep: u8, cluster: u16, src: u16) -> bool {
        self.bindings_of(ep, cluster).any(|b| self.core.resolve(b.dst) == Some(src))
    }

    #[doc = include_str!("../../docs/cx-bound-nodes.md")]
    pub fn bound_nodes(&self, ep: u8, cluster: u16) -> impl Iterator<Item = Option<u16>> + '_ {
        self.bindings_of(ep, cluster).map(|b| if b.group { None } else { self.core.resolve(b.dst) })
    }

    fn bindings_of(&self, ep: u8, cluster: u16) -> impl Iterator<Item = &super::Binding> + '_ {
        self.core.bindings.iter().filter(move |b| b.used && b.src_ep == ep && b.cluster == cluster)
    }

    pub fn node(&self) -> &NodeInfo {
        &self.core.node
    }

    #[doc = include_str!("../../docs/cx-identify.md")]
    pub fn identify(&mut self, ep: u8, seconds: u16) {
        let _ = self.core.identify_start(ep, seconds);
    }

    pub fn identify_time(&mut self, ep: u8) -> u16 {
        self.core.identify_time(ep)
    }

    pub fn identifying(&mut self, ep: u8) -> bool {
        self.core.identify_left(ep).is_some()
    }

    pub fn commission(&mut self, mode: Mode) {
        self.core.commission(mode);
    }

    #[doc = include_str!("../../docs/factory-reset.md")]
    pub fn factory_reset(&mut self) {
        self.core.factory_reset();
    }

    pub fn commissioning_status(&self) -> CommissioningStatus {
        self.core.commissioning_status()
    }

    pub fn is_on_a_network(&mut self) -> bool {
        self.core.is_on_a_network()
    }

    pub fn join_link_key_type(&self) -> Option<JoinLinkKey> {
        self.core.join_link_key_type()
    }

    pub fn hold_reply(&mut self) {
        self.held = true;
    }

    pub fn nv_load(&mut self, item: AppItem, buf: &mut [u8]) -> Option<usize> {
        self.core.hal.nv_load(item.into(), buf)
    }

    #[doc = include_str!("../../docs/cx-nv-store.md")]
    pub fn nv_store(&mut self, item: AppItem, data: &[u8]) -> bool {
        self.core.nv_put_id(item.into(), data)
    }

    #[doc = include_str!("../../docs/cx-nv-store-uncounted.md")]
    pub fn nv_store_uncounted(&mut self, item: AppItem, data: &[u8]) {
        self.core.hal.nv_store(item.into(), data);
    }

    pub fn tables_changed(&mut self) {
        self.core.tables_dirty = true;
    }

    pub fn changed(&mut self, at: Attr) {
        self.core.report_changed(at);
    }

    pub fn reset_reporting(&mut self) {
        self.core.reset_default_reports();
        self.core.tables_dirty = true;
    }

    pub fn groups(&self) -> impl Iterator<Item = u16> + '_ {
        self.core.groups.iter().copied().filter(|g| *g != 0)
    }

    pub fn groups_free(&self) -> usize {
        self.core.groups.iter().filter(|g| **g == 0).count()
    }

    pub fn in_group(&self, group: u16) -> bool {
        group != 0 && self.core.groups.contains(&group)
    }

    pub fn group_status(&self, group: u16) -> Status {
        Status(self.core.group_status(group))
    }

    pub fn group_add(&mut self, group: u16) -> Status {
        Status(self.core.group_add(group))
    }

    pub fn group_remove(&mut self, group: u16) {
        self.core.groups.iter_mut().filter(|g| **g == group).for_each(|g| *g = 0);
        self.core.tables_dirty = true;
    }

    pub fn groups_clear(&mut self) {
        self.core.groups = [0; super::GROUP_TABLE];
        self.core.tables_dirty = true;
    }

    pub fn relays_lost(&self) -> u32 {
        self.core.diag.relays_lost()
    }

    pub fn mac_retries_x100(&self) -> u32 {
        self.core.diag.average_retries_x100()
    }

    pub fn uptime_s(&mut self) -> u32 {
        self.core.uptime_s()
    }

    pub fn event(&mut self, kind: u8, a: u16, b: u16) {
        self.core.log_event(kind, a, b);
    }

    pub fn count(&mut self, counter: DiagCounter, n: u32) {
        let i = match counter {
            DiagCounter::First => super::diag::k::APP_FIRST,
            DiagCounter::Second => super::diag::k::APP_SECOND,
        };
        self.core.diag.add_n(i, n);
    }

    pub fn neighbors(&self) -> usize {
        self.core.live_neighbors()
    }

    pub fn children(&self) -> usize {
        self.core.child_count()
    }

    pub fn allows_children(&self) -> bool {
        self.core.allows_children()
    }

    pub fn allow_children(&mut self, allow: bool) {
        self.core.set_allow_children(allow);
        self.core.tables_dirty = true;
    }

    pub fn short(&self) -> u16 {
        self.core.nib.short
    }

    pub fn pan(&self) -> u16 {
        self.core.nib.pan
    }

    pub fn parent_information(&self) -> u8 {
        self.core.parent_information()
    }

    pub fn end_device_timeout(&self) -> Option<super::EndDeviceTimeout> {
        self.core.end_device_timeout()
    }

    pub fn ota_state(&self) -> OtaState {
        self.core.ota_state()
    }

    pub fn random(&mut self) -> u32 {
        self.core.hal.random()
    }

    #[doc = include_str!("../../docs/cx-send.md")]
    pub fn send(&mut self, ep: u8, to: Dest, cluster: u16, command: u8, payload: &[u8], options: SendOptions) -> Result<Handle, SendError> {
        self.core.client_send(ep, to, cluster, command, payload, options)
    }

    pub fn aps_data(&mut self, dst: u16, dst_ep: u8, cluster: u16, profile: u16, src_ep: u8, payload: &[u8]) {
        self.core.aps_data(dst, dst_ep, cluster, profile, src_ep, payload);
    }

    pub fn next_zcl_seq(&mut self) -> u8 {
        self.core.zcl_seq = self.core.zcl_seq.wrapping_add(1);
        self.core.zcl_seq
    }

    pub fn transmit_raw(&mut self, mpdu: &[u8]) -> TxStatus {
        self.core.hal.transmit(mpdu)
    }

    pub fn rx_drained(&self) -> bool {
        self.core.rx_drained
    }

    pub fn extra_pan(&mut self, pan: u16) {
        self.core.hal.extra_pan(pan);
    }
}
