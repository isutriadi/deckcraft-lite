//! The parts of a shape that show while it comes or goes in patterns: blinds, squares, a wheel.
use deckcraft_model::{AnimClass, Animation};

const BLINDS: i32 = 6;
const BARS: i32 = 48;
/// Pixels to a side of a grain that dissolves.
const GRAIN: i32 = 5;
const STAIRS: i32 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Blinds { across: bool },
    Checks { across: bool },
    Bars { across: bool },
    Grains,
    Stairs { left: bool, up: bool },
    Wheel { spokes: f32 },
    Box,
    Circle,
    Diamond,
    Plus,
    Halves { across: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mask {
    kind: Kind,
    /// How much shows, from 0 to 1.
    part: f32,
    /// From the edges to the middle.
    inwards: bool,
}

/// The mask of an animation that has come so far (0 to 1), if it is one of these.
pub(crate) fn mask(a: &Animation, progress: f64) -> Option<Mask> {
    let part = match a.class {
        AnimClass::Entrance => progress,
        AnimClass::Exit => 1.0 - progress,
        _ => return None,
    } as f32;
    let option = a.option.as_str();
    let effect = a.effect.strip_suffix("Out").unwrap_or(&a.effect);
    let across = option != "vert" && option != "down";
    let kind = match effect {
        "blinds" => Kind::Blinds { across },
        "checkerboard" => Kind::Checks { across },
        "randomBars" => Kind::Bars { across },
        "dissolve" => Kind::Grains,
        "strips" => Kind::Stairs { left: !option.starts_with('r'), up: !option.ends_with('d') },
        "wheel" => Kind::Wheel { spokes: option.parse::<f32>().unwrap_or(1.0).clamp(1.0, 32.0) },
        "split" => Kind::Halves { across: option.starts_with("horz") },
        "box" => Kind::Box,
        "circle" => Kind::Circle,
        "diamond" => Kind::Diamond,
        "shape" if option.starts_with("box") => Kind::Box,
        "shape" if option.starts_with("diamond") => Kind::Diamond,
        "shape" if option.starts_with("plus") => Kind::Plus,
        "shape" => Kind::Circle,
        _ => return None,
    };
    let middle = matches!(kind, Kind::Box | Kind::Circle | Kind::Diamond | Kind::Plus | Kind::Halves { .. });
    Some(Mask { kind, part, inwards: middle && !option.to_ascii_lowercase().ends_with("out") })
}

/// A number from 0 to 1 that looks random and stays the same.
fn chance(n: i32) -> f32 {
    let mut n = (n as u32).wrapping_mul(0x9e37_79b9);
    n ^= n >> 15;
    n = n.wrapping_mul(0x85eb_ca6b);
    n ^= n >> 13;
    (n >> 16) as f32 / 65536.0
}

/// Around the clock from the top, 0 to 1, without the cost of a real angle.
fn around(x: f32, y: f32) -> f32 {
    let sum = (x.abs() + y.abs()).max(1e-6);
    let side = if x >= 0.0 { 1.0 + y / sum } else { 3.0 - y / sum };
    side / 4.0
}

impl Mask {
    /// Whether a pixel at `(x, y)` of a box of size `(w, h)` shows.
    pub fn shows(&self, (x, y): (i32, i32), (w, h): (i32, i32)) -> bool {
        let part = if self.inwards { 1.0 - self.part } else { self.part };
        // Nothing and all of it, to the last pixel.
        if part <= 0.0 || part >= 1.0 {
            return (part >= 1.0) != self.inwards;
        }
        let (u, v) = (x as f32 / w.max(1) as f32, y as f32 / h.max(1) as f32);
        // From the middle, 0 to 1 at the edges.
        let (mx, my) = ((u * 2.0 - 1.0).abs(), (v * 2.0 - 1.0).abs());
        let cell = |at: f32, n: i32| (at * n as f32) as i32;
        let shows = match self.kind {
            Kind::Blinds { across } => (if across { v } else { u } * BLINDS as f32).fract() < part,
            Kind::Checks { across } => {
                let (along, row) = if across { (u, cell(v, 8)) } else { (v, cell(u, 8)) };
                (along * 4.0 + (row & 1) as f32 * 0.5).fract() < part
            }
            Kind::Bars { across } => chance(cell(if across { v } else { u }, BARS)) < part,
            Kind::Grains => chance((y / GRAIN) * 4099 + x / GRAIN) < part,
            Kind::Stairs { left, up } => {
                let (x, y) = (if left { 1.0 - u } else { u }, if up { 1.0 - v } else { v });
                ((cell(x, STAIRS) + cell(y, STAIRS)) as f32) < part * (2 * STAIRS) as f32
            }
            Kind::Wheel { spokes } => (around(u * 2.0 - 1.0, v * 2.0 - 1.0) * spokes).fract() < part,
            Kind::Box => mx.max(my) < part,
            Kind::Circle => mx * mx + my * my < 2.0 * part * part,
            Kind::Diamond => mx + my < 2.0 * part,
            Kind::Plus => mx.min(my) < part,
            Kind::Halves { across } => (if across { my } else { mx }) < part,
        };
        shows != self.inwards
    }
}

#[cfg(test)]
mod tests {
    use super::mask;
    use deckcraft_model::anim::ANIMATIONS;
    use deckcraft_model::{AnimClass, Animation};

    #[test]
    fn patterns_go_from_nothing_to_all_without_going_back() {
        let size = (97, 61);
        let count = |a: &Animation, p: f64| {
            let m = mask(a, p)?;
            Some((0..size.0 * size.1).filter(|i| m.shows((i % size.0, i / size.0), size)).count())
        };
        let mut found = 0;
        for (effect, _, class, _, _, options) in ANIMATIONS.iter().filter(|a| matches!(a.2, AnimClass::Entrance | AnimClass::Exit)) {
            for option in options.iter().chain(&[""]) {
                let a = Animation { class: *class, effect: (*effect).into(), option: (*option).into(), ..Default::default() };
                let mut shown: Vec<_> = [0.0, 0.2, 0.5, 0.8, 1.0].iter().filter_map(|p| count(&a, *p)).collect();
                if shown.is_empty() {
                    continue;
                }
                if *class == AnimClass::Exit {
                    shown.reverse();
                }
                found += 1;
                let all = (size.0 * size.1) as usize;
                assert!(shown.is_sorted() && shown[0] < all / 50 && shown[2] > shown[1] && shown[4] == all, "{effect} {option}: {shown:?} of {all}");
            }
        }
        assert!(found > 0);
    }
}
