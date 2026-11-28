use core::num::NonZeroU8;

pub const MAX_SAME_NETWORK_RETRY_ATTEMPTS: u8 = 10;
pub const MIN_COMMISSIONING_TIME_S: u8 = 180;
pub const REC_SAME_NETWORK_RETRY_ATTEMPTS: u8 = 3;
pub const TC_LINK_KEY_EXCHANGE_TIMEOUT_MS: u32 = 5_000;
pub const TC_LINK_KEY_EXCHANGE_ATTEMPTS_MAX: u8 = 3;
pub const PRIMARY_CHANNEL_SET: u32 = 0x0210_8800;
pub const SECONDARY_CHANNEL_SET: u32 = CHANNEL_PAGE_0 ^ PRIMARY_CHANNEL_SET;
pub const NODE_COMMISSIONING_CAPABILITY: u8 = CAPABILITY_NETWORK_STEERING | if super::touchlink::SERVED { CAPABILITY_TOUCHLINK } else { 0 };
pub const REJOIN_INTERVAL_MS: u32 = 30_000;
pub const MAX_REJOIN_INTERVAL_MS: u32 = 900_000;
pub const LINK_KEY_SESSIONS_MAX: u8 = 3;
pub const TRUST_CENTER_REJOIN_SESSIONS_MAX: u8 = 3;

const CHANNEL_PAGE_0: u32 = 0x07FF_F800;
const CAPABILITY_NETWORK_STEERING: u8 = 1 << 0;
const CAPABILITY_TOUCHLINK: u8 = 1 << 3;
#[doc = include_str!("../../docs/bdb-start.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Auto,
    OnRequest,
}
#[doc = include_str!("../../docs/bdb-mode.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Steering,
    #[cfg(feature = "finding-binding")]
    FindingBinding { ep: u8 },
    #[cfg(all(feature = "finding-binding", feature = "groups"))]
    FindingBindingGroup { ep: u8, group: u16 },
}
#[doc = include_str!("../../docs/bdb-status.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommissioningStatus {
    Success,
    InProgress,
    NotAaCapable,
    NoNetwork,
    TargetFailure,
    FormationFailure,
    NoIdentifyQueryResponse,
    BindingTableFull,
    NoScanResponse,
    NotPermitted,
    TclkExFailure,
    NotOnANetwork,
    OnANetwork,
}
#[doc = include_str!("../../docs/bdb-join-link-key.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum JoinLinkKey {
    DefaultGlobal = 0x00,
    Distributed = 0x01,
    InstallCode = 0x02,
    Touchlink = 0x03,
}

pub(crate) const JOIN_LINK_KEYS: [Option<JoinLinkKey>; 4] = [Some(JoinLinkKey::DefaultGlobal), Some(JoinLinkKey::Distributed), None, Some(JoinLinkKey::InstallCode)];
#[doc = include_str!("../../docs/bdb-commissioning.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Commissioning {
    pub start: Start,
    pub primary_channels: u32,
    pub secondary_channels: u32,
    pub scan_rounds: Option<NonZeroU8>,
    pub tclk_attempts_max: u8,
    pub install_code_only: bool,
    pub same_network_attempts: Option<NonZeroU8>,
    pub rejoin_interval_ms: u32,
    pub max_rejoin_interval_ms: u32,
}

impl Commissioning {
    pub const AUTO: Commissioning = Commissioning {
        start: Start::Auto,
        primary_channels: PRIMARY_CHANNEL_SET,
        secondary_channels: SECONDARY_CHANNEL_SET,
        scan_rounds: None,
        tclk_attempts_max: TC_LINK_KEY_EXCHANGE_ATTEMPTS_MAX,
        install_code_only: false,
        same_network_attempts: None,
        rejoin_interval_ms: REJOIN_INTERVAL_MS,
        max_rejoin_interval_ms: MAX_REJOIN_INTERVAL_MS,
    };

    pub const ON_REQUEST: Commissioning = Commissioning {
        start: Start::OnRequest,
        scan_rounds: NonZeroU8::new(REC_SAME_NETWORK_RETRY_ATTEMPTS),
        same_network_attempts: NonZeroU8::new(REC_SAME_NETWORK_RETRY_ATTEMPTS),
        ..Commissioning::AUTO
    };
}

const NETWORKS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rejoining {
    pub interval: u32,
    pub scanned: bool,
    pub found: bool,
    pub trust_center: bool,
}

impl Rejoining {
    const fn after(interval: u32) -> Rejoining {
        Rejoining { interval, scanned: false, found: false, trust_center: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RejoinNews {
    Rejoined,
    Failed { retry_in_ms: u32 },
    LinkKey { ok: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tries {
    ext_pan: [u64; NETWORKS],
    failed: [u8; NETWORKS],
}

impl Tries {
    const NONE: Tries = Tries { ext_pan: [0; NETWORKS], failed: [0; NETWORKS] };

    fn of(&self, ext_pan: u64) -> Option<usize> {
        (0..NETWORKS).find(|&i| self.ext_pan[i] == ext_pan)
    }

    fn failures(&self, ext_pan: u64) -> u8 {
        self.of(ext_pan).map_or(0, |i| self.failed[i])
    }

    fn fail(&mut self, ext_pan: u64) {
        let fewest = (0..NETWORKS).min_by_key(|&i| self.failed[i]).unwrap_or(0);
        let i = self.of(ext_pan).unwrap_or(fewest);
        let before = if self.ext_pan[i] == ext_pan { self.failed[i] } else { 0 };
        (self.ext_pan[i], self.failed[i]) = (ext_pan, before.saturating_add(1));
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Bdb {
    pub config: Commissioning,
    pub status: CommissioningStatus,
    pub join_key: Option<JoinLinkKey>,
    pub rounds: Option<u8>,
    pub finished: Option<CommissioningStatus>,
    counts: (u8, u8),
    tries: Tries,
    pub rejoining: Option<Rejoining>,
    pub news: Option<RejoinNews>,
    pub unpaired: bool,
    pub link_key_sessions: u8,
    refused: u8,
    key_session_at: Option<u32>,
    key_sessions: u8,
}

impl Bdb {
    pub(crate) const fn new() -> Bdb {
        Bdb {
            config: Commissioning::AUTO,
            status: CommissioningStatus::Success,
            join_key: None,
            rounds: None,
            finished: None,
            counts: (4, 16),
            tries: Tries::NONE,
            rejoining: None,
            news: None,
            unpaired: false,
            link_key_sessions: 0,
            refused: 0,
            key_session_at: None,
            key_sessions: 0,
        }
    }

    #[inline(always)]
    pub(crate) fn configure(&mut self, config: Commissioning) {
        let primary = config.primary_channels & CHANNEL_PAGE_0;
        let secondary = config.secondary_channels & CHANNEL_PAGE_0 & !primary;
        let (primary, secondary) = match primary | secondary {
            0 => (PRIMARY_CHANNEL_SET, SECONDARY_CHANNEL_SET),
            _ => (primary, secondary),
        };
        self.config = Commissioning { primary_channels: primary, secondary_channels: secondary, ..config };
        self.counts = (primary.count_ones() as u8, (primary | secondary).count_ones() as u8);
    }

    pub(crate) fn channel_count(&self) -> u8 {
        self.counts.1
    }

    pub(crate) fn primary_count(&self) -> u8 {
        self.counts.0
    }

    pub(crate) fn channel(&self, index: u8) -> u8 {
        let (mask, n) = match index.checked_sub(self.counts.0) {
            None => (self.config.primary_channels, index),
            Some(n) => (self.config.secondary_channels, n),
        };
        (0..n).fold(mask, |m, _| m & m.wrapping_sub(1)).trailing_zeros() as u8
    }

    pub(crate) fn steering(&self) -> bool {
        self.rounds.is_some()
    }

    pub(crate) fn begin(&mut self) {
        self.link_key_sessions = 0;
        self.rounds = Some(0);
        self.status = CommissioningStatus::InProgress;
        self.tries = Tries::NONE;
    }

    pub(crate) fn round_begins(&mut self) {
        self.rounds = self.rounds.map(|n| n.saturating_add(1));
    }

    pub(crate) fn round_over(&mut self) {
        if self.rounds.zip(self.config.scan_rounds).is_some_and(|(n, max)| n >= max.get()) {
            self.finish(CommissioningStatus::NoNetwork);
        }
    }

    pub(crate) fn off_network(&mut self) {
        self.join_key = None;
        match (self.config.start, self.rounds) {
            (Start::Auto, None) => self.begin(),
            (Start::Auto, Some(_)) | (Start::OnRequest, _) => {}
        }
    }

    pub(crate) fn forget(&mut self) {
        self.rounds = None;
        self.rejoining = None;
        self.refused = 0;
    }

    pub(crate) fn finish(&mut self, status: CommissioningStatus) {
        self.rounds = None;
        self.status = status;
        self.finished = Some(status);
    }

    pub(crate) fn join_failed(&mut self, ext_pan: u64) {
        self.tries.fail(ext_pan);
    }

    pub(crate) fn passed_over(&self, ext_pan: u64) -> bool {
        let limit = self.config.same_network_attempts.filter(|_| self.steering());
        limit.is_some_and(|n| self.tries.failures(ext_pan) >= n.get().min(MAX_SAME_NETWORK_RETRY_ATTEMPTS))
    }

    pub(crate) fn rejoin_begins(&mut self) {
        self.rejoining = Some(Rejoining::after(self.config.rejoin_interval_ms));
    }

    pub(crate) fn rejoin_failed(&mut self, unverified: bool) -> u32 {
        let r = self.rejoining.unwrap_or(Rejoining::after(self.config.rejoin_interval_ms));
        if r.trust_center && unverified {
            self.refused = self.refused.saturating_add(1);
            self.unpaired |= self.refused == TRUST_CENTER_REJOIN_SESSIONS_MAX;
        }
        let next = r.interval.saturating_mul(2).min(self.config.max_rejoin_interval_ms);
        self.rejoining = Some(Rejoining::after(next));
        self.news = Some(RejoinNews::Failed { retry_in_ms: r.interval });
        r.interval
    }

    pub(crate) fn rejoined(&mut self) {
        self.rejoining = None;
        self.refused = 0;
        self.news = Some(RejoinNews::Rejoined);
    }

    pub(crate) fn trust_center_rejoins(&self) -> bool {
        self.refused < TRUST_CENTER_REJOIN_SESSIONS_MAX
    }

    pub(crate) fn key_session_due(&self, now: u32) -> u32 {
        let period = |n: u8| self.config.rejoin_interval_ms.saturating_mul(1 << n.min(16)).min(self.config.max_rejoin_interval_ms);
        match (self.key_session_at, self.key_sessions.checked_sub(1)) {
            (Some(at), Some(n)) => at.wrapping_add(period(n)),
            _ => now,
        }
    }

    pub(crate) fn key_session_begins(&mut self, now: u32) {
        self.key_session_at = Some(now);
        self.key_sessions = self.key_sessions.saturating_add(1);
    }

    pub(crate) fn key_changed(&mut self) {
        self.key_sessions = 0;
    }

    pub(crate) fn admits(&self, joining: bool, key: Option<JoinLinkKey>) -> bool {
        !(joining && self.config.install_code_only) || key == Some(JoinLinkKey::InstallCode)
    }
}

#[cfg(test)]
mod tests;
