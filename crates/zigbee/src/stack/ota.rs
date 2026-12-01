use super::aps::PROFILE_ZDO;
use super::{Application, Core, Endpoint, OtaPolicy, OtaStage};
use crate::hal::{Hal, NvItem};
use crate::nwk;
use crate::util::{due, fresh, pack, Buf, Reader};

#[cfg(feature = "sleepy")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Choice(Option<OtaPolicy>);

#[cfg(feature = "sleepy")]
impl Choice {
    pub(crate) const NONE: Choice = Choice(None);

    pub(crate) fn get(self) -> Option<OtaPolicy> {
        self.0
    }

    pub(crate) fn set(&mut self, policy: OtaPolicy) {
        self.0 = Some(policy);
    }
}

#[cfg(not(feature = "sleepy"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Choice;

#[cfg(not(feature = "sleepy"))]
impl Choice {
    pub(crate) const NONE: Choice = Choice;

    #[inline(always)]
    pub(crate) fn get(self) -> Option<OtaPolicy> {
        None
    }

    #[inline(always)]
    pub(crate) fn set(&mut self, _policy: OtaPolicy) {}
}

pub(crate) const OTA: u16 = 0x0019;

const IMAGE_NOTIFY: u8 = 0x00;
const QUERY_NEXT_IMAGE_REQ: u8 = 0x01;
const QUERY_NEXT_IMAGE_RSP: u8 = 0x02;
const IMAGE_BLOCK_REQ: u8 = 0x03;
const IMAGE_BLOCK_RSP: u8 = 0x05;
const UPGRADE_END_REQ: u8 = 0x06;
const UPGRADE_END_RSP: u8 = 0x07;

const STATUS_SUCCESS: u8 = 0x00;
const STATUS_ABORT: u8 = 0x95;
const STATUS_INVALID_IMAGE: u8 = 0x96;
const STATUS_WAIT_FOR_DATA: u8 = 0x97;

const FIELD_BLOCK_PERIOD: u8 = 0x02;

const READ_ATTRIBUTES_RSP: u8 = 0x01;
const FC_CLIENT_RSP: u8 = 0x10;
const UNSUPPORTED_ATTRIBUTE: u8 = 0x86;
const UPGRADE_SERVER_ID: u16 = 0x0000;
const FILE_OFFSET: u16 = 0x0001;
const CURRENT_FILE_VERSION: u16 = 0x0002;
const IMAGE_UPGRADE_STATUS: u16 = 0x0006;
const MANUFACTURER_ID: u16 = 0x0007;
const IMAGE_TYPE_ID: u16 = 0x0008;
const MINIMUM_BLOCK_PERIOD: u16 = 0x0009;
const CLUSTER_REVISION: u16 = 0xFFFD;
const REVISION: u16 = 4;
const T_U16: u8 = 0x21;
const T_U32: u8 = 0x23;
const T_ENUM8: u8 = 0x30;
const T_EUI64: u8 = 0xF0;
const NO_SERVER: u64 = u64::MAX;
const READ_MAX: usize = 8;

const FILE_MAGIC: u32 = 0x0BEE_F11E;
const TAG_IMAGE: u16 = 0x0000;
const RETRY_MS: u32 = 2_500;
const DISCOVERY_MS: u32 = 5_000;
const END_WAIT_MS: u32 = 20_000;
const END_RETRIES: u8 = 3;
const HELD_PERIOD_MS: u32 = 3_600_000;
const MAX_WAIT_S: u32 = 1_728_000;
const FIRST_QUERY_MS: u32 = 30_000;
const REFUSED_MS: u32 = HELD_PERIOD_MS;
const NOT_READY_MS: u32 = 60_000;
const REST_CHECKPOINT_MS: u32 = 10_000;
const _: () = assert!(HELD_PERIOD_MS == 3600 * 1000 && MAX_WAIT_S == 20 * 24 * 3600 && OtaPolicy::MAINS.query_period_ms == 24 * 3600 * 1000, "an hour, twenty days, a day");
pub(crate) const MAX_WAIT_MS: u32 = MAX_WAIT_S * 1000;
const _: () = assert!(MAX_WAIT_MS < 0x8000_0000 && OtaPolicy::MAINS.query_period_ms < MAX_WAIT_MS, "the longest wait a server asks for is a deadline less than 2^31 ms ahead");
const PROGRESS_VERSION: u8 = 1;
const PROGRESS_LEN: usize = 1 + 4 * 5 + 1 + 8 + 1 + 4 * 2 + 4 + 1 + 4;
const _: () = assert!(PROGRESS_LEN == 48, "the version, the file, the place in it and the state of the parser");
pub(crate) const KEPT: usize = 1 + 1 + 2 + 1 + 2 + 2 + 4 + PROGRESS_LEN;
const STATES: [OtaState; 6] = [OtaState::Idle, OtaState::Querying, OtaState::Downloading, OtaState::Finishing, OtaState::Waiting, OtaState::Held];
const AWAITING: u8 = 0x10;
const SERVER: u8 = 0x20;
#[doc = include_str!("../../docs/ota-state.md")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OtaState {
    Idle,
    Querying,
    Downloading,
    Finishing,
    Waiting,
    Held,
}

#[derive(Debug)]
pub(crate) struct Ota {
    pub state: OtaState,
    pub at: u32,
    tries: u8,
    server: Option<(u16, u8)>,
    discovery: u8,
    seq: u8,
    version: u32,
    file_size: u32,
    offset: u32,
    skip: u32,
    element_left: u32,
    in_image: bool,
    head: [u8; 8],
    head_len: u8,
    seen_file_header: bool,
    image_len: u32,
    crc: u32,
    tail: [u8; 4],
    tail_len: u8,
    declared: u32,
    marker_ok: bool,
    awaiting: bool,
    asked: u32,
    period: u16,
    burst: u16,
    choice: Choice,
}

impl Ota {
    pub(crate) fn new(now: u32) -> Ota {
        Ota {
            state: OtaState::Idle,
            at: now.wrapping_add(FIRST_QUERY_MS),
            tries: 0,
            server: None,
            discovery: 0,
            seq: 0,
            version: 0,
            file_size: 0,
            offset: 0,
            skip: 0,
            element_left: 0,
            in_image: false,
            head: [0; 8],
            head_len: 0,
            seen_file_header: false,
            image_len: 0,
            crc: 0xFFFF_FFFF,
            tail: [0; 4],
            tail_len: 0,
            declared: 0,
            marker_ok: true,
            awaiting: false,
            asked: now,
            period: 0,
            burst: 0,
            choice: Choice::NONE,
        }
    }
}

fn crc32_update(mut crc: u32, byte: u8) -> u32 {
    const TABLE: [u32; 16] = [
        0x0000_0000, 0x1DB7_1064, 0x3B6E_20C8, 0x26D9_30AC, 0x76DC_4190, 0x6B6B_51F4, 0x4DB2_6158, 0x5005_713C,
        0xEDB8_8320, 0xF00F_9344, 0xD6D6_A3E8, 0xCB61_B38C, 0x9B64_C2B0, 0x86D3_D2D4, 0xA00A_E278, 0xBDBD_F21C,
    ];
    crc ^= byte as u32;
    crc = (crc >> 4) ^ TABLE[(crc & 0x0F) as usize];
    (crc >> 4) ^ TABLE[(crc & 0x0F) as usize]
}

fn later_of(now: u32, a: u32, b: u32) -> u32 {
    match a.wrapping_sub(now) as i32 >= b.wrapping_sub(now) as i32 {
        true => a,
        false => b,
    }
}

fn upgrade_status(state: OtaState) -> u8 {
    match state {
        OtaState::Idle | OtaState::Querying => 0x00,
        OtaState::Downloading => 0x01,
        OtaState::Finishing => 0x02,
        OtaState::Held => 0x03,
        OtaState::Waiting => 0x04,
    }
}

impl<H: Hal> Core<H> {
    pub fn ota_state(&self) -> OtaState {
        self.ota.state
    }

    pub(crate) fn ota_policy(&self) -> OtaPolicy {
        self.ota.choice.get().unwrap_or(OtaPolicy::of(self.role()))
    }

    pub(crate) fn ota_choose(&mut self, policy: OtaPolicy) {
        self.ota.choice.set(policy);
    }

    #[cfg(feature = "sleepy")]
    pub(crate) fn ota_awaits(&self) -> bool {
        match self.ota.state {
            OtaState::Querying | OtaState::Finishing => true,
            OtaState::Downloading => self.ota.awaiting,
            OtaState::Idle | OtaState::Waiting | OtaState::Held => false,
        }
    }

    fn ota_send(&mut self, now: u32, cmd: u8, payload: &[u8]) {
        let mut f = Buf::new();
        f.u8(0x11);
        self.ota.seq = self.ota.seq.wrapping_add(1);
        f.u8(self.ota.seq);
        f.u8(cmd);
        f.bytes(payload);
        if let (Some((server, ep)), Some((me, profile))) = (self.ota.server, self.ota_client) {
            self.aps_data(server, ep, OTA, profile, me, f.as_slice());
            self.expect_answer(now);
        }
    }

    fn ota_image_id(&self, version: u32) -> Buf {
        let mut b = Buf::new();
        b.u16(self.node.manufacturer_code);
        b.u16(self.node.image_type);
        b.u32(version);
        b
    }

    fn ota_query(&mut self, now: u32, profile: u16) {
        self.ota.state = OtaState::Querying; crate::fwlog!(self.hal, ota_query());
        if self.ota.server.is_some() {
            return self.ota_ask(now);
        }
        self.ota.discovery = 1;
        self.ota_discover(now, 0x0000, profile);
        self.ota.at = now.wrapping_add(DISCOVERY_MS);
    }

    fn ota_ask(&mut self, now: u32) {
        self.ota.discovery = 0;
        let mut p = Buf::new();
        p.u8(0x00);
        p.bytes(self.ota_image_id(self.node.file_version).as_slice());
        self.ota_send(now, QUERY_NEXT_IMAGE_REQ, p.as_slice());
        self.ota.at = now.wrapping_add(RETRY_MS * 4);
    }

    fn ota_discover(&mut self, now: u32, dst: u16, profile: u16) {
        let seq = self.zdo_seq.wrapping_add(1);
        self.zdo_seq = seq;
        let (d, p, o) = (dst.to_le_bytes(), profile.to_le_bytes(), OTA.to_le_bytes());
        self.aps_data(dst, 0, 0x0006, PROFILE_ZDO, 0, &[seq, d[0], d[1], p[0], p[1], 1, o[0], o[1], 0]);
        self.expect_answer(now);
    }

    pub(crate) fn ota_server_found(&mut self, src: u16, endpoint: u8) {
        if self.ota.state == OtaState::Querying && self.ota.discovery != 0 {
            self.ota.server = Some((src, endpoint)); crate::fwlog!(self.hal, ota_query());
            let now = self.hal.now_ms();
            self.ota_ask(now);
        }
    }

    fn ota_upgrade_end(&mut self, now: u32, status: u8) {
        let mut p = Buf::new();
        p.u8(status);
        p.bytes(self.ota_image_id(self.ota.version).as_slice());
        self.ota_send(now, UPGRADE_END_REQ, p.as_slice());
    }

    fn ota_request_block(&mut self, now: u32, policy: &OtaPolicy) {
        let mut p = Buf::new();
        p.u8(if policy.block_period { FIELD_BLOCK_PERIOD } else { 0x00 });
        p.bytes(self.ota_image_id(self.ota.version).as_slice());
        p.u32(self.ota.offset);
        p.u8(policy.block);
        if policy.block_period {
            p.u16(self.ota.period);
        }
        self.ota_send(now, IMAGE_BLOCK_REQ, p.as_slice());
        (self.ota.awaiting, self.ota.asked) = (true, now);
        self.ota.burst = self.ota.burst.saturating_add(1);
        self.ota.at = now.wrapping_add(policy.response_wait_ms);
    }

    fn ota_flash_ready(&mut self, now: u32) -> bool {
        self.ota.awaiting = false;
        let ready = !H::NV_GATED || self.hal.nv_ready();
        if !ready {
            self.ota.at = now.wrapping_add(NOT_READY_MS);
        }
        ready
    }

    fn ota_next_block(&mut self, app: &impl Application, now: u32, policy: &OtaPolicy) {
        if !self.ota_flash_ready(now) {
            return;
        }
        if self.ota.burst == 0 && !app.ota_allowed(OtaStage::Continue) {
            self.ota_checkpoint();
            self.ota.state = OtaState::Idle;
            self.ota.at = now.wrapping_add(REFUSED_MS); crate::fwlog!(self.hal, ota_fail(crate::fwlog::ota::REFUSED));
            return;
        }
        self.ota_request_block(now, policy);
    }

    fn ota_block_due(&mut self, app: &impl Application, now: u32, policy: &OtaPolicy, wait_ms: u32) {
        self.ota.awaiting = false;
        let spacing = policy.block_gap_ms.max(self.ota.period as u32);
        let mut at = later_of(now, self.ota.asked.wrapping_add(spacing), now.wrapping_add(wait_ms));
        if policy.burst_blocks != 0 && self.ota.burst >= policy.burst_blocks {
            self.ota.burst = 0;
            at = later_of(now, at, now.wrapping_add(policy.burst_rest_ms));
            if policy.burst_rest_ms >= REST_CHECKPOINT_MS {
                self.ota_checkpoint();
            }
        }
        match due(now, at) {
            true => self.ota_next_block(app, now, policy),
            false => self.ota.at = at,
        }
    }

    fn ota_idle(&mut self, now: u32, policy: &OtaPolicy) {
        self.ota.state = OtaState::Idle;
        self.ota.discovery = 0;
        self.ota.at = now.wrapping_add(policy.query_period_ms);
    }

    fn ota_start_over(&mut self, now: u32) {
        let (server, choice) = (self.ota.server, self.ota.choice);
        self.ota = Ota::new(now);
        (self.ota.server, self.ota.choice) = (server, choice);
    }

    pub(crate) fn ota_timers(&mut self, app: &impl Application, now: u32) {
        let Some((_, profile)) = self.ota_client.filter(|_| due(now, self.ota.at)) else {
            return;
        };
        let policy = self.ota_policy();
        match self.ota.state {
            OtaState::Idle => self.ota_query(now, profile),
            OtaState::Querying => match self.ota.discovery {
                1 => {
                    self.ota.discovery = 2;
                    self.ota_discover(now, nwk::BROADCAST_RX_ON, profile);
                    self.ota.at = now.wrapping_add(DISCOVERY_MS);
                }
                _ => {
                    self.ota.server = None;
                    self.ota_idle(now, &policy); crate::fwlog!(self.hal, ota_fail(crate::fwlog::ota::NO_SERVER));
                }
            },
            OtaState::Finishing => {
                self.ota.tries += 1;
                if self.ota.tries > END_RETRIES {
                    self.ota.state = OtaState::Waiting;
                } else {
                    self.ota_upgrade_end(now, STATUS_SUCCESS);
                    self.ota.at = now.wrapping_add(END_WAIT_MS);
                }
            }
            OtaState::Held => {
                self.ota.state = OtaState::Finishing;
                self.ota.tries = 0;
                self.ota_upgrade_end(now, STATUS_SUCCESS);
                self.ota.at = now.wrapping_add(END_WAIT_MS);
            }
            OtaState::Downloading if !self.ota.awaiting => self.ota_next_block(app, now, &policy),
            OtaState::Downloading => {
                self.ota.tries += 1;
                if self.ota.tries > policy.retries {
                    self.ota_idle(now, &policy); crate::fwlog!(self.hal, ota_fail(crate::fwlog::ota::RETRIES));
                } else {
                    self.ota_request_block(now, &policy);
                }
            }
            OtaState::Waiting => {
                self.ota_forget(); crate::fwlog!(self.hal, ota_apply());
                if super::snapshot_every_ms(self.role()).is_none() {
                    self.store_diagnostics();
                }
                self.diag_retain_now();
                self.hal.ota_activate();
                self.ota_idle(now, &policy);
            }
        }
    }

    pub(crate) fn on_ota(&mut self, app: &impl Application, src: u16, src_ep: u8, unicast: bool, cmd: u8, mut r: Reader) -> Option<()> {
        let now = self.hal.now_ms();
        let policy = self.ota_policy();
        match cmd {
            IMAGE_NOTIFY => {
                if self.ota.state == OtaState::Idle {
                    if unicast {
                        self.ota.server = Some((src, src_ep));
                    }
                    self.ota.at = now.wrapping_add(100 + self.hal.random() % 400);
                }
            }
            QUERY_NEXT_IMAGE_RSP if self.ota.state == OtaState::Querying => {
                if r.u8()? != STATUS_SUCCESS {
                    self.ota_idle(now, &policy); crate::fwlog!(self.hal, ota_fail(crate::fwlog::ota::REFUSED));
                    return None;
                }
                let (manufacturer, image_type, version, size) = (r.u16()?, r.u16()?, r.u32()?, r.u32()?);
                let ours = manufacturer == self.node.manufacturer_code && image_type == self.node.image_type;
                if !ours || version == self.node.file_version || !app.ota_allowed(OtaStage::Start) {
                    self.ota_idle(now, &policy); crate::fwlog!(self.hal, ota_fail(crate::fwlog::ota::REFUSED));
                    return None;
                }
                let endpoint = self.ota.server.map_or(src_ep, |s| s.1);
                self.ota.server = Some((src, endpoint));
                self.ota_start_over(now);
                if !self.ota_restore(version, size) {
                    if !self.hal.ota_begin(size) {
                        self.ota_idle(now, &policy); crate::fwlog!(self.hal, ota_fail(if self.hal.ota_busy() { crate::fwlog::ota::BUSY } else { crate::fwlog::ota::NO_ROOM }));
                        return None;
                    }
                    self.ota_forget();
                    self.ota.version = version;
                    self.ota.file_size = size;
                }
                self.ota.state = OtaState::Downloading; crate::fwlog!(self.hal, ota_start((size / 1024) as u16, (self.ota.offset / 1024) as u16, version));
                self.ota_next_block(app, now, &policy);
            }
            IMAGE_BLOCK_RSP if self.ota.state == OtaState::Downloading && self.ota.awaiting => {
                match r.u8()? {
                    STATUS_SUCCESS => {}
                    STATUS_WAIT_FOR_DATA => {
                        let (current, request) = (r.u32()?, r.u32()?);
                        self.ota.period = r.u16().unwrap_or(0);
                        self.ota.tries = 0;
                        let wait_ms = request.saturating_sub(current).min(MAX_WAIT_S) * 1000;
                        self.ota_block_due(app, now, &policy, wait_ms);
                        return None;
                    }
                    STATUS_ABORT => {
                        self.ota_idle(now, &policy); crate::fwlog!(self.hal, ota_fail(crate::fwlog::ota::ABORTED));
                        return None;
                    }
                    _ => return None,
                }
                let (_, _, version, offset, size) = (r.u16()?, r.u16()?, r.u32()?, r.u32()?, r.u8()?);
                let data = r.take(size as usize)?;
                if version != self.ota.version || offset != self.ota.offset || data.is_empty() || !self.ota_flash_ready(now) {
                    return None;
                }
                self.ota.tries = 0;
                self.ota.offset += data.len() as u32; crate::fwlog!(if (self.ota.offset - data.len() as u32) * 10 / self.ota.file_size.max(1) != self.ota.offset * 10 / self.ota.file_size.max(1), self.hal, ota_progress((self.ota.offset as u64 * 100 / self.ota.file_size.max(1) as u64) as u8, self.ota.offset));
                let before = self.ota.image_len;
                let ok = self.ota_feed(data);
                if ok && self.ota.image_len / policy.checkpoint.max(1) != before / policy.checkpoint.max(1) {
                    self.ota_checkpoint();
                }
                if !ok {
                    self.ota_finish(now, false, &policy);
                } else if self.ota.offset >= self.ota.file_size {
                    let good = self.ota_image_good();
                    self.ota_finish(now, good, &policy);
                } else {
                    self.ota_block_due(app, now, &policy, 0);
                }
            }
            UPGRADE_END_RSP if matches!(self.ota.state, OtaState::Finishing | OtaState::Held | OtaState::Waiting) => {
                let (manufacturer, image_type, version, current, upgrade) = (r.u16()?, r.u16()?, r.u32()?, r.u32()?, r.u32()?);
                let ours = (manufacturer == self.node.manufacturer_code || manufacturer == 0xFFFF)
                    && (image_type == self.node.image_type || image_type == 0xFFFF)
                    && (version == self.ota.version || version == 0xFFFF_FFFF);
                if !ours {
                    return None;
                }
                self.ota.tries = 0;
                let wait = upgrade.saturating_sub(current);
                if upgrade == 0xFFFF_FFFF {
                    self.ota.state = OtaState::Held;
                    self.ota.at = now.wrapping_add(HELD_PERIOD_MS);
                } else if wait > MAX_WAIT_S {
                    self.ota.state = OtaState::Held;
                    self.ota.at = now.wrapping_add(MAX_WAIT_S * 1000);
                } else {
                    self.ota.state = OtaState::Waiting;
                    self.ota.at = now.wrapping_add(wait * 1000 + 500); crate::fwlog!(self.hal, ota_wait(wait));
                }
            }
            _ => {}
        }
        Some(())
    }

    pub(crate) fn ota_read(&mut self, src: u16, src_ep: u8, to: Endpoint, seq: u8, mut r: Reader) -> bool {
        if self.ota_client.map(|c| c.0) != Some(to.id) {
            return false;
        }
        let mut f = Buf::new();
        f.bytes(&[FC_CLIENT_RSP, seq, READ_ATTRIBUTES_RSP]);
        let policy = self.ota_policy();
        for _ in 0..READ_MAX {
            let Some(id) = r.u16() else {
                break;
            };
            f.u16(id);
            match id {
                UPGRADE_SERVER_ID => {
                    let ext = self.ota.server.and_then(|(short, _)| self.ext_of(short).or((short == 0).then_some(self.nib.tc_ext)));
                    f.bytes(&[0x00, T_EUI64]);
                    f.u64(ext.unwrap_or(NO_SERVER));
                }
                FILE_OFFSET => {
                    f.bytes(&[0x00, T_U32]);
                    f.u32(self.ota.offset);
                }
                CURRENT_FILE_VERSION => {
                    f.bytes(&[0x00, T_U32]);
                    f.u32(self.node.file_version);
                }
                IMAGE_UPGRADE_STATUS => f.bytes(&[0x00, T_ENUM8, upgrade_status(self.ota.state)]),
                MANUFACTURER_ID => {
                    f.bytes(&[0x00, T_U16]);
                    f.u16(self.node.manufacturer_code);
                }
                IMAGE_TYPE_ID => {
                    f.bytes(&[0x00, T_U16]);
                    f.u16(self.node.image_type);
                }
                MINIMUM_BLOCK_PERIOD if policy.block_period => {
                    f.bytes(&[0x00, T_U16]);
                    f.u16(self.ota.period);
                }
                CLUSTER_REVISION => {
                    f.bytes(&[0x00, T_U16]);
                    f.u16(REVISION);
                }
                _ => f.u8(UNSUPPORTED_ATTRIBUTE),
            }
        }
        self.aps_data(src, src_ep, OTA, to.profile, to.id, f.as_slice());
        true
    }

    fn ota_progress(&self) -> Buf {
        let o = &self.ota;
        let mut b = Buf::new();
        b.u8(PROGRESS_VERSION);
        b.u32(o.version);
        b.u32(o.file_size);
        b.u32(o.offset);
        b.u32(o.skip);
        b.u32(o.element_left);
        b.u8(pack(&[(o.in_image as u16, 0), (o.seen_file_header as u16, 1), (o.marker_ok as u16, 2)]) as u8);
        b.bytes(&o.head);
        b.u8(o.head_len);
        b.u32(o.image_len);
        b.u32(o.crc);
        b.bytes(&o.tail);
        b.u8(o.tail_len);
        b.u32(o.declared);
        b
    }

    fn ota_checkpoint(&mut self) {
        let b = self.ota_progress();
        self.nv_put(NvItem::OtaProgress, b.as_slice());
    }

    fn ota_forget(&mut self) {
        let mut stored = [0u8; 64];
        if self.hal.nv_load(NvItem::OtaProgress.into(), &mut stored).is_some_and(|_| stored[0] == PROGRESS_VERSION) {
            self.nv_put(NvItem::OtaProgress, &[0]);
        }
    }

    fn ota_parse(&mut self, raw: &[u8], version: u32, size: u32) -> Option<()> {
        let mut r = Reader::new(raw);
        if r.u8()? != PROGRESS_VERSION || r.u32()? != version || r.u32()? != size {
            return None;
        }
        let o = &mut self.ota;
        o.offset = r.u32()?;
        o.skip = r.u32()?;
        o.element_left = r.u32()?;
        let flags = r.u8()?;
        o.in_image = flags & 1 != 0;
        o.seen_file_header = true;
        o.marker_ok = flags & 4 != 0;
        o.head.copy_from_slice(r.take(8)?);
        o.head_len = r.u8().filter(|n| usize::from(*n) < o.head.len())?;
        o.image_len = r.u32()?;
        o.crc = r.u32()?;
        o.tail.copy_from_slice(r.take(4)?);
        o.tail_len = r.u8().filter(|n| usize::from(*n) <= o.tail.len())?;
        o.declared = r.u32()?;
        Some(())
    }

    fn ota_restore(&mut self, version: u32, size: u32) -> bool {
        let mut raw = [0u8; 64];
        let Some(len) = self.hal.nv_load(NvItem::OtaProgress.into(), &mut raw) else {
            return false;
        };
        let restored = raw.get(..len).and_then(|raw| self.ota_parse(raw, version, size));
        if restored.is_none() || !self.hal.ota_resume(self.ota.image_len) {
            let now = self.hal.now_ms();
            self.ota_start_over(now);
            return false;
        }
        self.ota.version = version;
        self.ota.file_size = size;
        true
    }

    fn ota_finish(&mut self, now: u32, good: bool, policy: &OtaPolicy) {
        self.ota_upgrade_end(now, if good { STATUS_SUCCESS } else { STATUS_INVALID_IMAGE }); crate::fwlog!(self.hal, ota_end(good));
        if good {
            self.ota.state = OtaState::Finishing;
            self.ota.tries = 0;
            self.ota.at = now.wrapping_add(END_WAIT_MS);
        } else {
            self.ota_forget();
            self.ota_idle(now, policy);
        }
    }

    fn ota_feed(&mut self, mut data: &[u8]) -> bool {
        for _ in 0..data.len() {
            if data.is_empty() {
                break;
            }
            let o = &mut self.ota;
            if o.skip > 0 {
                let n = (o.skip as usize).min(data.len());
                o.skip -= n as u32;
                data = &data[n..];
            } else if o.element_left > 0 {
                let n = (o.element_left as usize).min(data.len());
                o.element_left -= n as u32;
                if o.in_image {
                    self.ota_image_bytes(&data[..n]);
                }
                data = &data[n..];
            } else {
                let want = if o.seen_file_header { 6 } else { 8 };
                o.head[o.head_len as usize] = data[0];
                o.head_len += 1;
                data = &data[1..];
                if o.head_len < want {
                    continue;
                }
                o.head_len = 0;
                let h = o.head;
                if !o.seen_file_header {
                    let magic = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
                    let header_len = u16::from_le_bytes([h[6], h[7]]) as u32;
                    if magic != FILE_MAGIC || header_len < 56 {
                        return false;
                    }
                    o.seen_file_header = true;
                    o.skip = header_len - 8;
                } else {
                    let tag = u16::from_le_bytes([h[0], h[1]]);
                    o.element_left = u32::from_le_bytes([h[2], h[3], h[4], h[5]]);
                    o.in_image = tag == TAG_IMAGE && o.image_len == 0;
                }
            }
        }
        true
    }

    fn ota_image_bytes(&mut self, data: &[u8]) {
        let mut chunk = [0u8; 64];
        for part in data.chunks(chunk.len()) {
            let n = part.len();
            chunk[..n].copy_from_slice(part);
            let base = self.ota.image_len;
            for (i, b) in chunk[..n].iter_mut().enumerate() {
                let at = base + i as u32;
                let o = &mut self.ota;
                if (0x18..0x1C).contains(&at) {
                    o.declared |= (*b as u32) << (8 * (at - 0x18));
                }
                if (8..12).contains(&at) && *b != b"KNLT"[(at - 8) as usize] {
                    o.marker_ok = false;
                }
                if o.tail_len == 4 {
                    o.crc = crc32_update(o.crc, o.tail[0]);
                    o.tail.rotate_left(1);
                    o.tail[3] = *b;
                } else {
                    o.tail[o.tail_len as usize] = *b;
                    o.tail_len += 1;
                }
                if at == 8 {
                    *b = 0xFF;
                }
            }
            self.hal.ota_write(base, &chunk[..n]);
            self.ota.image_len += n as u32;
        }
    }

    fn ota_image_good(&self) -> bool {
        let o = &self.ota;
        o.image_len >= 0x20
            && o.skip == 0
            && o.element_left == 0
            && o.marker_ok
            && o.declared == o.image_len
            && o.tail_len == 4
            && u32::from_le_bytes(o.tail) == o.crc
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn ota_deadline(&self, now: u32) -> Option<u32> {
        super::deadline::soonest(now, self.ota_client.is_some().then_some(self.ota.at))
    }

    pub(crate) fn ota_fresh(&mut self, now: u32) {
        self.ota.at = fresh(now, self.ota.at, MAX_WAIT_MS);
    }

    pub(crate) fn ota_at(&self) -> u32 {
        self.ota.at
    }

    pub(crate) fn ota_kept(&self) -> [u8; KEPT] {
        let o = &self.ota;
        let state = STATES.iter().position(|s| *s == o.state).unwrap_or(0) as u8;
        let (short, ep) = o.server.unwrap_or((0, 0));
        let mut b = Buf::new();
        b.u8(state | if o.awaiting { AWAITING } else { 0 } | if o.server.is_some() { SERVER } else { 0 } | o.discovery << 6);
        b.u8(o.tries);
        b.u16(short);
        b.u8(ep);
        b.u16(o.period);
        b.u16(o.burst);
        b.u32(o.asked);
        b.bytes(self.ota_progress().as_slice());
        let mut kept = [0; KEPT];
        kept.copy_from_slice(b.as_slice());
        kept
    }

    pub(crate) fn ota_thaw(&mut self, at: u32, kept: &[u8; KEPT]) {
        self.ota.at = at;
        if self.ota_unkeep(kept).is_none() {
            self.ota_start_over(at);
            self.ota.at = at;
        }
    }

    fn ota_unkeep(&mut self, kept: &[u8]) -> Option<()> {
        let mut r = Reader::new(kept);
        let flags = r.u8()?;
        let state = *STATES.get((flags & 0x07) as usize)?;
        let (tries, short, ep, period, burst, asked) = (r.u8()?, r.u16()?, r.u8()?, r.u16()?, r.u16()?, r.u32()?);
        let progress = r.take(PROGRESS_LEN)?;
        if !matches!(state, OtaState::Idle | OtaState::Querying) {
            let (version, size) = (u32::from_le_bytes(progress[1..5].try_into().ok()?), u32::from_le_bytes(progress[5..9].try_into().ok()?));
            self.ota_parse(progress, version, size)?;
            self.ota.seen_file_header = progress[21] & 2 != 0;
            if !self.hal.ota_resume(self.ota.image_len) {
                return None;
            }
            (self.ota.version, self.ota.file_size) = (version, size);
        }
        let o = &mut self.ota;
        (o.state, o.tries, o.period, o.burst, o.asked) = (state, tries, period, burst, asked);
        o.awaiting = flags & AWAITING != 0;
        o.discovery = flags >> 6;
        o.server = (flags & SERVER != 0).then_some((short, ep));
        Some(())
    }
}

pub const OUT_CLUSTERS: &[u16] = &[OTA];

#[cfg(test)]
mod tests;
