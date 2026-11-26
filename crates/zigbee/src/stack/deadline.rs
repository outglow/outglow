use core::fmt::{self, Write};

use super::join::STEERING_OPEN_DUE;
use super::{Application, Core, Report, Stack, State, KEY_MISSED_MS, NO_TRUST_CENTER, SILENCE_MS};
use crate::hal::Hal;

const UNKNOWN_KEY_FRAMES: u8 = 5;
const NEVER_REPORTED: u16 = 0xFFFF;

pub(crate) fn soonest(now: u32, at: impl IntoIterator<Item = u32>) -> Option<u32> {
    at.into_iter().map(|at| (at.wrapping_sub(now) as i32).max(0)).min().map(|left| now.wrapping_add(left as u32))
}

impl Report {
    pub(crate) fn deadline(&self, now: u32, boolean: bool, value: Option<u16>) -> Option<u32> {
        let changed = value.is_none_or(|value| match boolean {
            true => value != self.last_value,
            false => value.abs_diff(self.last_value) >= self.change.max(1),
        });
        let after = |seconds: u16| self.last_sent.wrapping_add(seconds as u32 * 1000);
        let periodic = (self.max_s != 0).then(|| after(self.max_s));
        let on_change = changed.then(|| after(self.min_s));
        soonest(now, [periodic, on_change].into_iter().flatten().filter(|_| self.max_s != NEVER_REPORTED))
    }
}

impl<H: Hal> Core<H> {
    pub(crate) fn key_missed_deadline(&self, now: u32) -> Option<u32> {
        let waits = self.unknown_key_frames >= UNKNOWN_KEY_FRAMES && self.rejoin_wait.is_none() && self.nib.tc_ext != NO_TRUST_CENTER;
        soonest(now, waits.then_some(self.heard_at.wrapping_add(KEY_MISSED_MS + 1)))
    }

    pub(crate) fn link_deadline(&self, now: u32) -> Option<u32> {
        let once = [self.leave_at, self.channel_at.map(|c| c.0), self.pan_at.map(|p| p.0), self.announce_at, self.beacon_at, self.rejoin_wait.map(|w| w.1)];
        soonest(now, once.into_iter().flatten().chain([self.heard_at.wrapping_add(SILENCE_MS + 1)]))
    }

    pub(crate) fn tclk_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, (self.tclk_step != 0).then_some(self.tclk_at))
    }

    pub(crate) fn xreport_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, [self.xreport_at])
    }

    pub(crate) fn touchlink_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, self.touchlink.map(|t| t.until))
    }

    pub(crate) fn join_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, [self.timer])
    }

    fn joined_deadline(&self, app: &impl Application, now: u32) -> Option<u32> {
        let modules = [
            self.diag_deadline(now),
            self.box_deadline(now),
            self.link_deadline(now),
            self.key_missed_deadline(now),
            self.routing_deadline(now),
            self.net_deadline(now),
            self.parent_deadline(now),
            self.frag_deadline(now),
            self.gp_deadline(now),
            self.ota_deadline(now),
            self.tclk_deadline(now),
            self.report_deadline(app, now),
            self.xreport_deadline(now),
            #[cfg(feature = "sense")]
            self.sense_deadline(now),
        ];
        soonest(now, modules.into_iter().flatten())
    }

    pub(crate) fn next_deadline(&self, app: &impl Application, now: u32) -> Option<u32> {
        let by_state = match self.state {
            State::Up => self.joined_deadline(app, now),
            State::Down | State::Scan | State::AssocPoll | State::AssocWait | State::WaitKey => self.join_deadline(now),
        };
        soonest(now, [self.touchlink_deadline(now), app.next_deadline(now, self.state == State::Up), by_state].into_iter().flatten())
    }

    pub(crate) fn work_waiting(&self) -> bool {
        let unsaved = self.tables_dirty || self.xreports_dirty;
        let opening = self.steering == STEERING_OPEN_DUE && self.announce_at.is_none();
        self.state == State::Up && (unsaved || opening || self.children_unpublished())
    }

    pub(crate) fn wants_poll(&self, app: &impl Application) -> bool {
        self.deferred.is_some() || app.wants_poll(self.state == State::Up) || self.work_waiting()
    }
}

impl<H: Hal, A: Application> Stack<H, A> {
    #[doc = include_str!("../../docs/next-deadline.md")]
    pub fn next_deadline(&self, now: u32) -> Option<u32> {
        self.core.next_deadline(&self.app, now)
    }
    #[doc = include_str!("../../docs/wants-poll.md")]
    pub fn wants_poll(&self) -> bool {
        self.core.wants_poll(&self.app)
    }

    #[doc(hidden)]
    pub fn dump_state(&self, w: &mut dyn Write) -> fmt::Result {
        self.core.dump_state(w)?;
        self.app.dump_state(w)
    }
}

macro_rules! dump {
    ($w:ident: $($field:ident)*) => {
        $(writeln!($w, concat!(stringify!($field), " {:?}"), $field)?;)*
    };
}

pub(crate) use dump;

impl<H: Hal> Core<H> {
    fn dump_state(&self, w: &mut dyn Write) -> fmt::Result {
        let Core {
            hal,
            identity: _,
            ext,
            state,
            timer,
            scan_index,
            scan_found,
            join_lqi,
            steering,
            nib,
            key: _,
            fc_out,
            fc_stored,
            aps_fc_out,
            aps_fc_stored,
            tc_fc_next,
            mac_seq,
            nwk_seq,
            aps_counter,
            zdo_seq,
            zcl_seq,
            neighbors,
            routing,
            seen,
            aps_dups,
            groups,
            bindings,
            addr_map,
            addr_next,
            addr_asked_at,
            addr_asked_slot,
            parent,
            ota,
            gp,
            conflict,
            conflict_due,
            pan_report_at,
            manager,
            booted,
            touchlink,
            frag,
            reports,
            rx_signal,
            tables_dirty,
            reply_secured,
            deferred,
            announce_at,
            beacon_at,
            heard_at,
            searching,
            leave_at,
            leave_rejoin,
            rejoin,
            rejoin_wait,
            unknown_key_frames,
            channel_at,
            pan_at,
            tclk_step,
            tclk_at,
            tclk_tries,
            stats,
            diag,
            xreports,
            xreports_dirty,
            xreport_at,
            #[cfg(feature = "sense")]
            sense,
        } = self;
        let black_box = hal.black_box_ref();
        dump!(w: black_box ext state timer scan_index scan_found join_lqi steering nib fc_out fc_stored aps_fc_out aps_fc_stored tc_fc_next);
        dump!(w: mac_seq nwk_seq aps_counter zdo_seq zcl_seq neighbors routing seen aps_dups groups bindings addr_map addr_next addr_asked_at);
        dump!(w: addr_asked_slot parent ota gp conflict conflict_due pan_report_at manager booted touchlink frag reports rx_signal tables_dirty);
        dump!(w: reply_secured deferred announce_at beacon_at heard_at searching leave_at leave_rejoin rejoin rejoin_wait unknown_key_frames);
        dump!(w: channel_at pan_at tclk_step tclk_at tclk_tries stats diag xreports xreports_dirty xreport_at);
        #[cfg(feature = "sense")]
        dump!(w: sense);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;
