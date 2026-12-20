//! What happens to the film when, from the exposure (0) to the finished picture (1). Shares of the timeline are screen space, not time.

use silverfox_core::tables::Tables;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Expose,
    Develop,
    First,
    Second,
    Bleach,
    Fix,
    Film,
    Print,
    Slide,
}

/// Stages with their first place and length on the timeline.
pub fn stages(slide: bool, dyed: bool) -> Vec<(Stage, f32, f32)> {
    use Stage::*;
    let list: &[(Stage, f32)] = if slide {
        &[(Expose, 0.09), (First, 0.31), (Second, 0.23), (Bleach, 0.10), (Fix, 0.10), (Slide, 0.17)]
    } else if dyed {
        &[(Expose, 0.09), (Develop, 0.41), (Bleach, 0.09), (Fix, 0.09), (Film, 0.10), (Print, 0.22)]
    } else {
        &[(Expose, 0.09), (Develop, 0.49), (Fix, 0.10), (Film, 0.10), (Print, 0.22)]
    };
    let mut from = 0.0;
    list.iter()
        .map(|(s, w)| {
            from += w;
            (*s, from - w, *w)
        })
        .collect()
}

pub fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Silver of a crystal after a share of its life.
pub fn grown(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(2)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub stage: Stage,
    pub exposed: f32,
    /// Shares of the first and second development.
    pub run: f32,
    pub second: f32,
    /// The crystals' clock.
    pub clock: f32,
    pub bleached: f32,
    pub fixed: f32,
    pub flash: f32,
    /// 0 slide, 1 scan, 2 print.
    pub kind: u32,
    /// How far the last stage covers the film, and the parts of it: the bar of a scanner, the colours it balances, and the paper's dye.
    pub done: f32,
    pub sweep: f32,
    pub tune: f32,
    pub paper: f32,
}

pub fn moment(t: f32, f: &Tables) -> Moment {
    let kind = if f.slide { 0 } else if f.scan { 1 } else { 2 };
    let all = stages(f.slide, f.dyed);
    let t = if f.watchable { t.clamp(0.0, 1.0) } else { 1.0 };
    let now = all.iter().rposition(|s| t >= s.1 - 1e-6).unwrap_or(0);
    let part = ((t - all[now].1) / all[now].2).clamp(0.0, 1.0);
    let share = |s: Stage| match all.iter().position(|x| x.0 == s) {
        Some(i) if i == now => part,
        Some(i) if i < now => 1.0,
        _ => 0.0,
    };
    let run = share(Stage::Develop).max(share(Stage::First));
    let p = share(Stage::Print).max(share(Stage::Slide));
    let (done, sweep, tune, paper) = match kind {
        0 => (ease(0.0, 0.8, p), 1.0, 1.0, 1.0),
        1 => (if p > 0.0 { 1.0 } else { 0.0 }, (p / 0.58).min(1.0), ease(0.6, 0.94, p), 1.0),
        _ => (ease(0.0, 0.16, p), 1.0, 1.0, grown((p - 0.2) / 0.74)),
    };
    let flash = if all[now].0 == Stage::Expose { (std::f32::consts::PI * ((part - 0.12) / 0.76).clamp(0.0, 1.0)).sin().powi(2) } else { 0.0 };
    Moment {
        stage: all[now].0,
        exposed: share(Stage::Expose),
        run,
        second: share(Stage::Second),
        clock: (run * (f.end + f.lag) - f.lag).max(0.0),
        bleached: share(Stage::Bleach),
        fixed: share(Stage::Fix),
        flash,
        kind,
        done,
        sweep,
        tune,
        paper,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_fill_the_timeline() {
        for (slide, dyed) in [(true, true), (false, true), (false, false)] {
            let s = stages(slide, dyed);
            let (_, from, len) = s[s.len() - 1];
            assert!((from + len - 1.0).abs() < 1e-5);
            assert!(s.windows(2).all(|w| (w[0].1 + w[0].2 - w[1].1).abs() < 1e-5));
        }
    }
}
