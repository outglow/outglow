use super::reporting::DEFAULT_REPORTS;
use super::diag::{SNAPSHOT_LEN, SNAPSHOT_MS};
use super::{Application, Binding, BleMode, Core, Cx, LightApp, Nib, BINDINGS, BLE_WINDOW_MAX_MIN, GROUPS};
use crate::aes::Aes128;
use crate::hal::{AppItem, Hal, NvId, NvItem};
use crate::mac::Role;
use crate::util::{pack, Reader};

const LISTENING_STEP: u32 = 1024;
const SLEEPY_STEP: u32 = 4096;
#[doc = include_str!("../../docs/lifetime-cold-starts.md")]
pub const LIFETIME_COLD_STARTS: u32 = 500_000;
#[doc = include_str!("../../docs/counter-step.md")]
pub const fn counter_step(role: Role) -> u32 {
    match role.listens() {
        true => LISTENING_STEP,
        false => SLEEPY_STEP,
    }
}

const _: () = {
    let roles = [Role::ROUTER, Some(Role::EndDevice { rx_on_when_idle: true }), Some(Role::EndDevice { rx_on_when_idle: false })];
    let mut i = 0;
    while i < roles.len() {
        if let Some(role) = roles[i] {
            assert!(counter_step(role) as u64 * LIFETIME_COLD_STARTS as u64 <= 1 << 31, "the reservations of a lifetime of cold starts fit in 2^31 frame counters");
        }
        i += 1;
    }
};
#[doc = include_str!("../../docs/snapshot-every-ms.md")]
pub const fn snapshot_every_ms(role: Role) -> Option<u32> {
    match role.listens() {
        true => Some(SNAPSHOT_MS),
        false => None,
    }
}

pub(crate) const OWED_NETWORK: u8 = 1;
pub(crate) const OWED_DIAGNOSTICS: u8 = 2;
pub(crate) const OWED_END_DEVICE: u8 = 4;

const NETWORK_VERSION: u8 = 1;
const TABLES_VERSION: u8 = 2;
const SCENES_VERSION: u8 = 3;
const SETTINGS_VERSION: u8 = 1;
pub(crate) const ITEM_MAX: usize = 160;

pub(crate) const fn digest(b: &[u8]) -> u32 {
    let mut h = 0x811C_9DC5u32;
    let mut i = 0;
    while i < b.len() {
        h = (h ^ b[i] as u32).wrapping_mul(0x0100_0193);
        i += 1;
    }
    h
}

pub(crate) struct Blob {
    d: [u8; ITEM_MAX],
    n: usize,
}

impl Blob {
    pub(crate) fn new() -> Self {
        Blob { d: [0; ITEM_MAX], n: 0 }
    }
    fn put(&mut self, s: &[u8]) {
        if let Some(dst) = self.d.get_mut(self.n..self.n + s.len()) {
            dst.copy_from_slice(s);
            self.n += s.len();
        }
    }
    pub(crate) fn u8(&mut self, v: u8) {
        self.put(&[v]);
    }
    pub(crate) fn u16(&mut self, v: u16) {
        self.put(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.put(&v.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.put(&v.to_le_bytes());
    }
    pub(crate) fn slice(&self) -> &[u8] {
        &self.d[..self.n]
    }
}

impl<H: Hal> Core<H> {
    #[inline(always)]
    pub(crate) fn nv_put(&mut self, item: NvItem, data: &[u8]) -> bool {
        self.nv_put_id(item.into(), data)
    }

    pub(crate) fn counter_step(&self) -> u32 {
        counter_step(self.node.role)
    }

    pub(crate) fn nv_room(&mut self, records: usize, octets: usize) -> bool {
        if !H::NV_GATED {
            return true;
        }
        let room = self.hal.nv_fits(records, octets) && self.hal.nv_ready();
        self.nv_waits |= !room;
        room
    }

    pub(crate) fn nv_flush(&mut self, app: &impl Application) {
        self.nv_waits = false;
        if self.nv_owed & OWED_NETWORK != 0 {
            self.nv_owed &= !OWED_NETWORK;
            self.store_network();
        }
        if self.nv_owed & OWED_DIAGNOSTICS != 0 {
            self.store_diagnostics();
        }
        if self.nv_owed & OWED_END_DEVICE != 0 {
            self.store_end_device();
        }
        if self.tables_dirty {
            self.tables_dirty = false;
            self.store_tables(app);
        }
    }

    pub(crate) fn reserve(&mut self, nwk: u32, aps: u32) -> bool {
        let mut b = Blob::new();
        b.u32(nwk);
        b.u32(aps);
        let stored = match snapshot_every_ms(self.node.role) {
            Some(_) => self.nv_put(NvItem::Counters, b.slice()),
            None => self.store_with_diagnostics(NvItem::Counters, b.slice()),
        };
        if stored {
            (self.fc_stored, self.aps_fc_stored) = (nwk, aps);
        }
        stored
    }

    fn store_with_diagnostics(&mut self, item: NvItem, data: &[u8]) -> bool {
        let snapshot = self.diag_snapshot();
        if !self.nv_room(2, data.len() + SNAPSHOT_LEN) {
            return false;
        }
        self.hal.nv_store_pair(item.into(), data, NvItem::Diagnostics.into(), &snapshot);
        self.nv_written();
        self.nv_owed &= !OWED_DIAGNOSTICS;
        true
    }

    pub(crate) fn counters_free(&mut self) -> bool {
        if !self.counters_held() {
            return true;
        }
        let step = self.counter_step();
        self.reserve(self.fc_out.wrapping_add(step), self.aps_fc_out.wrapping_add(step))
    }
    #[doc = include_str!("../../docs/counters-held.md")]
    pub fn counters_held(&self) -> bool {
        H::NV_GATED && (self.fc_out >= self.fc_stored || self.aps_fc_out > self.aps_fc_stored)
    }

    pub(crate) fn store_network(&mut self) {
        let n = &self.nib;
        let mut b = Blob::new();
        b.u8(NETWORK_VERSION);
        b.u8(n.channel);
        b.u16(n.pan);
        b.u16(n.short);
        b.u64(n.ext_pan);
        b.u8(n.update_id);
        b.u8(n.depth);
        b.u16(n.parent);
        b.put(&n.key);
        b.u8(n.key_seq);
        b.u8(pack(&[(n.alt_valid as u16, 0), (n.alt_old as u16, 1)]) as u8);
        b.u8(n.alt_seq);
        b.put(&n.alt_key);
        b.u64(n.tc_ext);
        b.put(&n.tclk);
        b.put(&n.tclk_new);
        b.u8(n.tclk_state);
        if !self.nv_put(NvItem::Network, b.slice()) {
            self.nv_owed |= OWED_NETWORK;
        }
    }

    pub(crate) fn load_network(&mut self) -> bool {
        let Some(nib) = self.stored_network() else {
            return false;
        };
        self.nib = nib;
        self.key = Aes128::with_engine(&nib.key, H::AES);
        true
    }

    pub fn is_on_a_network(&mut self) -> bool {
        self.stored_network().is_some()
    }

    fn stored_network(&mut self) -> Option<Nib> {
        let mut raw = [0u8; ITEM_MAX];
        let len = self.hal.nv_load(NvItem::Network.into(), &mut raw)?;
        let parsed = (|| {
            let mut r = Reader::new(raw.get(..len)?);
            if r.u8()? != NETWORK_VERSION {
                return None;
            }
            let alt;
            Some(Nib {
                channel: r.u8()?,
                pan: r.u16()?,
                short: r.u16()?,
                ext_pan: r.u64()?,
                update_id: r.u8()?,
                depth: r.u8()?,
                parent: r.u16()?,
                key: r.key()?,
                key_seq: r.u8()?,
                alt_valid: {
                    alt = r.u8()?;
                    alt & 1 != 0
                },
                alt_old: alt & 2 != 0,
                alt_seq: r.u8()?,
                alt_key: r.key()?,
                tc_ext: r.u64()?,
                tclk: r.key()?,
                tclk_new: r.key()?,
                tclk_state: r.u8()?,
                parent_info: 0,
            })
        })();
        parsed.filter(|nib| (11..=26).contains(&nib.channel) && nib.short < 0xFFF8)
    }

    pub(crate) fn store_counters(&mut self) {
        self.reserve(self.fc_stored, self.aps_fc_stored);
    }

    pub(crate) fn load_counters(&mut self) {
        let mut raw = [0u8; 8];
        if let Some(8) = self.hal.nv_load(NvItem::Counters.into(), &mut raw) {
            let mut r = Reader::new(&raw);
            self.fc_out = r.u32().unwrap_or(0);
            self.aps_fc_out = r.u32().unwrap_or(0);
        }
        let step = self.counter_step();
        let (nwk, aps) = (self.fc_out.wrapping_add(step), self.aps_fc_out.wrapping_add(step)); crate::fwlog!(self.hal, counters(self.fc_out));
        let boot = self.diag_start();
        let mut b = Blob::new();
        b.u32(nwk);
        b.u32(aps);
        (self.fc_stored, self.aps_fc_stored) = (self.fc_out, self.aps_fc_out);
        if self.nv_room(2, b.slice().len() + boot.len()) {
            self.hal.nv_store_pair(NvItem::Counters.into(), b.slice(), NvItem::Boot.into(), &boot);
            self.nv_written();
            (self.fc_stored, self.aps_fc_stored) = (nwk, aps);
        }
    }

    pub(crate) fn store_tables(&mut self, app: &impl Application) {
        let mut b = Blob::new();
        b.u8(TABLES_VERSION);
        for g in self.groups {
            b.u16(g);
        }
        for bind in self.bindings {
            b.u8(pack(&[(bind.used as u16, 0), (bind.group as u16, 1), ((bind.src_ep.wrapping_sub(1) & 0x3F) as u16, 2)]) as u8);
            b.u16(bind.cluster);
            b.u64(bind.dst);
            b.u8(bind.dst_ep);
        }
        for r in &self.reports[..DEFAULT_REPORTS] {
            b.u16(r.min_s);
            b.u16(r.max_s);
            b.u16(r.change as u16);
        }
        b.put(&app.tables_bytes());
        b.u8(self.allows_children() as u8);
        if !self.nv_put(NvItem::Tables, b.slice()) {
            self.tables_dirty = true;
        }
    }

    pub(crate) fn load_tables(&mut self, app: &mut impl Application) {
        let mut raw = [0u8; ITEM_MAX];
        let Some(len) = self.hal.nv_load(NvItem::Tables.into(), &mut raw) else {
            return;
        };
        let mut groups = [0u16; GROUPS];
        let mut bindings = self.bindings;
        let mut reports = [(0u16, 0u16, 0u16); DEFAULT_REPORTS];
        let ok = (|| {
            let mut r = Reader::new(raw.get(..len)?);
            if r.u8()? != TABLES_VERSION {
                return None;
            }
            for g in groups.iter_mut() {
                *g = r.u16()?;
            }
            for bind in bindings.iter_mut().take(BINDINGS) {
                let flags = r.u8()?;
                *bind = Binding {
                    used: flags & 1 != 0,
                    group: flags & 2 != 0,
                    src_ep: (flags >> 2) + 1,
                    cluster: r.u16()?,
                    dst: r.u64()?,
                    dst_ep: r.u8()?,
                };
            }
            for rep in reports.iter_mut() {
                *rep = (r.u16()?, r.u16()?, r.u16()?);
            }
            app.tables_bytes_loaded([r.u8(), r.u8(), r.u8()]);
            self.set_allow_children(r.u8().is_none_or(|v| v != 0));
            Some(())
        })();
        if ok.is_some() {
            self.groups = groups;
            self.bindings = bindings;
            for (slot, (min_s, max_s, change)) in self.reports.iter_mut().zip(reports) {
                (slot.min_s, slot.max_s, slot.change) = (min_s, max_s, change as u32);
            }
        }
    }
}

impl LightApp {
    pub(crate) fn store_settings<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut b = Blob::new();
        b.u8(SETTINGS_VERSION);
        b.u8(self.ble_mode.to_u8());
        b.u16(self.ble_window);
        cx.nv_store_uncounted(LightApp::SETTINGS, b.slice());
    }

    pub(crate) fn load_settings<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut raw = [0u8; 4];
        if let Some(4) = cx.nv_load(LightApp::SETTINGS, &mut raw) {
            let mut r = Reader::new(&raw);
            let (Some(SETTINGS_VERSION), Some(mode), Some(window)) = (r.u8(), r.u8(), r.u16()) else {
                return;
            };
            if let (Some(mode), true) = (BleMode::from_u8(mode), (1..=BLE_WINDOW_MAX_MIN).contains(&window)) {
                self.ble_mode = mode;
                self.ble_window = window;
            }
        }
    }

    pub(crate) fn store_scenes<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut b = Blob::new();
        b.u8(SCENES_VERSION);
        for s in self.scenes.iter().filter(|s| s.used) {
            b.u16(s.group);
            b.u8(s.id);
            b.u8(pack(&[(s.on as u16, 0), (s.omitted as u16, 1)]) as u8);
            b.u8(s.level);
            b.u16(s.color_temp);
            b.u16(s.transition);
            b.u8(s.tenths);
            b.u8(s.colour.mode);
            b.u8(s.colour.hue);
            b.u8(s.colour.sat);
            b.u16(s.colour.x);
            b.u16(s.colour.y);
        }
        cx.nv_store(LightApp::SCENES, b.slice());
    }

    pub(crate) fn load_scenes<H: Hal>(&mut self, cx: &mut Cx<'_, H>) {
        let mut raw = [0u8; ITEM_MAX];
        let Some(len) = cx.nv_load(LightApp::SCENES, &mut raw) else {
            return;
        };
        let mut r = Reader::new(&raw[..len.min(ITEM_MAX)]);
        let version = r.u8();
        if !matches!(version, Some(2) | Some(SCENES_VERSION)) {
            return;
        }
        for slot in self.scenes.iter_mut() {
            let (Some(group), Some(id), Some(on), Some(level), Some(color_temp), Some(transition), Some(tenths)) =
                (r.u16(), r.u8(), r.u8(), r.u8(), r.u16(), r.u16(), r.u8())
            else {
                break;
            };
            let colour = if version == Some(SCENES_VERSION) {
                let (Some(mode), Some(hue), Some(sat), Some(x), Some(y)) = (r.u8(), r.u8(), r.u8(), r.u16(), r.u16()) else {
                    break;
                };
                super::SceneColour { mode, hue, sat, x, y }
            } else {
                super::SceneColour::TEMPERATURE
            };
            *slot = super::Scene { used: true, group, id, on: on & 1 != 0, omitted: on >> 1, level, color_temp, colour, transition, tenths };
        }
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn nv_put_id(&mut self, item: NvId, data: &[u8]) -> bool {
        if !self.nv_room(1, data.len()) {
            return false;
        }
        self.hal.nv_store(item, data);
        self.nv_written();
        true
    }
}

impl LightApp {
    pub const SCENES: AppItem = AppItem::new(5);
    pub const SETTINGS: AppItem = AppItem::new(18);
    #[doc = include_str!("../../docs/light-app-nv-last.md")]
    pub const NV_LAST: u8 = LightApp::SETTINGS.get();
}

#[cfg(test)]
mod tests;
