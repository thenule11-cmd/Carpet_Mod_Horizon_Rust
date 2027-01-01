use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

#[derive(Debug)]
pub struct TickMeter {
    samples_ms: VecDeque<f64>,
    last_tick: Option<Instant>,
}

impl Default for TickMeter {
    fn default() -> Self {
        Self {
            samples_ms: VecDeque::with_capacity(100),
            last_tick: None,
        }
    }
}

impl TickMeter {
    pub fn record_tick(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_tick {
            let ms = now.duration_since(prev).as_secs_f64() * 1000.0;
            if self.samples_ms.len() >= 100 {
                self.samples_ms.pop_front();
            }
            self.samples_ms.push_back(ms.clamp(0.1, 500.0));
        }
        self.last_tick = Some(now);
    }

    pub fn avg_mspt(&self) -> f64 {
        if self.samples_ms.is_empty() {
            return 50.0;
        }
        self.samples_ms.iter().sum::<f64>() / self.samples_ms.len() as f64
    }

    pub fn tps(&self, target_tps: f64) -> f64 {
        let mspt = self.avg_mspt().max(0.1);
        (1000.0 / mspt).min(target_tps.max(1.0))
    }
}

#[derive(Clone, Debug)]
pub struct CounterChannel {
    pub total_items: u64,
    pub started_at: Instant,
}

#[derive(Default, Debug)]
pub struct HopperCounters {
    pub channels: BTreeMap<String, CounterChannel>,
}

impl HopperCounters {
    pub fn add(&mut self, color: &str, count: u64) {
        let entry = self
            .channels
            .entry(color.to_string())
            .or_insert_with(|| CounterChannel {
                total_items: 0,
                started_at: Instant::now(),
            });
        entry.total_items = entry.total_items.saturating_add(count);
    }

    pub fn reset(&mut self) {
        self.channels.clear();
    }

    pub fn total_items(&self) -> u64 {
        self.channels.values().map(|c| c.total_items).sum()
    }
}
