use std::collections::VecDeque;

use scenarios::air::NodeId;
use scenarios::sims::app_colour::{app_status, status_request};
use scenarios::sims::ble_central::{connect_central, login_packet, secure_pw, session_key, unhx, zcl_tunnel_packet, COMMAND, PAIR, RND8, STATUS};

use crate::layout::*;
use crate::{put_u16, put_u8, Sim};

pub const LOGIN_NAME: &[u8] = b"unpaired";
pub const MESH_DEST: u16 = 0x0000;
pub const SUPERVISION_MS: f64 = 4_000.0;
const TELINK_BASE: [u8; 14] = [0x0d, 0x0c, 0x0b, 0x0a, 0x09, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x00];
const ATT_READ_BY_TYPE: u8 = 0x08;
const ATT_READ_BY_TYPE_RSP: u8 = 0x09;
const ATT_READ: u8 = 0x0a;
const ATT_READ_RSP: u8 = 0x0b;
const ATT_WRITE: u8 = 0x12;
const ATT_WRITE_RSP: u8 = 0x13;
const LOGIN_OK: u8 = 0x0d;
const ADV_IND: u8 = 0x0;
const SCAN_RSP: u8 = 0x4;
const AWOX: [u8; 2] = [0x60, 0x01];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    Discover,
    LoginWrite,
    LoginRead,
    Listen,
    Cccd,
    Command,
    User(u16),
}

struct Pending {
    want: Want,
    at: f64,
}

#[derive(Clone, Debug)]
pub struct Chr {
    pub handle: u16,
    pub props: u8,
    pub uuid: Vec<u8>,
}

impl Chr {
    pub fn role(&self) -> Option<u8> {
        (self.uuid.len() == 16 && self.uuid[2..] == TELINK_BASE).then_some(self.uuid[0])
    }
}

pub struct App {
    pub node: usize,
    id: NodeId,
    pub state: u8,
    since: f64,
    resets: u64,
    addr: Option<[u8; 6]>,
    pub chars: Vec<Chr>,
    pending: VecDeque<Pending>,
    key: Option<[u8; 16]>,
    commands: u64,
    notifications: u64,
    statuses: u64,
    status: Option<(f64, [u8; 19])>,
    events: i64,
    missed: i64,
    replies: i64,
    replies_at: f64,
}

impl App {
    fn active(&self) -> bool {
        matches!(self.state, BS_CONNECTING | BS_DISCOVERING | BS_LOGIN | BS_READY | BS_CLOSING)
    }

    fn handle(&self, role: u8) -> Option<u16> {
        self.chars.iter().find(|c| c.role() == Some(role)).map(|c| c.handle)
    }
}

#[derive(Default)]
pub struct Advert {
    addr: [u8; 6],
    name: String,
    product: u16,
    mesh: Option<u16>,
    count: u32,
    t: f64,
    connectable: bool,
    last: Option<(f64, u8)>,
}

fn ad_fields(data: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let n = data[at] as usize;
        if n == 0 || at + 1 + n > data.len() {
            break;
        }
        out.push((data[at + 1], &data[at + 2..at + 1 + n]));
        at += 1 + n;
    }
    out
}

impl Advert {
    fn heard(&mut self, pdu: &[u8], t: f64) {
        if pdu.len() < 8 {
            return;
        }
        let end = (2 + pdu[1] as usize).min(pdu.len());
        self.addr.copy_from_slice(&pdu[2..8]);
        self.t = t;
        let fields = ad_fields(&pdu[8..end]);
        let ours = |d: &[u8]| d.len() >= 4 && d[..2] == AWOX;
        match pdu[0] & 0x0F {
            ADV_IND => {
                self.connectable = true;
                for (ty, d) in fields {
                    match ty {
                        0x08 | 0x09 => self.name = String::from_utf8_lossy(d).into_owned(),
                        0xff if ours(d) => self.product = u16::from_le_bytes([d[2], d[3]]),
                        _ => {}
                    }
                }
            }
            SCAN_RSP => {
                for (ty, d) in fields {
                    if ty == 0xff && ours(d) && d.len() >= 13 {
                        self.product = u16::from_le_bytes([d[2], d[3]]);
                        self.mesh = Some(u16::from_le_bytes([d[11], d[12]]));
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn pdu_line(line: &str) -> Option<(f64, Vec<u8>)> {
    let rest = line.strip_prefix('[')?;
    let (ms, rest) = rest.split_once("] ")?;
    let ms: f64 = ms.trim().parse().ok()?;
    let kind = rest.get(..3)?.trim_end();
    let text = rest.get(4..)?;
    let (head, what, dir) = match (text.split_once(" -> "), text.split_once(" <- ")) {
        (Some((h, w)), None) => (h, w, BD_TO_BULB),
        (None, Some((h, w))) => (h, w, BD_FROM_BULB),
        (Some(a), Some(b)) if a.0.len() < b.0.len() => (a.0, a.1, BD_TO_BULB),
        (_, Some((h, w))) => (h, w, BD_FROM_BULB),
        (None, None) => ("", text, BD_TO_BULB),
    };
    if what.contains("] empty") {
        return None;
    }
    let mut words = head.split_whitespace();
    let mut event = NO_EVENT;
    let mut ch = 0u8;
    while let Some(w) = words.next() {
        match w {
            "ev" => event = words.next().and_then(|x| x.parse().ok()).unwrap_or(NO_EVENT),
            "ch" => ch = words.next().and_then(|x| x.parse().ok()).unwrap_or(0),
            _ => {}
        }
    }
    let layer = if kind == "air" {
        BL_ADV
    } else if what.contains("] ATT ") {
        BL_ATT
    } else if what.contains("] L2CAP") {
        BL_L2CAP
    } else if what.contains("] SMP ") {
        BL_SMP
    } else {
        BL_LINK
    };
    let mut b = vec![0u8; BLE_PDU_LEN];
    put_u8(&mut b, 0, dir);
    put_u8(&mut b, 1, layer);
    put_u8(&mut b, 2, ch);
    b[4..8].copy_from_slice(&event.to_le_bytes());
    b.extend_from_slice(what.as_bytes());
    Some((ms, b))
}

fn addr_number(a: &[u8; 6]) -> u64 {
    let mut b = [0u8; 8];
    b[..6].copy_from_slice(a);
    u64::from_le_bytes(b)
}

type Fail = (i32, String);

impl Sim {
    fn ble_line(&mut self, text: &str) {
        let now = self.now();
        let who = self.ble.as_ref().map(|a| self.who(a.node)).unwrap_or_default();
        self.line(&format!("[{now:9.3} ms] {who}BLE: {text}"));
    }

    fn ble_record(&mut self, t: f64, what: u8, op: u8, handle: u16, data: &[u8]) {
        let node = self.ble.as_ref().map_or(NODE_NONE, |a| a.node as u8);
        let mut b = vec![0u8; BLE_APP_LEN];
        put_u8(&mut b, 0, what);
        put_u8(&mut b, 1, op);
        put_u16(&mut b, 2, handle);
        b.extend_from_slice(data);
        self.ring.push(node, K_BLE_APP, t, b);
    }

    fn ble_state(&mut self, state: u8, text: &str) {
        let now = self.now();
        let Some(a) = self.ble.as_mut() else { return };
        a.state = state;
        a.since = now;
        let mut data = vec![state];
        data.extend_from_slice(text.as_bytes());
        self.ble_record(now, BA_STATE, 0, 0, &data);
        self.ble_line(text);
    }

    fn ble_error(&mut self, text: &str) {
        let now = self.now();
        self.ble_record(now, BA_ERROR, 0, 0, text.as_bytes());
        self.ble_line(text);
    }

    fn ble_detach(&mut self) {
        let Some(id) = self.ble.as_ref().map(|a| a.id) else { return };
        if let Some(t) = self.w.tap_mut(id).take() {
            let mut c = t.c.borrow_mut();
            if c.state == "connected" || c.state == "connecting" || c.state == "scan" || c.state == "terminate-ack" {
                c.state = "terminated";
            }
        }
        let mut r = self.w.node(id).ble_radio.b();
        r.central = None;
        r.conn_central = None;
    }

    fn ble_end(&mut self, state: u8, text: &str) {
        self.ble_detach();
        if let Some(a) = self.ble.as_mut() {
            a.pending.clear();
        }
        self.ble_state(state, text);
    }

    pub fn ble_connect(&mut self, i: usize) -> Result<(), Fail> {
        if self.cpi > BLE_CPI_MAX {
            return Err((
                E_CPI,
                format!(
                    "BLE needs cpi {BLE_CPI_MAX}: at cpi {} the chip's connection events miss their windows; restart the emulation at cpi {BLE_CPI_MAX}",
                    self.cpi
                ),
            ));
        }
        let Some(m) = self.nodes.get(i) else { return Err((E_ARG, format!("node {i}: there are {}", self.nodes.len()))) };
        let Some(d) = m.dev.as_deref() else { return Err((E_ARG, format!("{}: not an emulated chip", m.name))) };
        if !m.present || !d.powered {
            return Err((E_OFF, format!("{}: no supply, nothing advertises", m.name)));
        }
        if let Some(a) = self.ble.as_ref().filter(|a| a.active()) {
            return Err((E_BLE, format!("the phone is already with {}: disconnect first", self.nodes[a.node].name)));
        }
        let (id, resets) = (m.id, d.resets);
        connect_central(&mut self.w, id, BLE_INTERVAL, Some(BLE_SCAN_MS));
        let now = self.now();
        self.ble = Some(App {
            node: i,
            id,
            state: BS_NONE,
            since: now,
            resets,
            addr: None,
            chars: Vec::new(),
            pending: VecDeque::new(),
            key: None,
            commands: 0,
            notifications: 0,
            statuses: 0,
            status: None,
            events: 0,
            missed: 0,
            replies: 0,
            replies_at: now,
        });
        self.ble_state(BS_CONNECTING, &format!("scanning for {} ms, then connecting at an interval of {} ms", BLE_SCAN_MS, BLE_INTERVAL as f64 * 1.25));
        Ok(())
    }

    pub fn ble_disconnect(&mut self) -> Result<(), Fail> {
        let Some(a) = self.ble.as_ref().filter(|a| a.active()) else { return Err((E_BLE, "no BLE connection".into())) };
        let (state, id) = (a.state, a.id);
        if state == BS_CONNECTING {
            self.ble_end(BS_CLOSED, "connecting given up");
            return Ok(());
        }
        if let Some(t) = self.w.tap(id) {
            t.c.borrow_mut().terminate(0x13);
        }
        self.ble_state(BS_CLOSING, "LL_TERMINATE_IND, remote user terminated the connection (0x13)");
        Ok(())
    }

    fn ble_att(&mut self, pdu: Vec<u8>, want: Want) {
        let now = self.now();
        let Some(a) = self.ble.as_mut() else { return };
        a.pending.push_back(Pending { want, at: now });
        let id = a.id;
        let Some((q, c)) = self.w.tap(id).map(|t| (t.q.clone(), t.c.clone())) else { return };
        zbnode::bleatt::push(&q, &c, &mut self.w.node_mut(id).m, pdu);
    }

    fn ready(&self) -> Result<&App, Fail> {
        match self.ble.as_ref() {
            Some(a) if a.state == BS_READY => Ok(a),
            Some(a) if a.active() => Err((E_BLE, "the phone is not logged in yet".into())),
            _ => Err((E_BLE, "no BLE connection: connect first".into())),
        }
    }

    pub fn ble_command(&mut self, op: u8, a: u16, b: u8) -> Result<(), Fail> {
        let app = self.ready()?;
        let (Some(key), Some(h)) = (app.key, app.handle(COMMAND)) else { return Err((E_BLE, "no session key".into())) };
        let byte = |v: u16| u8::try_from(v).map_err(|_| (E_ARG, format!("{v}: 0..255")));
        let zcl: Option<(u16, Vec<u8>)> = match op {
            BO_STATUS => None,
            BO_OFF => Some((0x0006, vec![0])),
            BO_ON => Some((0x0006, vec![1])),
            BO_TOGGLE => Some((0x0006, vec![2])),
            BO_LEVEL => Some((0x0008, vec![0x04, byte(a)?, 2, 0, 0, 0, 0])),
            BO_MIREDS => Some((0x0300, vec![0x0a, a as u8, (a >> 8) as u8, 2, 0])),
            BO_COLOUR => Some((0x0300, vec![0x06, byte(a)?, b, 2, 0])),
            BO_ANIMATE => Some((0x0300, vec![0x41, 1, 0x00, 0x0C])),
            BO_STILL => Some((0x0300, vec![0x47, 0, 0, 0])),
            BO_CANDLE => Some((0x0008, vec![0x10, 1, 1])),
            BO_STEADY => Some((0x0008, vec![0x10, 0, 1])),
            _ => return Err((E_ARG, format!("app command {op}"))),
        };
        let (value, data) = match &zcl {
            None => (status_request(&key, MESH_DEST), Vec::new()),
            Some((cluster, args)) => {
                let mut d = cluster.to_le_bytes().to_vec();
                d.extend_from_slice(args);
                (zcl_tunnel_packet(&key, MESH_DEST, *cluster, args), d)
            }
        };
        let mut pdu = vec![ATT_WRITE];
        pdu.extend_from_slice(&h.to_le_bytes());
        pdu.extend_from_slice(&value);
        let now = self.now();
        self.ble_record(now, BA_COMMAND, op, h, &data);
        if let Some(app) = self.ble.as_mut() {
            app.commands += 1;
        }
        self.ble_att(pdu, Want::Command);
        Ok(())
    }

    pub fn ble_read(&mut self, handle: u16) -> Result<(), Fail> {
        self.ready()?;
        let mut pdu = vec![ATT_READ];
        pdu.extend_from_slice(&handle.to_le_bytes());
        self.ble_att(pdu, Want::User(handle));
        Ok(())
    }

    pub fn ble_write(&mut self, handle: u16, data: &[u8]) -> Result<(), Fail> {
        self.ready()?;
        if data.len() > 20 {
            return Err((E_ARG, format!("{} octets: at most 20 in one write", data.len())));
        }
        let mut pdu = vec![ATT_WRITE];
        pdu.extend_from_slice(&handle.to_le_bytes());
        pdu.extend_from_slice(data);
        self.ble_att(pdu, Want::User(handle));
        Ok(())
    }

    fn discover_from(&mut self, start: u16) {
        let mut q = vec![ATT_READ_BY_TYPE];
        q.extend_from_slice(&start.to_le_bytes());
        q.extend_from_slice(&0xFFFFu16.to_le_bytes());
        q.extend_from_slice(&0x2803u16.to_le_bytes());
        self.ble_att(q, Want::Discover);
    }

    fn write_to(&mut self, role: u8, data: &[u8], want: Want) -> bool {
        let Some(h) = self.ble.as_ref().and_then(|a| a.handle(role)) else { return false };
        let mut q = vec![ATT_WRITE];
        q.extend_from_slice(&h.to_le_bytes());
        q.extend_from_slice(data);
        self.ble_att(q, want);
        true
    }

    fn password(&self) -> Option<Vec<u8>> {
        let mut mac6 = self.ble.as_ref()?.addr?.to_vec();
        mac6.reverse();
        Some(secure_pw(&mac6))
    }

    fn discovered(&mut self, rsp: &[u8]) {
        let Some(a) = self.ble.as_mut() else { return };
        if rsp.first() == Some(&ATT_READ_BY_TYPE_RSP) && rsp.len() >= 2 && rsp[1] >= 5 {
            let ln = rsp[1] as usize;
            let mut last = 0u16;
            for e in rsp[2..].chunks(ln).filter(|e| e.len() >= 5) {
                let (h, props, vh) = (u16::from_le_bytes([e[0], e[1]]), e[2], u16::from_le_bytes([e[3], e[4]]));
                let uuid = e[5..].to_vec();
                match a.chars.iter_mut().find(|c| c.handle == vh) {
                    Some(c) => {
                        c.props = props;
                        c.uuid = uuid;
                    }
                    None => a.chars.push(Chr { handle: vh, props, uuid }),
                }
                last = h;
            }
            if last != 0 && last < 0xFFFF {
                self.discover_from(last + 1);
                return;
            }
        }
        a.chars.sort_by_key(|c| c.handle);
        let n = a.chars.len();
        let Some(pw) = self.password() else {
            self.ble_fail("no address of the bulb to log in with");
            return;
        };
        let packet = login_packet(LOGIN_NAME, &pw, &RND8);
        if !self.write_to(PAIR, &packet, Want::LoginWrite) {
            self.ble_fail(&format!("{n} characteristics, none of them the Telink mesh pairing 1914: not an AwoX mesh light"));
            return;
        }
        self.ble_state(BS_LOGIN, &format!("{n} characteristics found; mesh login as \"unpaired\" with the bulb's secure password"));
    }

    fn ble_fail(&mut self, text: &str) {
        let id = self.ble.as_ref().map(|a| a.id);
        if let Some(t) = id.and_then(|id| self.w.tap(id)) {
            t.c.borrow_mut().terminate(0x13);
        }
        self.ble_error(text);
        self.ble_end(BS_FAILED, text);
    }

    fn ble_response(&mut self, t: f64, rsp: Vec<u8>) {
        let Some(p) = self.ble.as_mut().and_then(|a| a.pending.pop_front()) else { return };
        match p.want {
            Want::Discover => self.discovered(&rsp),
            Want::LoginWrite if rsp.first() == Some(&ATT_WRITE_RSP) => {
                let Some(h) = self.ble.as_ref().and_then(|a| a.handle(PAIR)) else { return };
                let mut q = vec![ATT_READ];
                q.extend_from_slice(&h.to_le_bytes());
                self.ble_att(q, Want::LoginRead);
            }
            Want::LoginWrite => self.ble_fail(&format!("the login write was refused: {}", hex(&rsp))),
            Want::LoginRead => {
                let h = self.ble.as_ref().and_then(|a| a.handle(PAIR)).unwrap_or(0);
                let v = rsp.get(1..).unwrap_or_default().to_vec();
                let ok = rsp.first() == Some(&ATT_READ_RSP) && v.first() == Some(&LOGIN_OK) && v.len() >= 9;
                let mut data = vec![ok as u8];
                data.extend_from_slice(&v);
                self.ble_record(t, BA_LOGIN, 0, h, &data);
                if !ok {
                    self.ble_fail(&format!("login refused: {}", hex(&rsp)));
                    return;
                }
                let Some(pw) = self.password() else { return };
                let key = session_key(LOGIN_NAME, &pw, &RND8, &v[1..9]);
                if let Some(a) = self.ble.as_mut() {
                    a.key = Some(key);
                }
                self.write_to(STATUS, &[0x01], Want::Listen);
                if let Some(h) = self.ble.as_ref().and_then(|a| a.handle(STATUS)) {
                    let mut q = vec![ATT_WRITE];
                    q.extend_from_slice(&(h + 1).to_le_bytes());
                    q.extend_from_slice(&[0x01, 0x00]);
                    self.ble_att(q, Want::Cccd);
                }
            }
            Want::Listen => self.ble_state(BS_READY, "logged in (session key from the bulb's answer); its status notifications on 1911"),
            Want::Cccd => {}
            Want::Command if rsp.first() == Some(&ATT_WRITE_RSP) => {}
            Want::Command => self.ble_error(&format!("the command was refused: {}", hex(&rsp))),
            Want::User(h) => self.ble_record(t, BA_ATT, rsp.first().copied().unwrap_or(0), h, &rsp),
        }
    }

    fn ble_notification(&mut self, t: f64, handle: u16, value: &str) {
        let v = unhx(&value.replace("_(ind)", "").replace('_', ""));
        let Some(a) = self.ble.as_mut() else { return };
        a.notifications += 1;
        let status = a.key.filter(|_| Some(handle) == a.handle(STATUS)).and_then(|k| app_status(&k, &v));
        if let Some(d) = status {
            a.statuses += 1;
            a.status = Some((t, d));
        }
        self.ble_record(t, BA_NOTIFY, v.first().copied().unwrap_or(0), handle, &v);
        if let Some(d) = status {
            self.ble_record(t, BA_STATUS, 0x80, handle, &d);
        }
    }

    fn adverts_sync(&mut self) {
        for i in self.devs() {
            let m = &self.nodes[i];
            if !m.present || !m.dev.as_ref().is_some_and(|d| d.powered) {
                continue;
            }
            let id = m.id;
            let off = self.w.t_off(id);
            let entries = self.w.node(id).ble_radio.b().adv_tx.clone();
            let a = self.adverts.entry(i).or_default();
            let start = a.last.and_then(|(ms, ch)| entries.iter().rposition(|e| e.ms == ms && e.ch == ch)).map_or(0, |p| p + 1);
            for e in &entries[start..] {
                if e.pdu.first().is_some_and(|h| h & 0x0F == ADV_IND) && e.ch == 37 {
                    a.count += 1;
                }
                a.heard(&e.pdu, e.ms + off);
            }
            a.last = entries.last().map(|e| (e.ms, e.ch)).or(a.last);
        }
    }

    pub(crate) fn ble_sync(&mut self) {
        self.adverts_sync();
        let Some(app) = self.ble.as_ref().filter(|a| a.active()) else { return };
        let (i, id, resets) = (app.node, app.id, app.resets);
        let d = self.dev(i);
        if !self.nodes[i].present || !d.powered || d.resets != resets {
            self.ble_end(BS_CLOSED, "the bulb lost its supply or restarted: the connection is gone");
            return;
        }
        let off = self.w.t_off(id);
        let Some(tap) = self.w.tap_mut(id).as_mut() else {
            self.ble_end(BS_FAILED, "the central is gone");
            return;
        };
        tap.sync();
        let rsps = std::mem::take(&mut tap.rsps);
        let ntfs = std::mem::take(&mut tap.ntfs);
        tap.forget();
        let started = zbnode::bleatt::started(&tap.q);
        let (state, adv_a, events, missed, replies, lines) = {
            let mut c = tap.c.borrow_mut();
            c.channels.clear();
            c.sent.clear();
            c.att_log.clear();
            (c.state, c.adv_a.clone(), c.stats.events, c.stats.missed, c.stats.replies, std::mem::take(&mut c.transcript))
        };
        let node = i as u8;
        for l in &lines {
            if let Some((ms, b)) = pdu_line(l) {
                self.ring.push(node, K_BLE, ms + off, b);
            }
        }
        let now = self.now();
        if let Some(a) = self.ble.as_mut() {
            if adv_a.len() == 6 {
                a.addr = adv_a.try_into().ok();
            }
            a.events = events;
            a.missed = missed;
            if replies != a.replies {
                a.replies = replies;
                a.replies_at = now;
            }
        }
        for (t, rsp) in rsps {
            self.ble_response(t + off, rsp);
        }
        for (t, h, v) in ntfs {
            self.ble_notification(t + off, h as u16, &v);
        }
        let Some(a) = self.ble.as_ref().filter(|a| a.active()) else { return };
        match state {
            "terminated" | "failed" | "mic-failed" => {
                let why = if a.state == BS_CLOSING { "disconnected".to_string() } else { format!("the connection ended ({state})") };
                self.ble_end(BS_CLOSED, &why);
                return;
            }
            "connected" if a.state == BS_CONNECTING && started => {
                self.ble_state(BS_DISCOVERING, "connected; discovering the characteristics (Read By Type 0x2803)");
                self.discover_from(1);
                return;
            }
            _ => {}
        }
        if a.state == BS_CONNECTING && now - a.since > BLE_CONNECT_MS {
            self.ble_fail(&format!("no connection in {} s", BLE_CONNECT_MS / 1000.0));
        } else if a.pending.front().is_some_and(|p| now - p.at > BLE_ATT_MS) {
            self.ble_fail(&format!("no ATT response in {} s", BLE_ATT_MS / 1000.0));
        } else if a.state != BS_CONNECTING && now - a.replies_at > SUPERVISION_MS {
            self.ble_end(BS_CLOSED, &format!("the bulb has not answered for {} s: the connection is lost", SUPERVISION_MS / 1000.0));
        }
    }

    pub fn ble_table(&mut self) -> &[f64; BLE_OBS_LEN] {
        let mut o = [0.0; BLE_OBS_LEN];
        o[B_NODE] = -1.0;
        o[B_CPI] = self.cpi as f64;
        o[B_CPI_MAX] = BLE_CPI_MAX as f64;
        o[B_INTERVAL_MS] = BLE_INTERVAL as f64 * 1.25;
        o[B_STATUS_AT] = -1.0;
        o[B_ADDR] = -1.0;
        o[B_RSSI] = 0.0;
        if let Some(a) = &self.ble {
            o[B_STATE] = a.state as f64;
            o[B_NODE] = a.node as f64;
            o[B_SINCE] = a.since;
            o[B_EVENTS] = a.events as f64;
            o[B_MISSED] = a.missed as f64;
            o[B_HANDLES] = a.chars.len() as f64;
            o[B_COMMANDS] = a.commands as f64;
            o[B_NOTIFICATIONS] = a.notifications as f64;
            o[B_STATUSES] = a.statuses as f64;
            o[B_LOGGED_IN] = a.key.is_some() as u8 as f64;
            o[B_PENDING] = a.pending.len() as f64;
            o[B_ADDR] = a.addr.map_or(-1.0, |x| addr_number(&x) as f64);
            o[B_RSSI] = self.range.borrow().rssi(NodeId::Coord, a.id).round();
            if let Some((t, d)) = a.status {
                o[B_STATUS_AT] = t;
                o[B_STATUS_FLAGS] = d[12] as f64;
                o[B_STATUS_LEVEL] = d[13] as f64;
                o[B_STATUS_MIREDS] = u16::from_le_bytes([d[14], d[15]]) as f64;
                o[B_STATUS_HUE] = d[16] as f64;
                o[B_STATUS_SAT] = d[17] as f64;
                o[B_STATUS_ADDR] = u16::from_le_bytes([d[0], d[1]]) as f64;
                o[B_STATUS_PRODUCT] = u16::from_le_bytes([d[5], d[6]]) as f64;
            }
        }
        self.ble_out = o;
        &self.ble_out
    }

    pub fn ble_adverts(&self, out: &mut Vec<u8>) {
        out.clear();
        let r = self.range.borrow();
        for (&i, a) in &self.adverts {
            let m = &self.nodes[i];
            if a.count == 0 || !m.present {
                continue;
            }
            let connected = self.ble.as_ref().is_some_and(|b| b.node == i && b.active() && b.state != BS_CONNECTING);
            let flags = [(a.connectable, AF_CONNECTABLE), (a.mesh.is_some(), AF_SCAN_RSP), (connected, AF_CONNECTED)].iter().filter(|x| x.0).fold(0, |s, x| s | x.1);
            let name = &a.name.as_bytes()[..a.name.len().min(u8::MAX as usize)];
            let mut b = vec![0u8; ADV_LEN];
            put_u8(&mut b, 0, i as u8);
            put_u8(&mut b, 1, flags);
            put_u8(&mut b, 2, name.len() as u8);
            put_u16(&mut b, 4, a.product);
            put_u16(&mut b, 6, a.mesh.unwrap_or(NO_MESH));
            b[8..12].copy_from_slice(&a.count.to_le_bytes());
            b[16..24].copy_from_slice(&addr_number(&a.addr).to_le_bytes());
            b[24..32].copy_from_slice(&a.t.to_le_bytes());
            b[32..40].copy_from_slice(&r.rssi(NodeId::Coord, m.id).round().to_le_bytes());
            b.extend_from_slice(name);
            out.extend_from_slice(&b);
        }
    }

    pub fn ble_gatt(&self, out: &mut Vec<u8>) {
        out.clear();
        let Some(a) = &self.ble else { return };
        for c in &a.chars {
            let mut b = vec![0u8; CHR_LEN];
            put_u16(&mut b, 0, c.handle);
            put_u8(&mut b, 2, c.props);
            put_u8(&mut b, 3, c.role().unwrap_or(0));
            let n = c.uuid.len().min(CHR_UUID_MAX);
            put_u8(&mut b, 4, n as u8);
            b[8..8 + n].copy_from_slice(&c.uuid[..n]);
            out.extend_from_slice(&b);
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
