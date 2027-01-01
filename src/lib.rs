use mod_api::{
    self, ClientHost, ClientTickPostEvent, Command, CommandArgumentValue, CommandSource,
    DrawContext, EntityRef, FakePlayerPresence, Flow, GuiVertex, Hooks, KeyRegistration,
    RegisterCommandsEvent, Registrar, RegistrationContext, RenderGuiPostEvent,
    RunModCommandEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenRenderPostEvent, ScreenRenderPreEvent, ServerHost,
    ServerTickEvent, SpawnReason, SubmitCustomGeometryEvent, Text, WorldDepth, WorldLine,
};
use std::f32::consts::FRAC_PI_2;
use std::sync::{Mutex, MutexGuard};

mod bots;
mod config;
mod metrics;

const ID: &str = "fabric_carpet";

// Carpet palette matching the minimalist stone-slate CM logo
const ACCENT: u32 = 0xFF94_A3B8; // crisp slate silver
const ACCENT_HI: u32 = 0xFFCB_D5E1;
const ACCENT_DIM: u32 = 0xFF28_303B;
const TEAL: u32 = 0xFF5E_EAD4; // MSPT healthy indicator
const PANEL_BG: u32 = 0xE610_1215;
const CARD_BG: u32 = 0x16FF_FFFF;
const BORDER: u32 = 0x2BFF_FFFF;
const WHITE: u32 = 0xFFF1_F5F9;
const MUTED: u32 = 0xFF94_A3B8;
const DARK: u32 = 0xFF0F_172A;

struct State {
    cfg: config::CarpetConfig,
    meter: metrics::TickMeter,
    counters: metrics::HopperCounters,
    bots: bots::CarpetBots,
    loaded: bool,
    dirty: bool,
    pending_close: bool,
    binding_menu: bool,
    new_menu_key: Option<String>,
    dragging: Option<usize>, // 0 = target TPS, 1 = chunk grid radius
    status_note: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cfg: config::CarpetConfig::default(),
            meter: metrics::TickMeter::default(),
            counters: metrics::HopperCounters::default(),
            bots: bots::CarpetBots::default(),
            loaded: false,
            dirty: false,
            pending_close: false,
            binding_menu: false,
            new_menu_key: None,
            dragging: None,
            status_note: "Commands ready: /player <name> spawn | /carpet <rule> <bool>".to_string(),
        }
    }
}

#[derive(Clone, Copy)]
enum Hit {
    Close,
    Toggle(&'static str),
    Slider(usize),
    ResetCounters,
    RebindMenu,
}

const TOGGLES: [(&str, &str); 8] = [
    ("enabled", "Carpet Enabled"),
    ("flippinCactus", "flippinCactus"),
    ("accurateBlockPlacement", "accurateBlockPlacement"),
    ("creativeNoClip", "creativeNoClip"),
    ("renewableSand", "renewableSand"),
    ("stackableShulkerBoxes", "stackableShulkerBoxes"),
    ("hopperCounters", "hopperCounters"),
    ("debugChunkGrid", "Chunk Grid Overlay"),
];

fn toggle_value(cfg: &config::CarpetConfig, key: &str) -> bool {
    match key {
        "enabled" => cfg.enabled,
        "flippinCactus" => cfg.flippin_cactus,
        "accurateBlockPlacement" => cfg.accurate_block_placement,
        "creativeNoClip" => cfg.creative_no_clip,
        "renewableSand" => cfg.renewable_sand,
        "stackableShulkerBoxes" => cfg.stackable_shulker_boxes,
        "hopperCounters" => cfg.hopper_counters,
        _ => cfg.debug_chunk_grid,
    }
}

fn flip_toggle(cfg: &mut config::CarpetConfig, key: &str) {
    match key {
        "enabled" => cfg.enabled = !cfg.enabled,
        "flippinCactus" => cfg.flippin_cactus = !cfg.flippin_cactus,
        "accurateBlockPlacement" => {
            cfg.accurate_block_placement = !cfg.accurate_block_placement;
        }
        "creativeNoClip" => cfg.creative_no_clip = !cfg.creative_no_clip,
        "renewableSand" => cfg.renewable_sand = !cfg.renewable_sand,
        "stackableShulkerBoxes" => {
            cfg.stackable_shulker_boxes = !cfg.stackable_shulker_boxes;
        }
        "hopperCounters" => cfg.hopper_counters = !cfg.hopper_counters,
        _ => cfg.debug_chunk_grid = !cfg.debug_chunk_grid,
    }
}

fn set_rule_bool(cfg: &mut config::CarpetConfig, rule: &str, value: bool) -> bool {
    match rule {
        "enabled" => cfg.enabled = value,
        "flippinCactus" => cfg.flippin_cactus = value,
        "accurateBlockPlacement" => cfg.accurate_block_placement = value,
        "creativeNoClip" => cfg.creative_no_clip = value,
        "renewableSand" => cfg.renewable_sand = value,
        "xpNoCooldown" => cfg.xp_no_cooldown = value,
        "stackableShulkerBoxes" => cfg.stackable_shulker_boxes = value,
        "hopperCounters" => cfg.hopper_counters = value,
        "debugChunkGrid" => cfg.debug_chunk_grid = value,
        "showHudTps" => cfg.show_hud_tps = value,
        _ => return false,
    }
    true
}

fn panel_rect(w: f32, h: f32) -> [f32; 4] {
    let pw = 560.0_f32.min(w - 32.0);
    let ph = 390.0_f32.min(h - 32.0);
    [((w - pw) * 0.5).floor(), ((h - ph) * 0.5).floor(), pw, ph]
}

fn layout(w: f32, h: f32) -> Vec<([f32; 4], Hit)> {
    let [px, py, pw, _ph] = panel_rect(w, h);
    let mut out = Vec::new();
    out.push(([px + pw - 36.0, py + 12.0, 24.0, 24.0], Hit::Close));

    let gx = px + 18.0;
    let gw = pw - 36.0;
    let bw = (gw - 10.0) * 0.5;
    for (idx, &(k, _)) in TOGGLES.iter().enumerate() {
        let r = idx / 2;
        let c = idx % 2;
        out.push(([gx + c as f32 * (bw + 10.0), py + 66.0 + r as f32 * 36.0, bw, 30.0], Hit::Toggle(k)));
    }
    out.push(([gx, py + 220.0, bw, 34.0], Hit::Slider(0)));
    out.push(([gx + bw + 10.0, py + 220.0, bw, 34.0], Hit::Slider(1)));
    out.push(([gx, py + 274.0, bw, 32.0], Hit::ResetCounters));
    out.push(([gx + bw + 10.0, py + 274.0, bw, 32.0], Hit::RebindMenu));
    out
}

fn inside([x, y, w, h]: [f32; 4], [mx, my]: [f32; 2]) -> bool {
    mx >= x && mx < x + w && my >= y && my < y + h
}

fn rounded_outline([x, y, w, h]: [f32; 4], r: f32) -> Vec<[f32; 2]> {
    const STEPS: usize = 6;
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let corners = [
        (x + w - r, y + h - r),
        (x + r, y + h - r),
        (x + r, y + r),
        (x + w - r, y + r),
    ];
    let mut pts = Vec::with_capacity(4 * (STEPS + 1));
    for (q, (cx, cy)) in corners.into_iter().enumerate() {
        for s in 0..=STEPS {
            let a = (q as f32 + s as f32 / STEPS as f32) * FRAC_PI_2;
            pts.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
    }
    pts
}

fn draw_rect(draw: &mut dyn DrawContext, rect: [f32; 4], r: f32, color: u32) {
    let [x, y, w, h] = rect;
    let pts = rounded_outline(rect, r);
    let center = GuiVertex { pos: [x + w * 0.5, y + h * 0.5], argb: color };
    let mut mesh = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let j = (i + 1) % pts.len();
        mesh.push([
            center,
            GuiVertex { pos: pts[i], argb: color },
            GuiVertex { pos: pts[j], argb: color },
        ]);
    }
    draw.triangles(&mesh);
}

fn draw_outline(draw: &mut dyn DrawContext, rect: [f32; 4], r: f32, color: u32) {
    let outer = rounded_outline(rect, r);
    let inner = rounded_outline([rect[0] + 1.0, rect[1] + 1.0, rect[2] - 2.0, rect[3] - 2.0], (r - 1.0).max(0.0));
    let mut mesh = Vec::new();
    for i in 0..outer.len() {
        let j = (i + 1) % outer.len();
        let a = GuiVertex { pos: outer[i], argb: color };
        let b = GuiVertex { pos: outer[j], argb: color };
        let c = GuiVertex { pos: inner[j], argb: color };
        let d = GuiVertex { pos: inner[i], argb: color };
        mesh.extend([[a, b, c], [a, c, d]]);
    }
    draw.triangles(&mesh);
}

fn pretty_key(key: &str) -> String {
    key.trim_start_matches("key.keyboard.")
        .trim_start_matches("key.")
        .replace('.', " ")
        .to_uppercase()
}

pub struct Mod {
    state: Mutex<State>,
}

impl Default for Mod {
    fn default() -> Self {
        Self { state: Mutex::new(State::default()) }
    }
}

impl Mod {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.register_key_mapping(
            KeyRegistration::new("carpet_menu", "key.keyboard.f10").label("Carpet Rules"),
        );
    }

    fn register_commands(
        &self,
        _: &mut dyn ServerHost,
        event: &mut RegisterCommandsEvent<'_>,
    ) {
        event.commands.extend([
            Command::new("carpet"),
            Command::new("carpet <rule:word> <value:boolean>"),
            Command::new("player list"),
            Command::new("player <name:word> spawn"),
            Command::new("player <name:word> spawn at <pos:vec3>"),
            Command::new("player <name:word> stop"),
            Command::new("player <name:word> attack"),
            Command::new("player <name:word> use"),
            Command::new("player <name:word> jump"),
            Command::new("player <name:word> sprint"),
            Command::new("player <name:word> sneak"),
            Command::new("player <name:word> move forward"),
            Command::new("player <name:word> move backward"),
            Command::new("player <name:word> move left"),
            Command::new("player <name:word> move right"),
            Command::new("player <name:word> look <rot:rotation>"),
            Command::new("player <name:word> kill"),
            Command::new("player <name:word> disconnect"),
        ]);
    }

    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        let root = event.command.literals.first().map(String::as_str);
        if root == Some("carpet") {
            let mut s = self.state();
            if let (Some(CommandArgumentValue::String(rule)), Some(CommandArgumentValue::Boolean(val))) =
                (event.command.argument("rule"), event.command.argument("value"))
            {
                if set_rule_bool(&mut s.cfg, rule, *val) {
                    s.dirty = true;
                    let msg = format!("Carpet: {} set to {}.", rule, val);
                    drop(s);
                    let _ = host.commands().feedback(Text::literal(msg));
                } else {
                    drop(s);
                    let _ = host.mod_command_fail(Text::literal(format!("Unknown Carpet rule '{}'.", rule)));
                }
            } else {
                let msg = format!(
                    "Carpet rules: flippinCactus={}, accurateBlockPlacement={}, creativeNoClip={}, renewableSand={}, hopperCounters={}, bots={}",
                    s.cfg.flippin_cactus,
                    s.cfg.accurate_block_placement,
                    s.cfg.creative_no_clip,
                    s.cfg.renewable_sand,
                    s.cfg.hopper_counters,
                    s.bots.live.len()
                );
                drop(s);
                let _ = host.commands().feedback(Text::literal(msg));
            }
            return Flow::Cancel;
        }

        if root != Some("player") {
            return Flow::Continue;
        }

        let requester = match event.source {
            CommandSource::Player { player, .. } => Some(*player),
            _ => None,
        };
        let dim_id = match requester {
            Some(p) => p
                .dimension(host)
                .map(|id| id.to_string())
                .unwrap_or_else(|| "minecraft:overworld".to_string()),
            None => "minecraft:overworld".to_string(),
        };

        let sub = event.command.literals.get(1).map(String::as_str);
        if sub == Some("list") {
            let s = self.state();
            let msg = if s.bots.live.is_empty() {
                "Carpet: no active fake players.".to_string()
            } else {
                let names: Vec<&str> = s.bots.live.iter().map(|b| b.name.as_str()).collect();
                format!("Carpet fake players ({}): {}", names.len(), names.join(", "))
            };
            drop(s);
            let _ = host.commands().feedback(Text::literal(msg));
            return Flow::Cancel;
        }

        let Some(CommandArgumentValue::String(name)) = event.command.argument("name") else {
            let _ = host.mod_command_fail(Text::literal("Usage: /player <name> spawn|stop|move|jump|sprint|sneak|look|kill|disconnect"));
            return Flow::Cancel;
        };
        if !bots::valid_bot_name(name) {
            let _ = host.mod_command_fail(Text::literal("Player name must be 1-16 chars (letters, digits, _)."));
            return Flow::Cancel;
        }

        let mut s = self.state();
        let reply = match sub {
            Some("spawn") => {
                let pos = match event.command.argument("pos") {
                    Some(CommandArgumentValue::Vec3(v)) => *v,
                    _ => event.command.position,
                };
                let [yaw, pitch] = event.command.rotation;
                let old = s.bots.remove_entry(&name);
                drop(s);
                if let Some(prev) = old {
                    if let Some(h) = prev.handle {
                        let _ = h.remove_fake(host);
                    }
                    if let Some(body) = prev.body {
                        let _ = body.discard(host);
                    }
                }
                let Some(level) = host.level(&dim_id) else {
                    let _ = host.mod_command_fail(Text::literal(format!(
                        "Carpet: dimension '{}' is not loaded.",
                        dim_id
                    )));
                    return Flow::Cancel;
                };
                let uuid = bots::bot_uuid_from_name(&name);
                let handle = host.fake_player(level, uuid, &name);
                if let Some(h) = handle {
                    let _ = h.entity().teleport_to(host, pos, Some([yaw, pitch]));
                }
                // Horizon fake players are intentionally bodyless server handles ("has no body in the level"),
                // so spawn a synced visible companion entity so the bot appears immediately in-world.
                let body = spawn_visible_body(host, level, &name, pos, yaw, pitch);

                if handle.is_none() && body.is_none() {
                    let msg = "Carpet: spawn failed. Make sure the chunk is loaded and Open to LAN (or use a server).";
                    self.state().status_note = msg.to_string();
                    let _ = host.mod_command_fail(Text::literal(msg));
                    return Flow::Cancel;
                }

                let mut s = self.state();
                s.bots.live.push(bots::CarpetBot {
                    name: name.clone(),
                    uuid,
                    handle,
                    body,
                    needs_presence: handle.is_some(),
                    dim_id,
                    pos,
                    velocity: None,
                    forward: 0.0,
                    strafe: 0.0,
                    jump: false,
                    sprint: false,
                    sneak: false,
                    yaw,
                    pitch,
                });
                let active = s.bots.live.len();
                let feedback = match (handle.is_some(), body.is_some()) {
                    (true, true) => format!(
                        "Carpet: spawned '{}' at ({:.1}, {:.1}, {:.1}) [live fake_player + visible body, {} active].",
                        name, pos[0], pos[1], pos[2], active
                    ),
                    (true, false) => format!(
                        "Carpet: spawned headless '{}' at ({:.1}, {:.1}, {:.1}) [fake_player active; chunk blocked body entity].",
                        name, pos[0], pos[1], pos[2]
                    ),
                    (false, true) => format!(
                        "Carpet: placed visible body '{}' at ({:.1}, {:.1}, {:.1}). Open to LAN or use a server for full fake_player physics & chunk loading.",
                        name, pos[0], pos[1], pos[2]
                    ),
                    (false, false) => unreachable!(),
                };
                s.status_note = feedback.clone();
                drop(s);
                let _ = host.commands().feedback(Text::literal(feedback));
                return Flow::Cancel;
            }
            Some("stop") => {
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::Stop { name: name.clone() });
                format!("Carpet: stopped '{}'.", name)
            }
            Some("attack") | Some("use") => {
                format!("Carpet: '{}' {} queued (movement/presence active).", name, sub.unwrap_or("action"))
            }
            Some("jump") => {
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::ToggleFlag {
                    name: name.clone(),
                    flag: bots::CarpetFlag::Jump,
                });
                format!("Carpet: toggled jump for '{}'.", name)
            }
            Some("sprint") => {
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::ToggleFlag {
                    name: name.clone(),
                    flag: bots::CarpetFlag::Sprint,
                });
                format!("Carpet: toggled sprint for '{}'.", name)
            }
            Some("sneak") => {
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::ToggleFlag {
                    name: name.clone(),
                    flag: bots::CarpetFlag::Sneak,
                });
                format!("Carpet: toggled sneak for '{}'.", name)
            }
            Some("move") => {
                let dir = event.command.literals.get(2).map(String::as_str);
                let (fwd, strf) = match dir {
                    Some("forward") => (1.0, 0.0),
                    Some("backward") => (-1.0, 0.0),
                    Some("left") => (0.0, 1.0),
                    Some("right") => (0.0, -1.0),
                    _ => (0.0, 0.0),
                };
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::SetMove {
                    name: name.clone(),
                    forward: fwd,
                    strafe: strf,
                });
                format!("Carpet: '{}' moving {}.", name, dir.unwrap_or("stop"))
            }
            Some("look") => {
                let Some(CommandArgumentValue::Rotation(rot)) = event.command.argument("rot") else {
                    drop(s);
                    let _ = host.mod_command_fail(Text::literal("Usage: /player <name> look <yaw> <pitch>"));
                    return Flow::Cancel;
                };
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::Look {
                    name: name.clone(),
                    yaw: rot[0],
                    pitch: rot[1],
                });
                format!("Carpet: '{}' facing yaw={:.1}, pitch={:.1}.", name, rot[0], rot[1])
            }
            Some("kill") => {
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::Remove {
                    name: name.clone(),
                    kick: false,
                    requester,
                });
                format!("Carpet: removing '{}'.", name)
            }
            Some("disconnect") => {
                s.bots.pending_cmds.push_back(bots::CarpetBotCmd::Remove {
                    name: name.clone(),
                    kick: true,
                    requester,
                });
                format!("Carpet: disconnecting '{}'.", name)
            }
            _ => {
                drop(s);
                let _ = host.mod_command_fail(Text::literal("Unknown /player subcommand."));
                return Flow::Cancel;
            }
        };
        drop(s);
        let _ = host.commands().feedback(Text::literal(reply));
        Flow::Cancel
    }

    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut ServerTickEvent<'_>) {
        let (cmds, step_now) = {
            let mut s = self.state();
            let cmds: Vec<bots::CarpetBotCmd> = s.bots.pending_cmds.drain(..).collect();
            let step_now = s.bots.should_step_now();
            (cmds, step_now)
        };

        for cmd in cmds {
            match cmd {
                bots::CarpetBotCmd::Spawn {
                    name,
                    dim_id,
                    pos,
                    yaw,
                    pitch,
                    requester,
                } => {
                    let Some(level) = host.level(&dim_id) else {
                        let msg = format!("Carpet: dimension '{}' is not loaded.", dim_id);
                        if let Some(p) = requester {
                            let _ = p.tell(host, Text::literal(msg.clone()));
                        }
                        self.state().status_note = msg;
                        continue;
                    };
                    let uuid = bots::bot_uuid_from_name(&name);
                    let handle = host.fake_player(level, uuid, &name);
                    if let Some(h) = handle {
                        let _ = h.entity().teleport_to(host, pos, Some([yaw, pitch]));
                    }
                    let body = spawn_visible_body(host, level, &name, pos, yaw, pitch);
                    if handle.is_none() && body.is_none() {
                        let msg = "Carpet: Open to LAN or use a server to spawn live fake players.".to_string();
                        if let Some(p) = requester {
                            let _ = p.tell(host, Text::literal(msg.clone()));
                        }
                        self.state().status_note = msg;
                        continue;
                    }

                    let mut s = self.state();
                    let old = s.bots.remove_entry(&name);
                    s.bots.live.push(bots::CarpetBot {
                        name: name.clone(),
                        uuid,
                        handle,
                        body,
                        needs_presence: handle.is_some(),
                        dim_id,
                        pos,
                        velocity: None,
                        forward: 0.0,
                        strafe: 0.0,
                        jump: false,
                        sprint: false,
                        sneak: false,
                        yaw,
                        pitch,
                    });
                    s.status_note = format!("Spawned '{}' ({} active)", name, s.bots.live.len());
                    drop(s);
                    if let Some(prev) = old {
                        if let Some(h) = prev.handle {
                            let _ = h.remove_fake(host);
                        }
                        if let Some(b_ent) = prev.body {
                            let _ = b_ent.discard(host);
                        }
                    }
                    if let Some(p) = requester {
                        let _ = p.tell(
                            host,
                            Text::literal(format!("Carpet: '{}' spawned at ({:.1}, {:.1}, {:.1}).", name, pos[0], pos[1], pos[2])),
                        );
                    }
                }
                bots::CarpetBotCmd::Remove { name, kick, requester } => {
                    let removed = self.state().bots.remove_entry(&name);
                    if let Some(b) = removed {
                        if let Some(h) = b.handle {
                            if kick {
                                let _ = h.disconnect(host, Text::literal("Disconnected by Carpet"));
                            } else {
                                let _ = h.remove_fake(host);
                            }
                        }
                        if let Some(body) = b.body {
                            let _ = body.discard(host);
                        }
                        let msg = format!("Carpet: '{}' removed.", name);
                        self.state().status_note = msg.clone();
                        if let Some(p) = requester {
                            let _ = p.tell(host, Text::literal(msg));
                        }
                    } else if let Some(p) = requester {
                        let _ = p.tell(host, Text::literal(format!("Carpet: fake player '{}' not found.", name)));
                    }
                }
                bots::CarpetBotCmd::SetMove { name, forward, strafe } => {
                    if let Some(b) = self.state().bots.find_mut(&name) {
                        b.forward = forward;
                        b.strafe = strafe;
                    }
                }
                bots::CarpetBotCmd::ToggleFlag { name, flag } => {
                    if let Some(b) = self.state().bots.find_mut(&name) {
                        match flag {
                            bots::CarpetFlag::Jump => b.jump = !b.jump,
                            bots::CarpetFlag::Sprint => b.sprint = !b.sprint,
                            bots::CarpetFlag::Sneak => b.sneak = !b.sneak,
                        }
                    }
                }
                bots::CarpetBotCmd::Stop { name } => {
                    if let Some(b) = self.state().bots.find_mut(&name) {
                        b.forward = 0.0;
                        b.strafe = 0.0;
                        b.jump = false;
                        b.sprint = false;
                        b.sneak = false;
                    }
                }
                bots::CarpetBotCmd::Look { name, yaw, pitch } => {
                    if let Some(b) = self.state().bots.find_mut(&name) {
                        b.yaw = yaw;
                        b.pitch = pitch;
                    }
                }
            }
        }

        if !step_now {
            return;
        }

        let snapshots: Vec<(String, Option<mod_api::PlayerRef>, Option<EntityRef>, bool, mod_api::PlayerInput, [f64; 3])> = {
            let s = self.state();
            s.bots
                .live
                .iter()
                .map(|b| (b.name.clone(), b.handle, b.body, b.needs_presence, b.to_input(), b.pos))
                .collect()
        };

        let mut results = Vec::with_capacity(snapshots.len());
        for (name, handle, body, needs_presence, input, cur_pos) in snapshots {
            let mut presence_applied = false;
            let mut next_pos = cur_pos;
            let mut mv = None;
            if let Some(h) = handle {
                if needs_presence {
                    let mut presence = FakePlayerPresence::default();
                    presence.chunk_tickets = true;
                    presence.natural_spawning = true;
                    presence.despawn_protection = true;
                    presence.spawners = true;
                    presence_applied = h.set_fake_presence(host, presence).is_ok();
                }
                mv = h.apply_move(host, input);
                if let Some(sim) = &mv {
                    next_pos = sim.position;
                }
            } else if input.forward.abs() > 0.01 || input.strafe.abs() > 0.01 {
                let rad = (input.yaw as f64).to_radians();
                let speed = if input.sprint { 0.28 } else { 0.21 };
                let dx = (-rad.sin() * input.forward as f64 + rad.cos() * input.strafe as f64) * speed;
                let dz = (rad.cos() * input.forward as f64 + rad.sin() * input.strafe as f64) * speed;
                next_pos[0] += dx;
                next_pos[2] += dz;
            }
            if let Some(ent) = body {
                let _ = ent.teleport_to(host, next_pos, Some([input.yaw, input.pitch]));
            }
            results.push((name, presence_applied, mv, next_pos));
        }

        let mut s = self.state();
        for (name, presence_applied, mv, next_pos) in results {
            if let Some(b) = s.bots.find_mut(&name) {
                if presence_applied {
                    b.needs_presence = false;
                }
                b.pos = next_pos;
                if let Some(sim) = mv {
                    b.velocity = Some(sim.velocity);
                    b.sprint = sim.sprinting;
                }
            }
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let instance_dir = host.instance_dir().to_path_buf();
        let cfg_path = instance_dir.join("config").join("carpet.conf");
        let mut s = self.state();
        s.meter.record_tick();
        if !s.loaded {
            s.cfg.load(&cfg_path);
            s.new_menu_key = Some(s.cfg.menu_key.clone());
            s.loaded = true;
        }
        if s.dirty && s.dragging.is_none() {
            s.cfg.save(&cfg_path);
            s.dirty = false;
        }
        let rebind = s.new_menu_key.take();
        let close_now = s.pending_close;
        s.pending_close = false;
        drop(s);

        if close_now {
            host.mod_screen_close(ID);
        }
        if let Some(key) = rebind {
            host.set_keybind(ID, "carpet_menu", &key, 0);
        }
        if host.consume_click(ID, "carpet_menu") {
            host.mod_screen_open(ID);
        }
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let s = self.state();
        if !s.cfg.enabled || !s.cfg.show_hud_tps || host.mod_screen() == Some(ID) {
            return;
        }
        let label = format!(
            "TPS: {:.1} · MSPT: {:.1} · {} bots",
            s.meter.tps(s.cfg.target_tps),
            s.meter.avg_mspt(),
            s.bots.live.len()
        );
        drop(s);
        let tw = event.draw.text_width(&label) as f32;
        event.draw.blur_region([12.0, 96.0, tw + 20.0, 22.0], 6.0, Some(10.0));
        draw_rect(&mut *event.draw, [12.0, 96.0, tw + 20.0, 22.0], 6.0, 0xB810_1215);
        draw_outline(&mut *event.draw, [12.0, 96.0, tw + 20.0, 22.0], 6.0, ACCENT);
        event.draw.text(&label, [22.0, 103.0], TEAL, false);
    }

    fn screen_render_pre(&self, host: &dyn ClientHost, _: &mut ScreenRenderPreEvent<'_>) -> Flow {
        if host.mod_screen() == Some(ID) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent) {
        if host.mod_screen() != Some(ID) {
            return;
        }
        let [_, _, sw, sh] = event.screen.rect;
        let mouse = event.screen.mouse;
        let mut s = self.state();
        let hits = layout(sw, sh);

        if let Some(idx) = s.dragging {
            for &(rect, hit) in &hits {
                if matches!(hit, Hit::Slider(j) if j == idx) {
                    let t = ((mouse[0] - rect[0] - 4.0) / (rect[2] - 8.0)).clamp(0.0, 1.0) as f64;
                    if idx == 0 {
                        s.cfg.target_tps = (1.0 + t * 99.0).round();
                    } else {
                        s.cfg.grid_radius_chunks = (1.0 + t * 3.0).round();
                    }
                    s.dirty = true;
                }
            }
        }

        let [px, py, pw, ph] = panel_rect(sw, sh);
        event.draw.blur_region([px, py, pw, ph], 12.0, Some(18.0));
        draw_rect(&mut *event.draw, [px, py, pw, ph], 12.0, PANEL_BG);
        draw_outline(&mut *event.draw, [px, py, pw, ph], 12.0, ACCENT);
        event.draw.text("Fabric Carpet (Horizon)", [px + 18.0, py + 18.0], WHITE, false);
        event.draw.text(
            "Real /player <name> spawn & /carpet commands · MSPT/TPS · MIT",
            [px + 18.0, py + 34.0],
            MUTED,
            false,
        );
        draw_rect(&mut *event.draw, [px + 18.0, py + 52.0, pw - 36.0, 1.0], 0.0, BORDER);

        for (rect, hit) in hits {
            let [x, y, w, h] = rect;
            match hit {
                Hit::Close => {
                    draw_rect(&mut *event.draw, rect, 6.0, CARD_BG);
                    event.draw.text("X", [x + 8.0, y + 7.0], WHITE, false);
                }
                Hit::Toggle(k) => {
                    let on = toggle_value(&s.cfg, k);
                    let label = TOGGLES.iter().find(|t| t.0 == k).map(|t| t.1).unwrap_or(k);
                    draw_rect(&mut *event.draw, rect, 7.0, if on { ACCENT_DIM } else { CARD_BG });
                    draw_outline(&mut *event.draw, rect, 7.0, if on { ACCENT_HI } else { BORDER });
                    event.draw.text(label, [x + 10.0, y + 10.0], if on { WHITE } else { MUTED }, false);
                    draw_rect(&mut *event.draw, [x + w - 28.0, y + 10.0, 18.0, 10.0], 5.0, if on { TEAL } else { 0xFF33_3B45 });
                }
                Hit::Slider(i) => {
                    let (label, val, t) = if i == 0 {
                        ("Target Tick Rate", format!("{:.0} TPS", s.cfg.target_tps), (s.cfg.target_tps - 1.0) / 99.0)
                    } else {
                        ("Chunk Grid Radius", format!("{:.0} ch", s.cfg.grid_radius_chunks), (s.cfg.grid_radius_chunks - 1.0) / 3.0)
                    };
                    event.draw.text(label, [x + 2.0, y + 2.0], WHITE, false);
                    let vw = event.draw.text_width(&val) as f32;
                    event.draw.text(&val, [x + w - vw - 2.0, y + 2.0], TEAL, false);
                    draw_rect(&mut *event.draw, [x + 2.0, y + 20.0, w - 4.0, 6.0], 3.0, 0xFF23_2933);
                    draw_rect(&mut *event.draw, [x + 2.0, y + 20.0, (w - 4.0) * t.clamp(0.0, 1.0) as f32, 6.0], 3.0, ACCENT_HI);
                }
                Hit::ResetCounters => {
                    draw_rect(&mut *event.draw, rect, 7.0, ACCENT_HI);
                    let t = format!("Reset Counters ({})", s.counters.total_items());
                    let tw = event.draw.text_width(&t) as f32;
                    event.draw.text(&t, [x + (w - tw) * 0.5, y + 10.0], DARK, false);
                }
                Hit::RebindMenu => {
                    let t = if s.binding_menu {
                        "Press any key...".to_string()
                    } else {
                        format!("Open Key: {}", pretty_key(&s.cfg.menu_key))
                    };
                    draw_rect(&mut *event.draw, rect, 7.0, CARD_BG);
                    draw_outline(&mut *event.draw, rect, 7.0, if s.binding_menu { TEAL } else { BORDER });
                    let tw = event.draw.text_width(&t) as f32;
                    event.draw.text(&t, [x + (w - tw) * 0.5, y + 10.0], WHITE, false);
                }
            }
        }

        draw_rect(&mut *event.draw, [px + 18.0, py + ph - 52.0, pw - 36.0, 34.0], 7.0, 0x2200_0000);
        event.draw.text(&s.status_note, [px + 28.0, py + ph - 40.0], TEAL, false);
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent,
    ) -> Flow {
        if host.mod_screen() != Some(ID) || event.button != 0 {
            return Flow::Continue;
        }
        let [_, _, sw, sh] = event.screen.rect;
        let mouse = event.screen.mouse;
        let hits = layout(sw, sh);
        let mut close_now = false;
        {
            let mut s = self.state();
            for (rect, hit) in hits {
                if !inside(rect, mouse) {
                    continue;
                }
                match hit {
                    Hit::Close => close_now = true,
                    Hit::Toggle(k) => {
                        flip_toggle(&mut s.cfg, k);
                        s.dirty = true;
                    }
                    Hit::Slider(i) => s.dragging = Some(i),
                    Hit::ResetCounters => {
                        s.counters.reset();
                        s.status_note = "Reset all hopper counters to 0.".to_string();
                    }
                    Hit::RebindMenu => s.binding_menu = !s.binding_menu,
                }
                event.cancelled = true;
                break;
            }
        }
        if close_now {
            let mut s = self.state();
            s.dragging = None;
            s.binding_menu = false;
            s.pending_close = true;
        }
        Flow::Continue
    }

    fn screen_mouse_button_released_pre(
        &self,
        _: &dyn ClientHost,
        _: &mut ScreenMouseButtonReleasedPreEvent,
    ) -> Flow {
        self.state().dragging = None;
        Flow::Continue
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent,
    ) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let mut close_now = false;
        {
            let mut s = self.state();
            if s.binding_menu {
                s.binding_menu = false;
                if event.key != "key.keyboard.escape" {
                    s.cfg.menu_key = event.key.to_string();
                    s.new_menu_key = Some(s.cfg.menu_key.clone());
                    s.dirty = true;
                }
                event.cancelled = true;
                return Flow::Continue;
            }
            if event.key == "key.keyboard.escape" || event.key == s.cfg.menu_key {
                close_now = true;
                event.cancelled = true;
            }
        }
        if close_now {
            self.state().pending_close = true;
        }
        Flow::Continue
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let s = self.state();
        if !s.cfg.enabled || !s.cfg.debug_chunk_grid {
            return;
        }
        let Some(player) = host.local_player() else {
            return;
        };
        let Some(feet) = player.entity().position(host) else {
            return;
        };
        let rad = s.cfg.grid_radius_chunks.round() as i32;
        let cx = (feet[0] / 16.0).floor() as i32;
        let cz = (feet[2] / 16.0).floor() as i32;
        let y = (feet[1] - 0.02).floor() + 0.05;
        let d = WorldDepth::Tested;
        let mut lines = Vec::new();
        for dx in -rad..=rad {
            for dz in -rad..=rad {
                let x0 = ((cx + dx) * 16) as f64;
                let z0 = ((cz + dz) * 16) as f64;
                let x1 = x0 + 16.0;
                let z1 = z0 + 16.0;
                let color = if dx == 0 && dz == 0 { TEAL } else { ACCENT };
                lines.push(WorldLine::new([x0, y, z0], [x1, y, z0], color, 1.5, d));
                lines.push(WorldLine::new([x1, y, z0], [x1, y, z1], color, 1.5, d));
                lines.push(WorldLine::new([x1, y, z1], [x0, y, z1], color, 1.5, d));
                lines.push(WorldLine::new([x0, y, z1], [x0, y, z0], color, 1.5, d));
            }
        }
        let usage = event.draw.usage();
        lines.truncate(usage.line_capacity.saturating_sub(usage.lines) as usize);
        if !lines.is_empty() {
            let _ = event.draw.lines(&lines);
        }
    }
}

fn spawn_visible_body(
    host: &mut dyn ServerHost,
    level: mod_api::LevelRef,
    name: &str,
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
) -> Option<EntityRef> {
    // Horizon's `fake_player` is intentionally bodyless ("has no body in the level").
    // Try `armor_stand` first, falling back to passive/humanoid mobs if `level_spawn_mob` only accepts `Mob`.
    let candidates = [
        "minecraft:armor_stand",
        "minecraft:villager",
        "minecraft:wandering_trader",
    ];
    for kind in candidates {
        if let Some(ent) = level.spawn_mob(host, kind, pos, SpawnReason::Command) {
            let _ = ent.set_custom_name(host, Some(Text::literal(name)));
            let _ = ent.set_custom_name_visible(host, true);
            let _ = ent.set_invulnerable(host, true);
            let _ = ent.set_silent(host, true);
            let _ = ent.set_no_gravity(host, true);
            let _ = ent.teleport_to(host, pos, Some([yaw, pitch]));
            return Some(ent);
        }
    }
    None
}
