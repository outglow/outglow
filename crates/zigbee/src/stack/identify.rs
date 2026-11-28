use super::deadline::soonest;
use super::zcl::{CLUSTER_REVISION, IDENTIFY, MALFORMED_COMMAND, SUCCESS, UNSUP_COMMAND};
use super::{Application, AttrInfo, Core, Cx, Event};
use crate::hal::Hal;
use crate::util::{due, Long, Reader};

pub const CLUSTER: u16 = IDENTIFY;
pub const IDENTIFY_TIME: u16 = 0x0000;
pub const CMD_IDENTIFY: u8 = 0x00;
pub const CMD_IDENTIFY_QUERY: u8 = 0x01;
pub const CMD_TRIGGER_EFFECT: u8 = 0x40;
pub const CMD_IDENTIFY_QUERY_RESPONSE: u8 = 0x00;
pub const REVISION: u16 = 2;
pub(crate) const SLOTS: usize = 1;
const T_U16: u8 = 0x21;
const FC_CLUSTER_RSP: u8 = 0x19;
const RECEIVED: [u8; 3] = [CMD_IDENTIFY, CMD_IDENTIFY_QUERY, CMD_TRIGGER_EFFECT];
const GENERATED: [u8; 1] = [CMD_IDENTIFY_QUERY_RESPONSE];

pub(crate) const ATTRIBUTES: [(u16, AttrInfo); 2] = [
    (IDENTIFY_TIME, AttrInfo { ty: T_U16, writable: true, reportable: false }),
    (CLUSTER_REVISION, AttrInfo { ty: T_U16, writable: false, reportable: false }),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Identifying {
    pub ep: u8,
    pub until: u32,
}

impl Identifying {
    pub(crate) const NONE: Identifying = Identifying { ep: 0, until: 0 };

    fn of(self, ep: u8) -> bool {
        ep != 0 && self.ep == ep
    }
}

pub(crate) fn attribute(id: u16) -> Option<AttrInfo> {
    match id {
        IDENTIFY_TIME => Some(ATTRIBUTES[0].1),
        CLUSTER_REVISION => Some(ATTRIBUTES[1].1),
        _ => None,
    }
}

pub(crate) fn commands(generated: bool) -> &'static [u8] {
    match generated {
        false => &RECEIVED,
        true => &GENERATED,
    }
}

pub(crate) fn seconds_left(ms: u32) -> u16 {
    ms.div_ceil(1000) as u16
}

impl<H: Hal> Core<H> {
    pub(crate) fn identify_left(&mut self, ep: u8) -> Option<u32> {
        let now = self.hal.now_ms();
        self.identify.iter().find(|s| s.of(ep) && !due(now, s.until)).map(|s| s.until.wrapping_sub(now))
    }

    pub(crate) fn identify_time(&mut self, ep: u8) -> u16 {
        self.identify_left(ep).map_or(0, seconds_left)
    }

    pub(crate) fn identify_start(&mut self, ep: u8, seconds: u16) -> Option<u8> {
        let now = self.hal.now_ms();
        let slot = self.identify.iter().position(|s| s.of(ep));
        if seconds == 0 {
            if let Some(i) = slot {
                self.identify[i] = Identifying::NONE;
            }
            return None;
        }
        let i = slot.or_else(|| self.identify.iter().position(|s| s.ep == 0)).unwrap_or(0);
        let other = self.identify[i].ep;
        self.identify[i] = Identifying { ep, until: now.wrapping_add(seconds as u32 * 1000) };
        (other != 0 && other != ep).then_some(other)
    }

    #[inline(never)]
    fn identify_tell(&mut self, app: &mut impl Application, event: Event<'static>) -> bool {
        let mut cx = Cx::new(self);
        app.event(&mut cx, event);
        cx.held()
    }

    pub(crate) fn identify_set(&mut self, app: &mut impl Application, ep: u8, seconds: u16) -> bool {
        if let Some(other) = self.identify_start(ep, seconds) {
            self.identify_tell(app, Event::Identify { ep: other, seconds: 0 });
        }
        self.identify_tell(app, Event::Identify { ep, seconds })
    }

    pub(crate) fn identify_reset(&mut self, app: &mut impl Application) -> bool {
        let (mut held, mut i) = (false, 0);
        while let Some(e) = app.endpoint(i) {
            if e.in_clusters.contains(&IDENTIFY) {
                held |= self.identify_set(app, e.id, 0);
            }
            i += 1;
        }
        held
    }

    pub(crate) fn identify_value(&mut self, ep: u8, id: u16, out: &mut Long) {
        match id {
            IDENTIFY_TIME => out.u16(self.identify_time(ep)),
            _ => out.u16(REVISION),
        }
    }

    pub(crate) fn identify_command(&mut self, app: &mut impl Application, ep: u8, cmd: u8, mut r: Reader, seq: u8, rsp: &mut Long) -> (u8, bool) {
        match cmd {
            CMD_IDENTIFY => match r.u16() {
                Some(seconds) => (SUCCESS, self.identify_set(app, ep, seconds)),
                None => (MALFORMED_COMMAND, false),
            },
            CMD_IDENTIFY_QUERY => {
                if let Some(left) = self.identify_left(ep) {
                    rsp.bytes(&[FC_CLUSTER_RSP, seq, CMD_IDENTIFY_QUERY_RESPONSE]);
                    rsp.u16(seconds_left(left));
                }
                (SUCCESS, false)
            }
            CMD_TRIGGER_EFFECT => {
                let (effect, variant) = (r.u8().unwrap_or(0), r.u8().unwrap_or(0));
                (SUCCESS, self.identify_tell(app, Event::IdentifyEffect { ep, effect, variant }))
            }
            _ => (UNSUP_COMMAND, false),
        }
    }

    pub(crate) fn identify_timers(&mut self, app: &mut impl Application, now: u32) {
        for i in 0..SLOTS {
            let s = self.identify[i];
            if s.ep != 0 && due(now, s.until) {
                self.identify[i] = Identifying::NONE;
                self.identify_tell(app, Event::Identify { ep: s.ep, seconds: 0 });
            }
        }
    }

    pub(crate) fn identify_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, self.identify.iter().filter(|s| s.ep != 0).map(|s| s.until))
    }
}
