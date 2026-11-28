use super::{Application, Stack};
use crate::hal::Hal;
use crate::mac::Role;

const DAY_MS: u32 = 86_400_000;
#[doc = include_str!("../../docs/ota-policy.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OtaPolicy {
    pub block: u8,
    pub block_gap_ms: u32,
    pub burst_blocks: u16,
    pub burst_rest_ms: u32,
    pub response_wait_ms: u32,
    pub retries: u8,
    pub query_period_ms: u32,
    pub checkpoint: u32,
    pub block_period: bool,
}

impl OtaPolicy {
    pub const MAINS: OtaPolicy = OtaPolicy {
        block: 48,
        block_gap_ms: 0,
        burst_blocks: 0,
        burst_rest_ms: 0,
        response_wait_ms: 2_500,
        retries: 8,
        query_period_ms: DAY_MS,
        checkpoint: 0x1000,
        block_period: false,
    };
    pub const SLEEPY: OtaPolicy = OtaPolicy { block_period: true, ..OtaPolicy::MAINS };
    #[doc = include_str!("../../docs/ota-policy-of.md")]
    pub const fn of(role: Role) -> OtaPolicy {
        match role.listens() {
            true => OtaPolicy::MAINS,
            false => OtaPolicy::SLEEPY,
        }
    }
}
#[doc = include_str!("../../docs/ota-stage.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtaStage {
    Start,
    Continue,
}

impl<H: Hal, A: Application> Stack<H, A> {
    #[doc = include_str!("../../docs/stack-set-ota-policy.md")]
    pub fn set_ota_policy(&mut self, policy: OtaPolicy) {
        self.core.ota_choose(policy);
    }
    #[doc = include_str!("../../docs/stack-ota-policy.md")]
    pub fn ota_policy(&self) -> OtaPolicy {
        self.core.ota_policy()
    }
}
