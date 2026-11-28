use super::{Application, Core, Cx, Stack, State, Status, ZclCommand};
use crate::hal::Hal;
#[doc = include_str!("../../docs/link.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Up,
    Searching,
    Down,
}

impl Link {
    pub(crate) fn of(state: State) -> Link {
        match state {
            State::Up => Link::Up,
            State::Scan | State::AssocPoll | State::AssocWait | State::WaitKey => Link::Searching,
            State::Down => Link::Down,
            State::Rejoin => Link::Searching,
        }
    }
}
#[doc = include_str!("../../docs/handle.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle(pub(crate) u8);

impl Handle {
    pub fn seq(self) -> u8 {
        self.0
    }
}
#[doc = include_str!("../../docs/outcome.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Delivered,
    NoAck,
    NoParent,
    NoAddress,
    Expired,
}
#[doc = include_str!("../../docs/event.md")]
#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    Link(Link),
    Sent { handle: Handle, outcome: Outcome },
    DefaultResponse { handle: Handle, command: u8, status: Status },
    Response { handle: Handle, frame: &'a ZclCommand<'a> },
    Unanswered { handle: Handle },
    Bound { ep: u8, cluster: u16 },
    Rejoined,
    RejoinFailed { retry_in_ms: u32 },
    NeedsCommissioning,
    LinkKeyExchange { ok: bool },
    AddressChanged { short: u16 },
    Identify { ep: u8, seconds: u16 },
    IdentifyEffect { ep: u8, effect: u8, variant: u8 },
}
#[doc = include_str!("../../docs/dest.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dest {
    Bindings,
    Group(u16),
    Node { short: u16, ep: u8 },
}
#[doc = include_str!("../../docs/send-options.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendOptions {
    pub disable_default_response: bool,
    pub aps_ack: bool,
    pub await_ms: u16,
    pub manufacturer: Option<u16>,
    pub server: bool,
}
pub(crate) const APS_ACK_BY_DEFAULT: bool = false;

impl Default for SendOptions {
    fn default() -> SendOptions {
        SendOptions { disable_default_response: false, aps_ack: APS_ACK_BY_DEFAULT, await_ms: 0, manufacturer: None, server: false }
    }
}
#[doc = include_str!("../../docs/send-error.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    NotJoined,
    NoBinding,
    NotOutput,
    Busy,
    TooLong,
}

impl<H: Hal> Core<H> {
    pub(crate) fn step_told(&mut self, app: &mut impl Application) {
        let before = Link::of(self.state);
        let (on, short) = (matches!(self.state, State::Up | State::Rejoin), self.nib.short);
        self.awake_expire();
        self.client_tell(app);
        self.step(app);
        self.client_tell(app);
        let after = Link::of(self.state);
        if after != before {
            app.event(&mut Cx::new(self), Event::Link(after)); crate::fwlog!(self.hal, app_link(before, after));
        }
        let changed = self.nib.short;
        if on && self.state == State::Up && changed != short {
            app.event(&mut Cx::new(self), Event::AddressChanged { short: changed });
        }
    }
}

impl<H: Hal, A: Application> Stack<H, A> {
    #[doc = include_str!("../../docs/with-app.md")]
    pub fn with_app<R>(&mut self, f: impl FnOnce(&mut A, &mut Cx<'_, H>) -> R) -> R {
        f(&mut self.app, &mut Cx::new(&mut self.core))
    }
}
