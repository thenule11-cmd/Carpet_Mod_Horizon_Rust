use mod_api::{
    self, ClientHost, ClientTickPostEvent, DrawContext, Flow, GuiVertex, Hooks, KeyRegistration,
    Registrar, RegistrationContext, RenderGuiPostEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseButtonReleasedPreEvent, ScreenRenderPostEvent,
    ScreenRenderPreEvent, SubmitCustomGeometryEvent, WorldDepth, WorldLine,
};
use std::f32::consts::FRAC_PI_2;
use std::sync::{Mutex, MutexGuard};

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
            loaded: false,
            dirty: false,
            pending_close: false,
            binding_menu: false,
            new_menu_key: None,
            dragging: None,
            status_note: "Rules persist to config/carpet.conf (server rules await SDK hooks).".to_string(),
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
            "TPS: {:.1} · MSPT: {:.1}",
            s.meter.tps(s.cfg.target_tps),
            s.meter.avg_mspt()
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
            "Technical Rules · Live MSPT/TPS · Chunk Grid · MIT",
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
