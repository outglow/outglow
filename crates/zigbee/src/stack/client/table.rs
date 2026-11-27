use super::super::frag::SINGLE_MAX;
use super::super::limits::{CLIENT_ENDPOINTS, TRANSACTIONS};
use super::super::zcl::Target;
use super::super::{app, Application, Core, Cx, Dest, Event, Handle, Outcome, SendError, SendOptions, State};
use crate::hal::Hal;
use crate::util::Buf;

const SECURED_ROOM: usize = SINGLE_MAX - super::super::aps::SECURITY_OVERHEAD;
const FC_CLUSTER: u8 = 0x01;
const FC_MANUFACTURER: u8 = 0x04;
const FC_NO_DEFAULT_RESPONSE: u8 = 0x10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Transaction {
    seq: u8,
    sent: Option<Outcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClientEndpoint {
    id: u8,
    profile: u16,
    out: &'static [u16],
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Client {
    open: [Option<Transaction>; TRANSACTIONS],
    endpoints: [Option<ClientEndpoint>; CLIENT_ENDPOINTS],
    seen: Option<Outcome>,
}

impl Client {
    pub(crate) const fn new() -> Client {
        Client { open: [None; TRANSACTIONS], endpoints: [None; CLIENT_ENDPOINTS], seen: None }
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
        let mut found = app::endpoints(app).filter(|e| !e.out_clusters.is_empty());
        for slot in self.client.endpoints.iter_mut() {
            *slot = found.next().map(|e| ClientEndpoint { id: e.id, profile: e.profile, out: e.out_clusters });
        }
    }

    pub(crate) fn tx_seen(&mut self, outcome: Outcome) {
        self.client.seen = Some(outcome);
    }

    fn sent_to(&mut self, t: Target, cluster: u16, profile: u16, ep: u8, frame: &[u8]) -> Option<Outcome> {
        self.client.seen = None;
        self.zcl_send_to(t, cluster, profile, ep, frame);
        self.client.seen.take()
    }

    pub(crate) fn client_send(&mut self, ep: u8, to: Dest, cluster: u16, command: u8, payload: &[u8], options: SendOptions) -> Result<Handle, SendError> {
        if self.state != State::Up {
            return Err(SendError::NotJoined);
        }
        let Some(e) = self.client.endpoints.iter().flatten().find(|e| e.id == ep && e.out.contains(&cluster)).copied() else {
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
        self.zcl_seq = self.zcl_seq.wrapping_add(1);
        let seq = self.zcl_seq;
        let mut f = Buf::new();
        let ddr = if options.disable_default_response { FC_NO_DEFAULT_RESPONSE } else { 0 };
        match options.manufacturer {
            Some(code) => {
                f.u8(FC_CLUSTER | FC_MANUFACTURER | ddr);
                f.u16(code);
            }
            None => f.u8(FC_CLUSTER | ddr),
        }
        f.bytes(&[seq, command]);
        f.bytes(payload);
        let frame = f.as_slice();
        let sent = match to {
            Dest::Group(group) => self.sent_to(Target::Group(group), cluster, e.profile, ep, frame),
            Dest::Node { short, ep: dst_ep } => self.sent_to(Target::Node(short, dst_ep), cluster, e.profile, ep, frame),
            Dest::Bindings => {
                let mut sent = None;
                let owed = self.to_bindings(ep, cluster, |core, t| sent = worse(sent, core.sent_to(t, cluster, e.profile, ep, frame)));
                if owed != 0 {
                    sent = worse(sent, Some(Outcome::NoAddress));
                }
                sent
            }
        };
        if sent.is_some() {
            self.client.open[slot] = Some(Transaction { seq, sent });
        }
        Ok(Handle(seq))
    }

    pub(crate) fn client_deadline(&self, now: u32) -> Option<u32> {
        self.client.open.iter().flatten().any(|t| t.sent.is_some()).then_some(now)
    }

    pub(crate) fn client_tell(&mut self, app: &mut impl Application) {
        for i in 0..TRANSACTIONS {
            let Some(t) = self.client.open[i] else {
                continue;
            };
            self.client.open[i] = None;
            if let Some(outcome) = t.sent {
                app.event(&mut Cx::new(self), Event::Sent { handle: Handle(t.seq), outcome });
            }
        }
    }
}
