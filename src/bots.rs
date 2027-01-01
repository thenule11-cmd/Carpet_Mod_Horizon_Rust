use std::collections::VecDeque;
use std::time::{Duration, Instant};

use mod_api::{EntityRef, PlayerInput, PlayerRef};

pub fn valid_bot_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 16
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub fn bot_uuid_from_name(name: &str) -> u128 {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for b in b"carpet:".iter().chain(name.to_ascii_lowercase().as_bytes()) {
        h1 ^= *b as u64;
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 ^= (*b as u64).rotate_left(7);
        h2 = h2.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let raw = ((h1 as u128) << 64) | (h2 as u128);
    (raw & !(0xF_u128 << 76) & !(0x3_u128 << 62)) | (0x3_u128 << 76) | (0x2_u128 << 62)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarpetFlag {
    Jump,
    Sprint,
    Sneak,
}

#[derive(Clone, Debug)]
pub enum CarpetBotCmd {
    Spawn {
        name: String,
        dim_id: String,
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
        requester: Option<PlayerRef>,
    },
    Remove {
        name: String,
        kick: bool,
        requester: Option<PlayerRef>,
    },
    SetMove {
        name: String,
        forward: f32,
        strafe: f32,
    },
    ToggleFlag {
        name: String,
        flag: CarpetFlag,
    },
    Stop {
        name: String,
    },
    Look {
        name: String,
        yaw: f32,
        pitch: f32,
    },
}

#[derive(Clone, Debug)]
pub struct CarpetBot {
    pub name: String,
    pub uuid: u128,
    pub handle: Option<PlayerRef>,
    pub body: Option<EntityRef>,
    pub needs_presence: bool,
    pub dim_id: String,
    pub pos: [f64; 3],
    pub velocity: Option<[f64; 3]>,
    pub forward: f32,
    pub strafe: f32,
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
    pub yaw: f32,
    pub pitch: f32,
}

impl CarpetBot {
    pub fn to_input(&self) -> PlayerInput {
        let mut input = PlayerInput::default();
        input.forward = self.forward;
        input.strafe = self.strafe;
        input.jump = self.jump;
        input.sneak = self.sneak;
        input.sprint = self.sprint;
        input.yaw = self.yaw;
        input.pitch = self.pitch;
        input.velocity = self.velocity;
        input
    }
}

#[derive(Default)]
pub struct CarpetBots {
    pub live: Vec<CarpetBot>,
    pub pending_cmds: VecDeque<CarpetBotCmd>,
    last_step: Option<Instant>,
}

impl CarpetBots {
    pub fn should_step_now(&mut self) -> bool {
        let now = Instant::now();
        match self.last_step {
            Some(prev) if now.duration_since(prev) < Duration::from_millis(45) => false,
            _ => {
                self.last_step = Some(now);
                true
            }
        }
    }

    pub fn find_mut(&mut self, name: &str) -> Option<&mut CarpetBot> {
        self.live
            .iter_mut()
            .find(|b| b.name.eq_ignore_ascii_case(name))
    }

    pub fn remove_entry(&mut self, name: &str) -> Option<CarpetBot> {
        let idx = self
            .live
            .iter()
            .position(|b| b.name.eq_ignore_ascii_case(name))?;
        Some(self.live.remove(idx))
    }
}
