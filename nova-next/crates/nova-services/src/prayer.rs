//! The Agpeya hours service: today and tomorrow's seven fixed hours (nova-prayer HOURS),
//! saved to prayer-cache.json (the file name stays: the desktop widgets read it) and sent to
//! the island as "prayer" (the channel name stays too). Written at start and just after local
//! midnight; the times themselves never change and need no location.
use std::sync::{Arc, Mutex};

use nova_prayer::{agpeya_day, day_in, next_day};
use serde_json::{json, Value};

use crate::ctx::{now_ms, Ctx, Wake};

pub struct Prayer {
    ctx: Ctx,
    data: Mutex<Value>,
    wake: Wake,
}

impl Prayer {
    pub fn new(ctx: Ctx) -> Arc<Prayer> {
        // a cache from the prayer-times days has no Agpeya hours in it: not shown even briefly
        let data = ctx.store().load("prayer-cache.json").filter(|v| v["today"]["times"]["prime"].is_string()).unwrap_or(Value::Null);
        Arc::new(Prayer { ctx, data: Mutex::new(data), wake: Wake::new() })
    }

    pub fn start(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || loop {
            let wait = me.run();
            me.wake.sleep(wait);
        });
    }

    pub fn snapshot(&self) -> Value {
        self.data.lock().unwrap().clone()
    }

    /// Write the schedule again now (kept for the wake-up path).
    pub fn refresh(&self) {
        self.wake.wake();
    }

    /// After sleep: the date may have rolled over while the PC slept.
    pub fn retry(&self) {
        self.wake.wake();
    }

    /// One write; returns ms until just after the next local midnight.
    fn run(&self) -> u64 {
        let zone = nova_prayer::icu::default_zone();
        let Some(today) = day_in(&zone, now_ms()) else {
            return 5 * 60 * 1000;
        };
        let data = json!({ "today": agpeya_day(today), "tomorrow": agpeya_day(next_day(today)) });
        let _ = self.ctx.store().save("prayer-cache.json", &data);
        *self.data.lock().unwrap() = data.clone();
        self.ctx.send("prayer", data);
        let f = nova_prayer::wall(&zone, now_ms()).map(|f| (f.hour * 3600 + f.minute * 60 + f.second) as u64).unwrap_or(0);
        (24 * 3600 + 60 - f.min(24 * 3600)) * 1000
    }
}
