use super::app::endpoints;
use super::basic;
use super::{diag, frag, identify};
use super::{Application, Attr, AttrInfo, Core, Cx, Endpoint, Request, ZclCommand};
use crate::hal::Hal;
use crate::util::{elapsed, le, pack, Buf, Buffer, Long, Reader};

pub(crate) const BASIC: u16 = 0x0000;
pub(crate) const IDENTIFY: u16 = 0x0003;
pub(crate) const GROUPS_CLUSTER: u16 = 0x0004;
#[cfg(feature = "finding-binding")]
pub(crate) const SCENES_CLUSTER: u16 = 0x0005;

pub(crate) const DIAGNOSTICS: u16 = 0x0B05;
#[cfg(feature = "finding-binding")]
pub(crate) const TOUCHLINK: u16 = 0x1000;

pub(crate) use super::zcl_codes::status::{
    FAILURE, INSUFFICIENT_SPACE, INVALID_DATA_TYPE, INVALID_FIELD, INVALID_VALUE, MALFORMED_COMMAND, NOT_AUTHORIZED, NOT_FOUND, READ_ONLY, SUCCESS, UNREPORTABLE_ATTRIBUTE, UNSUPPORTED_ATTRIBUTE, UNSUPPORTED_CLUSTER, UNSUP_COMMAND,
};

const T_U16: u8 = 0x21;
#[cfg(feature = "eui64")]
const T_EUI64: u8 = 0xF0;

const READ_ATTRIBUTES: u8 = 0x00;
const READ_ATTRIBUTES_RSP: u8 = 0x01;
const WRITE_ATTRIBUTES: u8 = 0x02;
const WRITE_ATTRIBUTES_UNDIVIDED: u8 = 0x03;
const WRITE_ATTRIBUTES_RSP: u8 = 0x04;
const WRITE_ATTRIBUTES_NO_RSP: u8 = 0x05;
const CONFIGURE_REPORTING: u8 = 0x06;
const CONFIGURE_REPORTING_RSP: u8 = 0x07;
const READ_REPORTING_CONFIG: u8 = 0x08;
const READ_REPORTING_CONFIG_RSP: u8 = 0x09;
const REPORT_ATTRIBUTES: u8 = 0x0A;
const DEFAULT_RSP: u8 = 0x0B;
const DISCOVER_ATTRIBUTES: u8 = 0x0C;
const DISCOVER_ATTRIBUTES_RSP: u8 = 0x0D;
const WRITE_ATTRIBUTES_STRUCTURED_RSP: u8 = 0x10;
const DISCOVER_COMMANDS_RECEIVED: u8 = 0x11;
const DISCOVER_COMMANDS_RECEIVED_RSP: u8 = 0x12;
const DISCOVER_COMMANDS_GENERATED: u8 = 0x13;
const DISCOVER_COMMANDS_GENERATED_RSP: u8 = 0x14;
const DISCOVER_ATTRIBUTES_EXTENDED: u8 = 0x15;
const DISCOVER_ATTRIBUTES_EXTENDED_RSP: u8 = 0x16;

const FC_GLOBAL_RSP: u8 = 0x18;
const FC_GLOBAL_RSP_MFR: u8 = 0x1C;
const TO_CLIENT: u8 = 0x08;
pub(crate) use super::zcl_codes::CLUSTER_REVISION;
const DIAGNOSTICS_REVISION: u16 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Group(u16),
    Node(u16, u8),
}

#[derive(Clone, Copy)]
struct Ctx {
    ep: u8,
    mfr: Option<u16>,
}

impl Ctx {
    fn attr(self, cluster: u16, id: u16) -> Attr {
        Attr { ep: self.ep, cluster, id, mfr: self.mfr }
    }
}

pub(crate) fn report_record(f: &mut Long, (attr, ty, value): (u16, u8, u32)) {
    f.u16(attr);
    f.u8(ty);
    put_number(f, ty, value);
}

pub(crate) fn put_number(out: &mut Long, ty: u8, v: u32) {
    let n = match ty {
        0x08 | 0x10 | 0x18 | 0x20 | 0x28 | 0x30 => 1,
        0x09 | 0x19 | 0x21 | 0x29 | 0x31 => 2,
        _ => 4,
    };
    out.bytes(&v.to_le_bytes()[..n]);
}

fn value_len(ty: u8, r: &Reader) -> Option<usize> {
    match ty {
        0x08 | 0x10 | 0x18 | 0x20 | 0x28 | 0x30 => Some(1),
        0x09 | 0x19 | 0x21 | 0x29 | 0x31 => Some(2),
        0x0A | 0x1A | 0x22 | 0x2A => Some(3),
        0x0B | 0x1B | 0x23 | 0x2B | 0x39 => Some(4),
        #[cfg(feature = "eui64")]
        T_EUI64 => Some(8),
        0x41 | 0x42 => {
            let mut peek = *r;
            let n = peek.u8()?;
            Some(1 + if n == 0xFF { 0 } else { n as usize })
        }
        0x43 | 0x44 => {
            let mut peek = *r;
            let n = peek.u16()?;
            Some(2 + if n == 0xFFFF { 0 } else { n as usize })
        }
        0x48 | 0x50 | 0x51 => collection_len(r),
        _ => None,
    }
}

fn collection_len(r: &Reader) -> Option<usize> {
    let mut peek = *r;
    let element = peek.u8()?;
    if matches!(element, 0x48 | 0x4C | 0x50 | 0x51) {
        return None;
    }
    let count = match peek.u16()? {
        0xFFFF => 0,
        n => n,
    };
    let mut len = 3;
    for _ in 0..count {
        let n = value_len(element, &peek)?;
        peek.skip(n)?;
        len += n;
    }
    Some(len)
}

fn is_response(cmd: u8) -> bool {
    matches!(
        cmd,
        READ_ATTRIBUTES_RSP | WRITE_ATTRIBUTES_RSP | CONFIGURE_REPORTING_RSP | READ_REPORTING_CONFIG_RSP | DEFAULT_RSP | DISCOVER_ATTRIBUTES_RSP | WRITE_ATTRIBUTES_STRUCTURED_RSP | DISCOVER_COMMANDS_RECEIVED_RSP | DISCOVER_COMMANDS_GENERATED_RSP | DISCOVER_ATTRIBUTES_EXTENDED_RSP
    )
}

fn is_analog(ty: u8) -> bool {
    matches!(ty, 0x20..=0x2F | 0x38..=0x3A | 0xE0..=0xE2)
}

pub(crate) fn attribute_of(app: &impl Application, at: Attr) -> Option<AttrInfo> {
    let mut found = None;
    app.attributes(at.ep, at.cluster, at.mfr, &mut |id, info| {
        if id == at.id {
            found = Some(info);
        }
    });
    found
}

fn core_identify(c: Ctx, cluster: u16) -> bool {
    cluster == IDENTIFY && c.mfr.is_none()
}

fn info_at(app: &impl Application, c: Ctx, cluster: u16, id: u16) -> Option<AttrInfo> {
    match core_identify(c, cluster) {
        true => identify::attribute(id),
        false => attribute_of(app, c.attr(cluster, id)),
    }
}

pub(crate) fn clusters_of(app: &impl Application, ep: u8) -> &'static [u16] {
    endpoints(app).find(|e| e.id == ep).map_or(&[], |e| e.in_clusters)
}

pub(crate) fn profile_of(app: &impl Application, ep: u8) -> Option<u16> {
    endpoints(app).find(|e| e.id == ep).map(|e| e.profile)
}

fn app_diag(app: &impl Application, c: Ctx, id: u16) -> Option<AttrInfo> {
    match c.mfr {
        Some(_) => attribute_of(app, c.attr(DIAGNOSTICS, id)),
        None => None,
    }
}

pub(crate) fn diag_reportable(id: u16, mfr: bool) -> bool {
    diag::attribute(mfr, id).is_some_and(|a| a.number().is_some())
}

impl<H: Hal> Core<H> {
    pub(crate) fn on_zcl(&mut self, app: &mut impl Application, src: u16, src_ep: u8, to: Endpoint, cluster: u16, p: &[u8], unicast: bool) {
        let ep = to.id;
        let mut r = Reader::new(p);
        let Some(fc) = r.u8() else {
            return;
        };
        let manufacturer = if fc & 0x04 != 0 {
            let Some(code) = r.u16() else {
                return;
            };
            Some(code)
        } else {
            None
        };
        let (Some(seq), Some(cmd)) = (r.u8(), r.u8()) else {
            return;
        }; crate::fwlog!(self.hal, zcl(cmd, ep, src, cluster, fc));
        if app.endpoint(0).is_some_and(|first| first.id == ep) {
            let (lqi, rssi) = self.rx_signal;
            self.hal.zcl_received(src, cluster, cmd, fc, lqi, rssi);
        }
        let to_client = fc & TO_CLIENT != 0;
        if to_client && cluster == super::ota::OTA {
            if fc & 0x03 == 0x01 {
                if manufacturer.is_none() {
                    let _ = self.on_ota(&*app, src, src_ep, unicast, cmd, r);
                }
                return;
            }
            if fc & 0x07 == 0x00 && cmd == READ_ATTRIBUTES && unicast && self.ota_read(src, src_ep, to, seq, r) {
                return;
            }
        }
        let side = if to_client { to.out_clusters } else { to.in_clusters };
        let answered = super::client::ANSWERS && (fc & 0x03 == 0x01 || fc & 0x03 == 0 && is_response(cmd)) && side.contains(&cluster) && {
            let mut payload = r;
            let c = ZclCommand { src, src_ep, ep, cluster, mfr: manufacturer, id: cmd, seq, unicast, to_client, global: fc & 0x03 == 0, payload: payload.rest() };
            self.client_answer(app, &c)
        };
        if to_client && fc & 0x02 != 0 {
            return;
        }
        if to_client && !answered && fc & 0x03 == 0x01 && (cluster, cmd, manufacturer) == (IDENTIFY, identify::CMD_IDENTIFY_QUERY_RESPONSE, None) && self.fb_respondent(ep, seq, src, src_ep) {
            return;
        }
        let mut rsp = Long::new();
        let mut held = false;
        let diag_mfr = !to_client && manufacturer == Some(self.node.manufacturer_code) && cluster == DIAGNOSTICS && to.in_clusters.contains(&DIAGNOSTICS);
        let ours = diag_mfr || manufacturer.is_some_and(|code| app.manufacturer(ep, cluster, code));
        let status = if answered || to_client && fc & 0x03 == 0 && (is_response(cmd) || matches!(cmd, REPORT_ATTRIBUTES | WRITE_ATTRIBUTES_NO_RSP)) {
            (fc & 0x03 == 0x01 || !matches!(cmd, DEFAULT_RSP | WRITE_ATTRIBUTES_NO_RSP)).then_some(SUCCESS)
        } else if manufacturer.is_some() && !ours {
            Some(UNSUP_COMMAND)
        } else if !side.contains(&cluster) {
            Some(UNSUPPORTED_CLUSTER)
        } else if !to_client && !self.accepted(app, ep, cluster, if fc & 3 == 0 { Request::Global(cmd) } else { Request::Command(cmd) }, src, src_ep) {
            Some(NOT_AUTHORIZED)
        } else if fc & 3 == 0 {
            match to_client {
                true => Some(UNSUP_COMMAND),
                false => self.zcl_global(app, Ctx { ep, mfr: manufacturer }, cluster, cmd, r, seq, &mut rsp),
            }
        } else if diag_mfr {
            if cmd == diag::CMD_CLEAR {
                self.diag_clear();
                Some(SUCCESS)
            } else {
                Some(UNSUP_COMMAND)
            }
        } else if !to_client && cluster == DIAGNOSTICS {
            Some(UNSUP_COMMAND)
        } else if (to_client, manufacturer, cluster, cmd) == (false, None, basic::CLUSTER, basic::RESET_TO_FACTORY_DEFAULTS) {
            held = self.reset_to_defaults(app);
            Some(SUCCESS)
        } else if (to_client, manufacturer, cluster) == (false, None, IDENTIFY) {
            let status;
            (status, held) = self.identify_command(app, ep, cmd, r, seq, &mut rsp);
            if !(unicast || cmd == identify::CMD_IDENTIFY_QUERY) {
                rsp.clear();
            }
            Some(status)
        } else {
            let c = ZclCommand { src, src_ep, ep, cluster, mfr: manufacturer, id: cmd, seq, unicast, to_client, global: false, payload: r.rest() };
            let mut cx = Cx::new(self);
            let status = app.command(&mut cx, &c, &mut rsp);
            held = cx.held();
            match status {
                Some(status) => Some(status.0),
                None => {
                    rsp.clear();
                    Some(MALFORMED_COMMAND)
                }
            }
        };
        if !rsp.is_empty() {
            self.aps_data(src, src_ep, cluster, to.profile, ep, rsp.as_slice());
        } else if let Some(status) = status {
            if unicast && (status != SUCCESS || fc & 0x10 == 0) {
                let mut f = Buf::new();
                let toward_server = if to_client { TO_CLIENT } else { 0 };
                match manufacturer {
                    Some(code) => {
                        f.u8(FC_GLOBAL_RSP_MFR ^ toward_server);
                        f.u16(code);
                    }
                    None => f.u8(FC_GLOBAL_RSP ^ toward_server),
                }
                f.bytes(&[seq, DEFAULT_RSP, cmd, status]);
                if held {
                    self.defer_reply(src, src_ep, to, cluster, f.as_slice());
                } else {
                    self.aps_data(src, src_ep, cluster, to.profile, ep, f.as_slice());
                }
            }
        }
    }

    fn defer_reply(&mut self, dst: u16, dst_ep: u8, from: Endpoint, cluster: u16, payload: &[u8]) {
        self.send_deferred();
        let mut data = [0u8; super::DEFERRED_MAX];
        data[..payload.len()].copy_from_slice(payload);
        let (ep, profile) = (from.id, from.profile);
        self.deferred = Some(super::Deferred { dst, dst_ep, ep, cluster, profile, secured: self.reply_secured, len: payload.len() as u8, data });
    }

    pub(crate) fn send_deferred(&mut self) {
        let Some(d) = self.deferred.take() else {
            return;
        };
        let secured = core::mem::replace(&mut self.reply_secured, d.secured);
        self.aps_data(d.dst, d.dst_ep, d.cluster, d.profile, d.ep, &d.data[..d.len as usize]);
        self.reply_secured = secured;
    }

    fn type_of(&self, app: &impl Application, c: Ctx, cluster: u16, id: u16) -> Option<u8> {
        let mfr = c.mfr.is_some();
        if cluster == DIAGNOSTICS {
            if !mfr && id == CLUSTER_REVISION {
                return Some(T_U16);
            }
            return diag::attribute(mfr, id).map(diag::Attr::ty).or_else(|| app_diag(app, c, id).map(|a| a.ty));
        }
        info_at(app, c, cluster, id).map(|a| a.ty)
    }

    fn list_of(&self, app: &impl Application, c: Ctx, cluster: u16, start: u16, mut each: impl FnMut(u16, u8)) {
        if cluster == DIAGNOSTICS {
            let theirs = c.mfr.is_some();
            let mut from = start;
            for x in diag::attributes(c.mfr.is_some()).iter().map(|x| (x.0, x.1.ty())).filter(|x| x.0 >= start).chain([(u16::MAX, 0)]) {
                if theirs {
                    app.attributes(c.ep, cluster, c.mfr, &mut |id, info| {
                        if (from..x.0).contains(&id) {
                            each(id, info.ty);
                        }
                    });
                }
                if x.0 != u16::MAX {
                    each(x.0, x.1);
                }
                from = x.0.wrapping_add(1);
            }
            if c.mfr.is_none() && start <= CLUSTER_REVISION {
                each(CLUSTER_REVISION, T_U16);
            }
            return;
        }
        if core_identify(c, cluster) {
            return identify::ATTRIBUTES.iter().filter(|a| a.0 >= start).for_each(|a| each(a.0, a.1.ty));
        }
        app.attributes(c.ep, cluster, c.mfr, &mut |id, info| {
            if id >= start {
                each(id, info.ty);
            }
        });
    }

    fn writable_at(&self, app: &impl Application, c: Ctx, cluster: u16, id: u16) -> bool {
        if cluster == DIAGNOSTICS {
            return false;
        }
        info_at(app, c, cluster, id).is_some_and(|a| a.writable)
    }

    fn reportable_at(&self, app: &impl Application, c: Ctx, cluster: u16, id: u16) -> bool {
        if cluster == DIAGNOSTICS {
            return diag_reportable(id, c.mfr.is_some()) || app_diag(app, c, id).is_some_and(|a| a.reportable);
        }
        info_at(app, c, cluster, id).is_some_and(|a| a.reportable)
    }

    fn value_of(&mut self, app: &mut impl Application, c: Ctx, cluster: u16, id: u16, out: &mut Long) {
        if cluster == DIAGNOSTICS {
            match diag::attribute(c.mfr.is_some(), id) {
                Some(attr) => return self.diag_attribute(attr, out),
                None if c.mfr.is_some() => {}
                None => return out.u16(DIAGNOSTICS_REVISION),
            }
        }
        if core_identify(c, cluster) {
            return self.identify_value(c.ep, id, out);
        }
        app.read(&mut Cx::new(self), c.attr(cluster, id), out);
    }

    fn write_status_at(&self, app: &impl Application, c: Ctx, cluster: u16, id: u16, ty: u8, value: &[u8]) -> u8 {
        let Some(expected) = self.type_of(app, c, cluster, id) else {
            return UNSUPPORTED_ATTRIBUTE;
        };
        if ty != expected {
            return INVALID_DATA_TYPE;
        }
        if !self.writable_at(app, c, cluster, id) {
            return READ_ONLY;
        }
        if core_identify(c, cluster) {
            return SUCCESS;
        }
        app.check(c.attr(cluster, id), value).0
    }

    fn write_at(&mut self, app: &mut impl Application, c: Ctx, cluster: u16, id: u16, value: &[u8]) {
        if core_identify(c, cluster) {
            let _ = self.identify_set(app, c.ep, le(value) as u16);
            return;
        }
        app.write(&mut Cx::new(self), c.attr(cluster, id), value);
    }

    pub(crate) fn report_header(&mut self, mfr: bool) -> Long {
        self.zcl_seq = self.zcl_seq.wrapping_add(1);
        let mut f = Long::new();
        if mfr {
            f.u8(FC_GLOBAL_RSP_MFR);
            f.u16(self.node.manufacturer_code);
        } else {
            f.u8(FC_GLOBAL_RSP);
        }
        f.bytes(&[self.zcl_seq, REPORT_ATTRIBUTES]);
        f
    }

    pub(crate) fn send_to_bindings(&mut self, ep: u8, profile: u16, cluster: u16, frame: &[u8]) -> u16 {
        self.to_bindings(ep, cluster, |core, t| core.zcl_send_to(t, cluster, profile, ep, frame))
    }

    pub(crate) fn zcl_send_to(&mut self, t: Target, cluster: u16, profile: u16, ep: u8, frame: &[u8]) {
        match t {
            Target::Group(group) => self.aps_group(group, cluster, profile, ep, frame),
            Target::Node(short, dst_ep) => self.aps_data(short, dst_ep, cluster, profile, ep, frame),
        }
    }

    pub(crate) fn to_bindings(&mut self, ep: u8, cluster: u16, mut send: impl FnMut(&mut Self, Target)) -> u16 {
        let now = self.hal.now_ms();
        let mut unknown = None;
        let mut owed = 0u16;
        for (i, b) in self.bindings.into_iter().enumerate() {
            let short = (!b.group).then(|| self.resolve(b.dst));
            if b.used && short == Some(None) {
                unknown = unknown.into_iter().chain([(i <= self.addr_asked_slot as usize, i, b.dst)]).min();
            }
            if !b.used || b.cluster != cluster || b.src_ep != ep {
                continue;
            }
            match short {
                None => send(self, Target::Group(b.dst as u16)),
                Some(Some(short)) => send(self, Target::Node(short, b.dst_ep)),
                Some(None) => owed |= 1 << i,
            }
        }
        if let Some((_, i, dst)) = unknown.filter(|_| elapsed(now, self.addr_asked_at) >= super::ADDR_QUERY_MS) {
            self.addr_asked_at = now;
            self.addr_asked_slot = i as u8;
            self.zdo_nwk_addr_request(dst);
            self.stay_awake(super::Holder::Transaction, super::ADDR_QUERY_MS);
        }
        owed
    }

    fn zcl_global(&mut self, app: &mut impl Application, c: Ctx, cluster: u16, cmd: u8, mut r: Reader, seq: u8, rsp: &mut Long) -> Option<u8> {
        self.window_extend();
        let header = |rsp: &mut Long, id: u8| match c.mfr {
            Some(code) => {
                rsp.u8(FC_GLOBAL_RSP_MFR);
                rsp.u16(code);
                rsp.bytes(&[seq, id]);
            }
            None => rsp.bytes(&[FC_GLOBAL_RSP, seq, id]),
        };
        match cmd {
            READ_ATTRIBUTES => {
                header(rsp, READ_ATTRIBUTES_RSP);
                while let Some(id) = r.u16() {
                    let ty = self.type_of(app, c, cluster, id);
                    let table = ty == Some(diag::T_OCTETS) && cluster != BASIC;
                    if rsp.room() < frag::read_reserve(table) {
                        break;
                    }
                    let at = rsp.len();
                    rsp.u16(id);
                    match ty {
                        Some(ty) => {
                            rsp.u8(SUCCESS);
                            rsp.u8(ty);
                            self.value_of(app, c, cluster, id, rsp);
                        }
                        None => rsp.u8(UNSUPPORTED_ATTRIBUTE),
                    }
                    if frag::cut(rsp) {
                        rsp.truncate(at);
                        break;
                    }
                }
                None
            }
            WRITE_ATTRIBUTES | WRITE_ATTRIBUTES_UNDIVIDED | WRITE_ATTRIBUTES_NO_RSP => {
                header(rsp, WRITE_ATTRIBUTES_RSP);
                let undivided = cmd == WRITE_ATTRIBUTES_UNDIVIDED;
                let records = r;
                let mut failed = false;
                while let (Some(id), Some(ty)) = (r.u16(), r.u8()) {
                    let value = value_len(ty, &r).and_then(|n| r.take(n));
                    let status = match value {
                        Some(v) => self.write_status_at(app, c, cluster, id, ty, v),
                        None => INVALID_DATA_TYPE,
                    };
                    match value {
                        Some(v) if status == SUCCESS && !undivided => self.write_at(app, c, cluster, id, v),
                        _ => {}
                    }
                    if status != SUCCESS {
                        failed = true;
                        rsp.u8(status);
                        rsp.u16(id);
                    }
                    if value.is_none() {
                        break;
                    }
                }
                if undivided && !failed {
                    r = records;
                    let mut next = || {
                        let (id, ty) = (r.u16()?, r.u8()?);
                        Some((id, value_len(ty, &r).and_then(|n| r.take(n))?))
                    };
                    while let Some((id, v)) = next() {
                        self.write_at(app, c, cluster, id, v);
                    }
                }
                if !failed {
                    rsp.u8(SUCCESS);
                }
                if cmd == WRITE_ATTRIBUTES_NO_RSP {
                    rsp.clear();
                }
                None
            }
            CONFIGURE_REPORTING => {
                header(rsp, CONFIGURE_REPORTING_RSP);
                let mut failed = false;
                while let (Some(direction), Some(id)) = (r.u8(), r.u16()) {
                    let status = if direction != 0 {
                        if r.skip(2).is_none() {
                            break;
                        }
                        SUCCESS
                    } else {
                        let (Some(ty), Some(min_s), Some(max_s)) = (r.u8(), r.u16(), r.u16()) else {
                            break;
                        };
                        let change = if is_analog(ty) {
                            value_len(ty, &r).and_then(|n| r.take(n)).map(le)
                        } else {
                            Some(0)
                        };
                        let Some(change) = change else {
                            break;
                        };
                        let expected = self.type_of(app, c, cluster, id);
                        let reportable = self.reportable_at(app, c, cluster, id);
                        match expected {
                            None => UNSUPPORTED_ATTRIBUTE,
                            Some(_) if !reportable => UNREPORTABLE_ATTRIBUTE,
                            Some(t) if t != ty => INVALID_DATA_TYPE,
                            Some(_) if max_s != 0 && max_s < min_s && max_s != 0xFFFF => INVALID_VALUE,
                            Some(_) => match self.report_configure(app, c.ep, cluster, id, c.mfr.is_some(), min_s, max_s, change) {
                                Some(()) => SUCCESS,
                                None => INSUFFICIENT_SPACE,
                            },
                        }
                    };
                    if status != SUCCESS {
                        failed = true;
                        rsp.u8(status);
                        rsp.u8(direction);
                        rsp.u16(id);
                    }
                }
                if !failed {
                    rsp.u8(SUCCESS);
                }
                None
            }
            READ_REPORTING_CONFIG => {
                header(rsp, READ_REPORTING_CONFIG_RSP);
                while let (Some(direction), Some(id)) = (r.u8(), r.u16()) {
                    let ty = self.type_of(app, c, cluster, id);
                    let config = match (direction, ty) {
                        (0, Some(_)) if self.reportable_at(app, c, cluster, id) => {
                            Some(self.report_find(c.ep, cluster, id, c.mfr.is_some()).map_or((0xFFFF, 0xFFFF, 0), |x| (x.min_s, x.max_s, x.change)))
                        }
                        _ => None,
                    };
                    let mut record: Buffer<13> = Buffer::new();
                    match (config, ty) {
                        (Some((min_s, max_s, change)), Some(ty)) => {
                            record.u8(SUCCESS);
                            record.u8(0);
                            record.u16(id);
                            record.u8(ty);
                            record.u16(min_s);
                            record.u16(max_s);
                            if is_analog(ty) {
                                let n = value_len(ty, &Reader::new(&[])).unwrap_or(2);
                                record.bytes(&change.to_le_bytes()[..n.min(4)]);
                            }
                        }
                        (_, ty) => {
                            record.u8(if ty.is_some() { UNREPORTABLE_ATTRIBUTE } else { UNSUPPORTED_ATTRIBUTE });
                            record.u8(direction);
                            record.u16(id);
                        }
                    }
                    if record.len() > rsp.room() {
                        break;
                    }
                    rsp.bytes(record.as_slice());
                }
                None
            }
            DISCOVER_ATTRIBUTES | DISCOVER_ATTRIBUTES_EXTENDED => {
                let (Some(start), Some(max)) = (r.u16(), r.u8()) else {
                    return Some(MALFORMED_COMMAND);
                };
                let extended = cmd == DISCOVER_ATTRIBUTES_EXTENDED;
                header(rsp, if extended { DISCOVER_ATTRIBUTES_EXTENDED_RSP } else { DISCOVER_ATTRIBUTES_RSP });
                let complete_at = rsp.len();
                rsp.u8(1);
                let left = max.min(20);
                let mut found = [(0u16, 0u8); 20];
                let mut n = 0;
                let mut more = false;
                self.list_of(app, c, cluster, start, |id, ty| {
                    if n == left as usize {
                        more = true;
                        return;
                    }
                    found[n] = (id, ty);
                    n += 1;
                });
                for (id, ty) in found[..n].iter().copied() {
                    if !frag::fits(rsp, if extended { 4 } else { 3 }) {
                        more = true;
                        break;
                    }
                    rsp.u16(id);
                    rsp.u8(ty);
                    if extended {
                        rsp.u8(pack(&[(1, 0), (self.writable_at(app, c, cluster, id) as u16, 1), (self.reportable_at(app, c, cluster, id) as u16, 2)]) as u8);
                    }
                }
                if more {
                    rsp.set(complete_at, 0);
                }
                None
            }
            DISCOVER_COMMANDS_RECEIVED | DISCOVER_COMMANDS_GENERATED => {
                let (Some(start), Some(max)) = (r.u8(), r.u8()) else {
                    return Some(MALFORMED_COMMAND);
                };
                header(rsp, cmd + 1);
                let complete_at = rsp.len();
                rsp.u8(1);
                let mut left = max;
                let list: &[u8] = match (c.mfr, cluster == DIAGNOSTICS) {
                    (Some(_), _) if cluster == DIAGNOSTICS && cmd == DISCOVER_COMMANDS_RECEIVED => &[diag::CMD_CLEAR],
                    (Some(_), _) | (None, true) => &[],
                    (None, false) if cluster == IDENTIFY => identify::commands(cmd == DISCOVER_COMMANDS_GENERATED),
                    (None, false) => app.commands(c.ep, cluster, cmd == DISCOVER_COMMANDS_GENERATED),
                };
                for id in list.iter().filter(|id| **id >= start) {
                    if left == 0 || !frag::fits(rsp, 1) {
                        rsp.set(complete_at, 0);
                        break;
                    }
                    rsp.u8(*id);
                    left -= 1;
                }
                None
            }
            DEFAULT_RSP => None,
            _ => Some(UNSUP_COMMAND),
        }
    }

    pub(crate) fn group_status(&self, group: u16) -> u8 {
        if !(0x0001..=0xFFF7).contains(&group) {
            INVALID_VALUE
        } else if self.groups.contains(&group) {
            SUCCESS
        } else {
            NOT_FOUND
        }
    }

    pub(crate) fn group_add(&mut self, group: u16) -> u8 {
        match self.group_status(group) {
            NOT_FOUND => {}
            status => return status,
        }
        if let Some(i) = self.groups.iter().position(|g| *g == 0) {
            self.groups[i] = group;
            self.tables_dirty = true;
            SUCCESS
        } else {
            INSUFFICIENT_SPACE
        }
    }
}
