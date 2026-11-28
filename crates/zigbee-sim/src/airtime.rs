use zigbee::hal::Wake;

pub const BYTE_US: u64 = 32;
pub const PHY_HEADER: usize = 6;
pub const FCS: usize = 2;
pub const BACKOFF_US: u64 = 320;
pub const MIN_BE: u32 = 3;
pub const CCA_WINDOW_US: u64 = 128;
pub const ACK_TURNAROUND_US: u64 = 160;
pub const ACK_WAIT_US: u64 = 2000;
pub const ACK_LEN: usize = 3;

pub const DRIVER: &[(&str, u64)] = &[
    ("BACKOFF_US", BACKOFF_US),
    ("MIN_BE", MIN_BE as u64),
    ("CCA_WINDOW_US", CCA_WINDOW_US),
    ("ACK_TURNAROUND_US", ACK_TURNAROUND_US),
    ("ACK_WAIT_US", ACK_WAIT_US),
];

pub fn frame_us(mpdu_len: usize) -> u64 {
    (mpdu_len + FCS + PHY_HEADER) as u64 * BYTE_US
}

pub fn mean_backoff_us() -> u64 {
    ((1u64 << MIN_BE) - 1) * BACKOFF_US / 2
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Wakes {
    pub timer: u32,
    pub radio: u32,
    pub input: u32,
    pub other: u32,
}

impl Wakes {
    pub fn count(&mut self, why: Wake) {
        match why {
            Wake::Timer => self.timer += 1,
            Wake::Radio => self.radio += 1,
            Wake::Input(_) => self.input += 1,
            Wake::Other => self.other += 1,
        }
    }

    pub fn total(&self) -> u32 {
        self.timer + self.radio + self.input + self.other
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Activity {
    pub tx_us: u64,
    pub csma_us: u64,
    pub ack_us: u64,
    pub frames: u32,
    pub attempts: u32,
    pub rx_us: u64,
    pub cpu_polls: u64,
    pub empty_polls: u64,
    pub wakes: Wakes,
    pub missed: u32,
    pub nv_writes: u32,
    pub nv_erases: u32,
}

impl Activity {
    pub fn sent(&mut self, mpdu_len: usize, attempts: u8, acked: bool, ack_request: bool) {
        let attempts = attempts.max(1) as u64;
        self.frames += 1;
        self.attempts += attempts as u32;
        self.tx_us += frame_us(mpdu_len) * attempts;
        self.csma_us += (mean_backoff_us() + CCA_WINDOW_US) * attempts;
        if ack_request {
            let answered = acked as u64;
            self.ack_us += (attempts - answered) * ACK_WAIT_US + answered * (ACK_TURNAROUND_US + frame_us(ACK_LEN));
        }
    }

    pub fn since(&self, before: &Activity) -> Activity {
        Activity {
            tx_us: self.tx_us - before.tx_us,
            csma_us: self.csma_us - before.csma_us,
            ack_us: self.ack_us - before.ack_us,
            frames: self.frames - before.frames,
            attempts: self.attempts - before.attempts,
            rx_us: self.rx_us - before.rx_us,
            cpu_polls: self.cpu_polls - before.cpu_polls,
            empty_polls: self.empty_polls - before.empty_polls,
            wakes: Wakes { timer: self.wakes.timer - before.wakes.timer, radio: self.wakes.radio - before.wakes.radio, input: self.wakes.input - before.wakes.input, other: self.wakes.other - before.wakes.other },
            missed: self.missed - before.missed,
            nv_writes: self.nv_writes - before.nv_writes,
            nv_erases: self.nv_erases - before.nv_erases,
        }
    }
}
