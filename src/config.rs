use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct CarpetConfig {
    pub enabled: bool,
    pub creative_no_clip: bool,
    pub flippin_cactus: bool,
    pub renewable_sand: bool,
    pub xp_no_cooldown: bool,
    pub accurate_block_placement: bool,
    pub stackable_shulker_boxes: bool,
    pub hopper_counters: bool,
    pub debug_chunk_grid: bool,
    pub show_hud_tps: bool,
    pub target_tps: f64,
    pub grid_radius_chunks: f64,
    pub menu_key: String,
}

impl Default for CarpetConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            creative_no_clip: false,
            flippin_cactus: true,
            renewable_sand: false,
            xp_no_cooldown: false,
            accurate_block_placement: true,
            stackable_shulker_boxes: false,
            hopper_counters: true,
            debug_chunk_grid: false,
            show_hud_tps: true,
            target_tps: 20.0,
            grid_radius_chunks: 1.0,
            menu_key: "key.keyboard.f10".to_string(),
        }
    }
}

impl CarpetConfig {
    pub fn load(&mut self, path: &Path) {
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once(' ') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "enabled" => self.enabled = parse_bool(val, self.enabled),
                "creativeNoClip" => self.creative_no_clip = parse_bool(val, self.creative_no_clip),
                "flippinCactus" => self.flippin_cactus = parse_bool(val, self.flippin_cactus),
                "renewableSand" => self.renewable_sand = parse_bool(val, self.renewable_sand),
                "xpNoCooldown" => self.xp_no_cooldown = parse_bool(val, self.xp_no_cooldown),
                "accurateBlockPlacement" => {
                    self.accurate_block_placement = parse_bool(val, self.accurate_block_placement);
                }
                "stackableShulkerBoxes" => {
                    self.stackable_shulker_boxes = parse_bool(val, self.stackable_shulker_boxes);
                }
                "hopperCounters" => self.hopper_counters = parse_bool(val, self.hopper_counters),
                "debugChunkGrid" => self.debug_chunk_grid = parse_bool(val, self.debug_chunk_grid),
                "showHudTps" => self.show_hud_tps = parse_bool(val, self.show_hud_tps),
                "tickRate" => {
                    if let Ok(n) = val.parse::<f64>() {
                        self.target_tps = n.clamp(1.0, 100.0);
                    }
                }
                "gridRadiusChunks" => {
                    if let Ok(n) = val.parse::<f64>() {
                        self.grid_radius_chunks = n.clamp(1.0, 4.0);
                    }
                }
                "menuKey" => {
                    if !val.is_empty() {
                        self.menu_key = val.to_string();
                    }
                }
                _ => {}
            }
        }
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // Uses classic Carpet space-separated carpet.conf format
        let body = format!(
            "# Fabric Carpet (Horizon) config\n\
             enabled {}\n\
             creativeNoClip {}\n\
             flippinCactus {}\n\
             renewableSand {}\n\
             xpNoCooldown {}\n\
             accurateBlockPlacement {}\n\
             stackableShulkerBoxes {}\n\
             hopperCounters {}\n\
             debugChunkGrid {}\n\
             showHudTps {}\n\
             tickRate {:.1}\n\
             gridRadiusChunks {:.0}\n\
             menuKey {}\n",
            self.enabled,
            self.creative_no_clip,
            self.flippin_cactus,
            self.renewable_sand,
            self.xp_no_cooldown,
            self.accurate_block_placement,
            self.stackable_shulker_boxes,
            self.hopper_counters,
            self.debug_chunk_grid,
            self.show_hud_tps,
            self.target_tps,
            self.grid_radius_chunks,
            self.menu_key,
        );
        let _ = fs::write(path, body);
    }
}

fn parse_bool(s: &str, fallback: bool) -> bool {
    match s.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => fallback,
    }
}
