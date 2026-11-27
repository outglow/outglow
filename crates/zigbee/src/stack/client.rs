#[cfg(feature = "zcl-client")]
mod table;
#[cfg(not(feature = "zcl-client"))]
#[path = "client/table_off.rs"]
mod table;

pub(crate) use table::{Client, ANSWERS};

pub const ON_OFF: u16 = 0x0006;
pub const LEVEL: u16 = 0x0008;
pub const SCENES: u16 = 0x0005;
pub const IDENTIFY: u16 = 0x0003;

#[doc = include_str!("../../docs/client-command.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub cluster: u16,
    pub id: u8,
    len: u8,
    bytes: [u8; 6],
}

impl Command {
    const fn of(cluster: u16, id: u8, payload: &[u8]) -> Command {
        let mut bytes = [0u8; 6];
        let mut i = 0;
        while i < payload.len() {
            bytes[i] = payload[i];
            i += 1;
        }
        Command { cluster, id, len: payload.len() as u8, bytes }
    }

    pub fn payload(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }
}

#[doc = include_str!("../../docs/client-direction.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

impl Direction {
    const fn code(self) -> u8 {
        match self {
            Direction::Up => 0x00,
            Direction::Down => 0x01,
        }
    }
}

const fn with_on_off(id: u8, on_off: bool) -> u8 {
    if on_off {
        id + 4
    } else {
        id
    }
}

pub const fn off() -> Command {
    Command::of(ON_OFF, 0x00, &[])
}

pub const fn on() -> Command {
    Command::of(ON_OFF, 0x01, &[])
}

pub const fn toggle() -> Command {
    Command::of(ON_OFF, 0x02, &[])
}

pub const fn move_to_level(level: u8, tenths: u16, on_off: bool) -> Command {
    let t = tenths.to_le_bytes();
    Command::of(LEVEL, with_on_off(0x00, on_off), &[level, t[0], t[1], 0, 0])
}

pub const fn move_level(direction: Direction, rate: u8, on_off: bool) -> Command {
    Command::of(LEVEL, with_on_off(0x01, on_off), &[direction.code(), rate, 0, 0])
}

pub const fn step_level(direction: Direction, size: u8, tenths: u16, on_off: bool) -> Command {
    let t = tenths.to_le_bytes();
    Command::of(LEVEL, with_on_off(0x02, on_off), &[direction.code(), size, t[0], t[1], 0, 0])
}

pub const fn stop_level(on_off: bool) -> Command {
    Command::of(LEVEL, with_on_off(0x03, on_off), &[0, 0])
}

pub const fn recall_scene(group: u16, scene: u8, tenths: Option<u16>) -> Command {
    let g = group.to_le_bytes();
    match tenths {
        Some(t) => {
            let t = t.to_le_bytes();
            Command::of(SCENES, 0x05, &[g[0], g[1], scene, t[0], t[1]])
        }
        None => Command::of(SCENES, 0x05, &[g[0], g[1], scene]),
    }
}

pub const fn identify(seconds: u16) -> Command {
    let s = seconds.to_le_bytes();
    Command::of(IDENTIFY, 0x00, &[s[0], s[1]])
}
