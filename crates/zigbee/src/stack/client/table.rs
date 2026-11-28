use super::super::aps::SINGLE_MAX;
use super::super::limits::{CLIENT_ENDPOINTS, TRANSACTIONS};
use super::super::zcl::Target;
use super::super::{app, Application, Core, Cx, Dest, Event, Handle, Holder, Outcome, SendError, SendOptions, State, Status, ZclCommand, ADDR_QUERY_MS};
use crate::util::{due, elapsed};
use crate::hal::Hal;
use crate::util::Buf;

mod acked;

const SECURED_ROOM: usize = SINGLE_MAX - super::super::aps::SECURITY_OVERHEAD;
const FC_CLUSTER: u8 = 0x01;
const FC_MANUFACTURER: u8 = 0x04;
const FC_TO_CLIENT: u8 = 0x08;
const FC_NO_DEFAULT_RESPONSE: u8 = 0x10;
const DEFAULT_RSP: u8 = 0x0B;
pub(crate) const ANSWERS: bool = true;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Transaction {
    seq: u8,
    ep: u8,
    cluster: u16,
    server: bool,
    peer: Option<u16>,
    until: Option<u32>,
    sent: Option<Outcome>,
    acks: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClientEndpoint {
    id: u8,
    profile: u16,
    inputs: &'static [u16],
    out: &'static [u16],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Client {
    open: [Option<Transaction>; TRANSACTIONS],
    endpoints: [Option<ClientEndpoint>; CLIENT_ENDPOINTS],
    seen: Option<Outcome>,
    acked: acked::Acked,
    unanswered: u8,
}

impl Client {
    pub(crate) const fn new() -> Client {
        Client { open: [None; TRANSACTIONS], endpoints: [None; CLIENT_ENDPOINTS], seen: None, acked: acked::NONE, unanswered: 0 }
    }
}

fn worse(kept: Option<Outcome>, next: Option<Outcome>) -> Option<Outcome> {
    match kept {
        Some(o) if o != Outcome::Delivered => kept,
        _ => next.or(kept),
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn client_endpoints(&mut self, app: &impl Application) {
        let clients = app::endpoints(app).filter(|e| !e.out_clusters.is_empty());
        let mut found = clients.chain(app::endpoints(app).filter(|e| e.out_clusters.is_empty() && !e.in_clusters.is_empty()));
        for slot in self.client.endpoints.iter_mut() {
            *slot = found.next().map(|e| ClientEndpoint { id: e.id, profile: e.profile, inputs: e.in_clusters, out: e.out_clusters });
        }
    }

    pub(crate) fn tx_seen(&mut self, outcome: Outcome) {
        self.client.seen = Some(outcome);
    }

    fn sent_to(&mut self, t: Target, cluster: u16, profile: u16, ep: u8, frame: &[u8], ack: Option<u8>) -> (Option<Outcome>, u8) {
        if let (Target::Node(short, dst_ep), Some(handle)) = (t, ack) {
            return self.aps_acked(handle, short, dst_ep, cluster, profile, ep, frame);
        }
        self.client.seen = None;
        self.zcl_send_to(t, cluster, profile, ep, frame);
        (self.client.seen.take(), 0)
    }

    pub(crate) fn client_send(&mut self, ep: u8, to: Dest, cluster: u16, command: u8, payload: &[u8], options: SendOptions) -> Result<Handle, SendError> {
        if self.state != State::Up {
            return Err(SendError::NotJoined);
        }
        let side = |e: &ClientEndpoint| if options.server { e.inputs } else { e.out };
        let Some(e) = self.client.endpoints.iter().flatten().find(|e| e.id == ep && side(e).contains(&cluster)).copied() else {
            return Err(SendError::NotOutput);
        };
        let header = if options.manufacturer.is_some() { 5 } else { 3 };
        if header + payload.len() > SECURED_ROOM {
            return Err(SendError::TooLong);
        }
        if to == Dest::Bindings && !self.bindings.iter().any(|b| b.used && b.src_ep == ep && b.cluster == cluster) {
            return Err(SendError::NoBinding);
        }
        let Some(slot) = self.client.open.iter().position(Option::is_none) else {
            return Err(SendError::Busy);
        };
        let unicast = |b: &&super::super::Binding| b.used && !b.group && b.src_ep == ep && b.cluster == cluster;
        let needed = match (options.aps_ack, to) {
            (false, _) | (true, Dest::Group(_)) => 0,
            (true, Dest::Node { .. }) => 1,
            (true, Dest::Bindings) => self.bindings.iter().filter(unicast).count(),
        };
        if needed > self.acked_room() {
            return Err(SendError::Busy);
        }
        self.zcl_seq = self.zcl_seq.wrapping_add(1);
        let seq = self.zcl_seq;
        let mut f = Buf::new();
        let ddr = if options.disable_default_response { FC_NO_DEFAULT_RESPONSE } else { 0 };
        let direction = if options.server { FC_TO_CLIENT } else { 0 };
        match options.manufacturer {
            Some(code) => {
                f.u8(FC_CLUSTER | FC_MANUFACTURER | direction | ddr);
                f.u16(code);
            }
            None => f.u8(FC_CLUSTER | direction | ddr),
        }
        f.bytes(&[seq, command]);
        f.bytes(payload);
        let frame = f.as_slice();
        let ack = options.aps_ack.then_some(seq);
        let ((sent, acks), peer) = match to {
            Dest::Group(group) => (self.sent_to(Target::Group(group), cluster, e.profile, ep, frame, None), None),
            Dest::Node { short, ep: dst_ep } => (self.sent_to(Target::Node(short, dst_ep), cluster, e.profile, ep, frame, ack), Some(short)),
            Dest::Bindings => {
                let (mut sent, mut acks, mut peers, mut peer) = (None, 0u8, 0u8, None);
                let owed = self.to_bindings(ep, cluster, |core, t| {
                    peers += 1;
                    peer = match t {
                        Target::Node(short, _) => Some(short),
                        Target::Group(_) => None,
                    };
                    let (outcome, waiting) = core.sent_to(t, cluster, e.profile, ep, frame, ack);
                    sent = worse(sent, outcome);
                    acks += waiting;
                });
                if owed != 0 {
                    sent = worse(sent, Some(Outcome::NoAddress));
                }
                ((sent, acks), peer.filter(|_| peers == 1 && owed == 0))
            }
        };
        let now = self.hal.now_ms();
        let until = (options.await_ms != 0).then(|| now.wrapping_add(options.await_ms as u32));
        if until.is_some() {
            self.stay_awake(Holder::Transaction, options.await_ms as u32);
            self.expect_answer(now);
        }
        if sent.is_some() || until.is_some() || acks != 0 {
            self.client.open[slot] = Some(Transaction { seq, ep, cluster, server: options.server, peer, until, sent, acks });
        }
        Ok(Handle(seq))
    }

    pub(crate) fn client_unanswered(&self) -> u8 {
        self.client.unanswered
    }

    pub(crate) fn forget_unanswered(&mut self) {
        self.client.unanswered = 0;
    }

    pub(crate) fn client_deadline(&self, now: u32) -> Option<u32> {
        let open = self.client.open.iter().flatten().filter(|t| t.acks == 0);
        let told = open.clone().any(|t| t.sent.is_some()).then_some(now);
        super::super::deadline::soonest(now, open.filter_map(|t| t.until).chain(told).chain(self.acked_deadline()))
    }

    fn client_waits(&self) -> bool {
        self.client.open.iter().flatten().any(|t| t.until.is_some())
    }

    fn client_closed(&mut self) {
        if self.client_waits() {
            return;
        }
        self.awake.release(Holder::Transaction);
        let asked = elapsed(self.hal.now_ms(), self.addr_asked_at);
        if asked < ADDR_QUERY_MS {
            self.stay_awake(Holder::Transaction, ADDR_QUERY_MS - asked);
        }
    }

    fn told_sent(&mut self, app: &mut impl Application, i: usize) {
        let Some(t) = self.client.open[i] else {
            return;
        };
        if let Some(outcome) = t.sent.filter(|_| t.acks == 0) {
            if let Some(open) = self.client.open[i].as_mut() {
                open.sent = None;
            }
            app.event(&mut Cx::new(self), Event::Sent { handle: Handle(t.seq), outcome });
        }
    }

    pub(crate) fn client_tell(&mut self, app: &mut impl Application) {
        self.acked_timers();
        for i in 0..TRANSACTIONS {
            self.told_sent(app, i);
            let Some(t) = self.client.open[i] else {
                continue;
            };
            let now = self.hal.now_ms();
            match t.until {
                _ if t.acks != 0 => {}
                Some(until) if due(now, until) => {
                    self.client.open[i] = None;
                    self.client_closed();
                    let acked = !self.routes() && self.ed_timeout.failures == 0;
                    self.client.unanswered = self.client.unanswered.saturating_add(acked as u8);
                    app.event(&mut Cx::new(self), Event::Unanswered { handle: Handle(t.seq) });
                }
                Some(_) => {}
                None => self.client.open[i] = None,
            }
        }
    }

    pub(crate) fn client_answer(&mut self, app: &mut impl Application, c: &ZclCommand<'_>) -> bool {
        let matches = |t: &Transaction| t.until.is_some() && t.server != c.to_client && (t.seq, t.cluster, t.ep) == (c.seq, c.cluster, c.ep) && t.peer.is_none_or(|p| p == c.src);
        let Some(i) = self.client.open.iter().position(|t| t.as_ref().is_some_and(matches)) else {
            return false;
        };
        let default_response = match (c.global, c.id, c.payload) {
            (true, DEFAULT_RSP, [command, status, ..]) => Some((*command, Status(*status))),
            (true, DEFAULT_RSP, _) => return false,
            _ => None,
        };
        if let Some(t) = self.client.open[i].as_mut().filter(|t| t.acks != 0) {
            (t.acks, t.sent) = (0, worse(t.sent, Some(Outcome::Delivered)));
            self.acked_answered(c.seq);
        }
        self.told_sent(app, i);
        self.client.open[i] = None;
        self.client_closed();
        self.forget_unanswered();
        let handle = Handle(c.seq);
        let event = match default_response {
            Some((command, status)) => Event::DefaultResponse { handle, command, status },
            None => Event::Response { handle, frame: c },
        };
        app.event(&mut Cx::new(self), event);
        true
    }
}

#[cfg(test)]
mod tests;
