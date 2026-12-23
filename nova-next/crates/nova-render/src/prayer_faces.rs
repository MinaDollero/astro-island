//! The Agpeya widget: the seven hours in a row (2). (The file keeps its old name; the sun's
//! path face that lived here went with the prayer-time calculation it read.)
use serde_json::Value;
use windows::{core::{Interface, Result}, Win32::Graphics::Direct2D::ID2D1Brush};

use crate::{
    clock::{schedule, show, show_short, time_left_ar, Now},
    paint::*,
    widget::{Ctx, Face},
};

pub type Cache = Box<dyn Fn() -> Value>;

fn waiting(p: &P, w: f32, h: f32) -> Result<()> {
    p.text("صلوات الأجبية تُحمَّل", ui(13.0, 400), rect(0.0, 0.0, w, h), Align::Center, &p.solid(white(0.7))?.cast::<ID2D1Brush>()?)
}

/// 2: the next Agpeya hour and the time left, a bar through the day's hours, the seven times.
pub struct PrayerRow {
    cache: Cache,
}
impl PrayerRow {
    pub fn new(cache: Cache) -> PrayerRow {
        PrayerRow { cache }
    }
}

impl Face for PrayerRow {
    fn size(&self) -> (f32, f32) {
        (370.0, 176.0)
    }
    fn id(&self) -> &str {
        "prayers"
    }
    fn tick(&self) -> u32 {
        15_000
    }
    fn draw(&mut self, ctx: &Ctx) -> Result<()> {
        let p = P::new(ctx);
        let (w, h) = self.size();
        p.card(w, h)?;
        let c = (self.cache)();
        let now = Now::get();
        let Some(s) = schedule(&c, &now) else { return waiting(&p, w, h) };
        let (l, r) = (18.0, w - 18.0);
        let full: ID2D1Brush = p.solid(white(1.0))?.cast()?;
        let soft: ID2D1Brush = p.solid(white(0.62))?.cast()?;

        // the next hour, and the time left beside it
        let next = &s.list[s.next];
        let f_name = ruqaa(26.0);
        let nw = p.measure(&next.name, f_name)?;
        p.text(&next.name, f_name, rect(l, 12.0, r, 52.0), Align::Right, &full)?;
        p.text(&time_left_ar(s.left), ui(12.0, 400), rect(l, 18.0, r - nw - 10.0, 50.0), Align::Right, &soft)?;

        // the bar: how far the day is from Prime to Midnight
        let first = s.list[0].min as f32;
        let last = s.list[s.list.len() - 1].min as f32;
        let share = if s.tomorrow { 0.0 } else { ((now.minutes() as f32 - first) / (last - first).max(1.0)).clamp(0.0, 1.0) };
        let (by, bw) = (66.0, r - l);
        p.fill_round(rect(l, by, r, by + 4.0), 2.0, &p.solid(white(0.12))?.cast()?);
        if share > 0.0 {
            let x = r - bw * share;
            p.fill_round(rect(x, by, r, by + 4.0), 2.0, &p.linear((r, 0.0), (l, 0.0), c3(BLUE, 1.0), c3(VIOLET, 1.0))?.cast()?);
        }
        p.fill_circle(r - bw * share, by + 2.0, 6.0, &full);

        // the seven hours, Prime on the right; the next one in a violet box
        let n = s.list.len() as f32;
        let gap = 5.0;
        let cw = (bw - gap * (n - 1.0)) / n;
        for (i, pr) in s.list.iter().enumerate() {
            let x1 = r - i as f32 * (cw + gap);
            let x0 = x1 - cw;
            let on = i == s.next;
            if on {
                let bx = rect(x0, 86.0, x1, 140.0);
                p.fill_round(bx, 12.0, &p.solid(rgba(143, 123, 255, 0.28))?.cast()?);
                p.stroke_round(rect(x0 + 0.5, 86.5, x1 - 0.5, 139.5), 12.0, &p.solid(rgba(178, 107, 255, 0.5))?.cast()?, 1.0);
            }
            let b = if on { &full } else { &soft };
            p.text(&pr.name, ui(11.0, 400), rect(x0, 92.0, x1, 110.0), Align::Center, b)?;
            // the time as set; without ص / م when the box is too narrow for it
            let at = show(&pr.at);
            let at = if p.measure(&at, ui(13.0, 600))? > cw - 4.0 { show_short(&pr.at) } else { at };
            p.text(&at, ui(13.0, 600), rect(x0, 110.0, x1, 132.0), Align::Center, b)?;
        }
        Ok(())
    }
}
