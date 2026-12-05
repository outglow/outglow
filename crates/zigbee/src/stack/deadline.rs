use core::fmt::{self, Write};

use super::join::STEERING_OPEN_DUE;
use super::{Application, Core, Stack, State, KEY_MISSED_MS, NO_TRUST_CENTER, SILENCE_MS};
use crate::hal::Hal;
use crate::util::fresh;
use super::reporting::TICK_MS;

const UNKNOWN_KEY_FRAMES: u8 = 5;
pub const MAX_SLEEP_MS: u32 = 1 << 30;

#[doc = include_str!("../../docs/soonest.md")]
pub fn soonest(now: u32, at: impl IntoIterator<Item = u32>) -> Option<u32> {
    at.into_iter().map(|at| (at.wrapping_sub(now) as i32).max(0)).min().map(|left| now.wrapping_add(left as u32))
}

impl<H: Hal> Core<H> {
    pub(crate) fn key_missed_deadline(&self, now: u32) -> Option<u32> {
        let waits = self.routes() && self.unknown_key_frames >= UNKNOWN_KEY_FRAMES && self.rejoin_wait.is_none() && self.nib.tc_ext != NO_TRUST_CENTER;
        soonest(now, waits.then_some(self.heard_at.wrapping_add(KEY_MISSED_MS + 1)))
    }

    pub(crate) fn link_deadline(&self, now: u32) -> Option<u32> {
        let once = [self.leave_at, self.channel_at.map(|c| c.0), self.pan_at.map(|p| p.0), self.announce_at, self.beacon_at, self.rejoin_wait.map(|w| w.1)];
        let silence = self.routes().then_some(self.heard_at.wrapping_add(SILENCE_MS + 1));
        soonest(now, once.into_iter().flatten().chain(silence))
    }

    pub(crate) fn tclk_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, (self.tclk_step != 0).then_some(self.tclk_at))
    }

    pub(crate) fn touchlink_deadline(&self, now: u32) -> Option<u32> {
        soonest(now, self.touchlink.map(|t| t.until()))
    }

    pub(crate) fn join_deadline(&self, now: u32) -> Option<u32> {
        let idle = self.state == State::Down && !self.bdb.steering();
        soonest(now, (!idle).then_some(self.timer))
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
            self.timeout_deadline(now),
            self.lost_deadline(now),
            self.report_deadline(app, now),
            self.fb_deadline(now),
        ];
        soonest(now, modules.into_iter().flatten())
    }

    pub(crate) fn next_deadline(&self, app: &impl Application, now: u32) -> Option<u32> {
        soonest(now, self.planned_deadline(app, now).into_iter().chain([now.wrapping_add(MAX_SLEEP_MS)]))
    }

    pub(crate) fn planned_deadline(&self, app: &impl Application, now: u32) -> Option<u32> {
        let by_state = match self.state {
            State::Up => self.joined_deadline(app, now),
            State::Down | State::Scan | State::AssocPoll | State::AssocWait | State::WaitKey => self.join_deadline(now),
            State::Rejoin => soonest(now, [self.rejoin_wait.map_or(self.timer, |w| w.1)]),
        };
        let reset = self.leave_at.filter(|_| self.state != State::Up && !self.leave_rejoin);
        let deadlines = [self.touchlink_deadline(now), app.next_deadline(now, self.state == State::Up), by_state, self.poll_deadline(now), self.awake.deadline(now), self.client_deadline(now), self.identify_deadline(now), soonest(now, reset)];
        soonest(now, deadlines.into_iter().flatten())
    }

    pub(crate) fn timers_fresh(&mut self, now: u32) {
        self.diag_fresh(now);
        self.box_fresh(now);
        self.report_at = fresh(now, self.report_at, TICK_MS);
        self.ota_fresh(now);
        self.poll_fresh(now);
    }

    pub(crate) fn work_waiting(&self) -> bool {
        let unsaved = (self.tables_dirty || self.reports_dirty || self.nv_owed != 0) && !self.nv_waits;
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

impl<H: Hal> Core<H> {
    fn dump_state(&self, w: &mut dyn Write) -> fmt::Result {
        let Core {
            hal,
            node: _,
            install_key: _,
            ext,
            state,
            timer,
            scan_index,
            scan_found,
            join_lqi,
            steering,
            bdb,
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
            upstream,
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
            ota_client,
            gp,
            conflict,
            conflict_due,
            pan_report_at,
            manager,
            booted,
            touchlink,
            frag,
            reports,
            report_defaults,
            reports_dirty,
            reports_spilled,
            bindings_spilled,
            report_at,
            rx_signal,
            tables_dirty,
            nv_owed,
            nv_waits,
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
            ed_timeout,
            stats,
            diag,
            rx_drained: _,
            awake,
            window,
            poll,
            client,
            identify,
            fb,
            sender: _,
        } = self;
        let black_box = hal.black_box_ref();
        dump!(w: black_box ext state timer scan_index scan_found join_lqi steering bdb nib fc_out fc_stored aps_fc_out aps_fc_stored tc_fc_next);
        dump!(w: mac_seq nwk_seq aps_counter zdo_seq zcl_seq neighbors upstream routing seen aps_dups groups bindings addr_map addr_next addr_asked_at);
        dump!(w: addr_asked_slot parent ota ota_client gp conflict conflict_due pan_report_at manager booted touchlink frag reports report_defaults reports_dirty reports_spilled bindings_spilled);
        dump!(w: report_at rx_signal tables_dirty nv_owed nv_waits reply_secured deferred announce_at beacon_at heard_at searching leave_at leave_rejoin rejoin rejoin_wait unknown_key_frames);
        dump!(w: channel_at pan_at tclk_step tclk_at tclk_tries ed_timeout stats diag awake window poll client identify fb);
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests;
