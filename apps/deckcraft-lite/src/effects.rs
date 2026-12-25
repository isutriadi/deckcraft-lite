//! Slide transitions made of copies the X server can do by itself: no blending, no turning in
//! space. Those of the file that need more play as the nearest one of these, and stay in the file.
use crate::canvas::R;
use crate::xwin::Part;

/// Progress goes from 0 to this.
pub(crate) const WHOLE: i32 = 1000;
const STRIPS: i32 = 8;
const BARS: i32 = 48;
const GRID: (i32, i32) = (32, 24);

/// Where things move to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Way {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    Cut,
    Wipe(Way),
    Push(Way),
    Cover(Way),
    Uncover(Way),
    /// Two halves, side by side or one above the other, that open from the middle or close to it.
    Split {
        across: bool,
        open: bool,
    },
    Blinds {
        down: bool,
    },
    Checker,
    Comb {
        down: bool,
    },
    Bars {
        down: bool,
        order: Vec<i32>,
    },
    Dissolve(Vec<i32>),
    Box {
        open: bool,
    },
}

fn shuffled(n: i32) -> Vec<i32> {
    let mut all: Vec<i32> = (0..n).collect();
    let mut seed = 0x2545_f491_u32;
    for i in (1..all.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        all.swap(i, seed as usize % (i + 1));
    }
    all
}

/// The effect for a transition of the file. `turn` picks one where the file wants any.
pub(crate) fn effect(kind: &str, option: &str, turn: usize) -> Effect {
    let way = match option.chars().next() {
        Some('r') => Way::Right,
        Some('u') => Way::Up,
        Some('d') => Way::Down,
        _ => Way::Left,
    };
    let down = option == "horz";
    match kind {
        "none" | "cut" => Effect::Cut,
        "wipe" | "clock" => Effect::Wipe(if option.is_empty() || kind == "clock" { Way::Right } else { way }),
        "push" | "cube" | "gallery" | "conveyor" | "pan" | "rotate" | "orbit" | "box" | "ferris" => Effect::Push(way),
        "cover" => Effect::Cover(way),
        "uncover" | "peelOff" | "pageCurlDouble" | "airplane" | "origami" | "fallOver" | "drape" | "wind" | "reveal" => Effect::Uncover(way),
        "split" => Effect::Split { across: !option.starts_with("horz"), open: !option.ends_with("In") },
        "doors" | "curtains" | "prestige" | "window" | "switch" | "flip" => Effect::Split { across: !down, open: true },
        "blinds" => Effect::Blinds { down },
        "checker" => Effect::Checker,
        "comb" => Effect::Comb { down },
        "randomBar" => Effect::Bars { down, order: shuffled(BARS) },
        "zoom" | "shape" | "flythrough" => Effect::Box { open: !option.starts_with("in") || kind != "shape" },
        "random" => {
            const ANY: [(&str, &str); 8] = [
                ("wipe", "r"),
                ("push", "l"),
                ("cover", "u"),
                ("split", "vertOut"),
                ("blinds", "horz"),
                ("checker", ""),
                ("uncover", "l"),
                ("dissolve", ""),
            ];
            let (kind, option) = ANY[turn % ANY.len()];
            effect(kind, option, 0)
        }
        _ => Effect::Dissolve(shuffled(GRID.0 * GRID.1)),
    }
}

/// The band that comes in between two moments, from the side the movement starts at.
fn band(way: Way, r: R, (a, b): (i32, i32)) -> R {
    let at = |size: i32| (size * a / WHOLE, size * b / WHOLE);
    let ((x0, x1), (y0, y1)) = (at(r.w), at(r.h));
    match way {
        Way::Left => R::new(r.right() - x1, r.y, x1 - x0, r.h),
        Way::Right => R::new(r.x + x0, r.y, x1 - x0, r.h),
        Way::Up => R::new(r.x, r.bottom() - y1, r.w, y1 - y0),
        Way::Down => R::new(r.x, r.y + y0, r.w, y1 - y0),
    }
}

/// The new picture where it belongs.
fn new(r: R) -> Part {
    Part { next: true, from: (r.x, r.y), to: (r.x, r.y), w: r.w, h: r.h }
}

/// A picture that moves within `r` and has come or gone `at` of the way.
fn moving(way: Way, r: R, at: i32, next: bool) -> Part {
    let (dx, dy) = (r.w * at / WHOLE, r.h * at / WHOLE);
    // The new one shows its leading part at the far side, the old one its trailing part at the near side.
    let (w, h) = match (way, next) {
        (Way::Left | Way::Right, true) => (dx, r.h),
        (Way::Left | Way::Right, false) => (r.w - dx, r.h),
        (_, true) => (r.w, dy),
        (_, false) => (r.w, r.h - dy),
    };
    let ends = ((r.x, r.y), (r.right() - w, r.bottom() - h));
    let far = matches!(way, Way::Left | Way::Up);
    let (from, to) = if far == next { (ends.0, ends.1) } else { (ends.1, ends.0) };
    Part { next, from, to, w, h }
}

/// Part `i` of `n` of a rectangle's width or height.
fn slice(r: R, i: i32, n: i32, down: bool) -> R {
    if down {
        let (a, b) = (r.h * i / n, r.h * (i + 1) / n);
        R::new(r.x, r.y + a, r.w, b - a)
    } else {
        let (a, b) = (r.w * i / n, r.w * (i + 1) / n);
        R::new(r.x + a, r.y, b - a, r.h)
    }
}

/// The items of an order that come between two moments.
fn between(order: &[i32], (a, b): (i32, i32)) -> &[i32] {
    let at = |t: i32| (order.len() as i32 * t / WHOLE) as usize;
    order.get(at(a)..at(b)).unwrap_or_default()
}

/// What to copy to go from one moment to a later one.
pub(crate) fn parts(effect: &Effect, (w, h): (i32, i32), t: (i32, i32)) -> Vec<Part> {
    let all = R::new(0, 0, w, h);
    match effect {
        Effect::Cut => vec![new(all)],
        Effect::Wipe(way) => vec![new(band(*way, all, t))],
        Effect::Push(way) => vec![moving(*way, all, t.1, false), moving(*way, all, t.1, true)],
        Effect::Cover(way) => vec![moving(*way, all, t.1, true)],
        Effect::Uncover(way) => vec![moving(*way, all, t.1, false), new(band(*way, all, t))],
        Effect::Split { across, open } => {
            let ways = if *across { [Way::Left, Way::Right] } else { [Way::Up, Way::Down] };
            let halves = [slice(all, 0, 2, !across), slice(all, 1, 2, !across)];
            let ways = if *open { ways } else { [ways[1], ways[0]] };
            halves.iter().zip(ways).map(|(r, way)| new(band(way, *r, t))).collect()
        }
        Effect::Blinds { down } => {
            let way = if *down { Way::Down } else { Way::Right };
            (0..STRIPS).map(|i| new(band(way, slice(all, i, STRIPS, *down), t))).collect()
        }
        Effect::Checker => {
            // Every other square first, then the rest.
            let half = |late: bool| {
                let from = if late { WHOLE / 2 } else { 0 };
                ((t.0 - from) * 2, (t.1 - from) * 2)
            };
            let clamp = |(a, b): (i32, i32)| (a.clamp(0, WHOLE), b.clamp(0, WHOLE));
            let square = |i: i32, j: i32| band(Way::Right, slice(slice(all, i, STRIPS, true), j, STRIPS, false), clamp(half((i + j) % 2 == 1)));
            (0..STRIPS * STRIPS).map(|n| new(square(n / STRIPS, n % STRIPS))).collect()
        }
        Effect::Comb { down } => {
            let ways = if *down { [Way::Left, Way::Right] } else { [Way::Up, Way::Down] };
            (0..STRIPS).map(|i| moving(ways[(i % 2) as usize], slice(all, i, STRIPS, *down), t.1, true)).collect()
        }
        Effect::Bars { down, order } => between(order, t).iter().map(|i| new(slice(all, *i, BARS, *down))).collect(),
        Effect::Dissolve(order) => {
            between(order, t).iter().map(|i| new(slice(slice(all, i / GRID.0, GRID.1, true), i % GRID.0, GRID.0, false))).collect()
        }
        Effect::Box { open } => {
            let at = |t: i32| {
                let t = if *open { t } else { WHOLE - t };
                let (bw, bh) = (w * t / WHOLE, h * t / WHOLE);
                R::new((w - bw) / 2, (h - bh) / 2, bw, bh)
            };
            let (inner, outer) = if *open { (at(t.0), at(t.1)) } else { (at(t.1), at(t.0)) };
            // The frame between the two boxes.
            let sides = [
                R::new(outer.x, outer.y, outer.w, inner.y - outer.y),
                R::new(outer.x, inner.bottom(), outer.w, outer.bottom() - inner.bottom()),
                R::new(outer.x, inner.y, inner.x - outer.x, inner.h),
                R::new(inner.right(), inner.y, outer.right() - inner.right(), inner.h),
            ];
            sides.into_iter().map(new).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Effect, WHOLE, effect, parts};
    use deckcraft_model::anim::TRANSITIONS;

    const SIZE: (i32, i32) = (133, 101);

    /// Play an effect on pictures whose pixels are numbered, from 1 in the old and 1000000 in the new.
    fn play(e: &Effect, moments: &[i32]) -> Vec<Vec<i32>> {
        let (w, h) = SIZE;
        let mut screen: Vec<i32> = (1..=w * h).collect();
        let old = screen.clone();
        let mut out = Vec::new();
        for t in moments.windows(2) {
            for p in parts(e, SIZE, (t[0], t[1])).iter().filter(|p| p.w > 0 && p.h > 0) {
                assert!([p.from, p.to].iter().all(|a| a.0 >= 0 && a.1 >= 0 && a.0 + p.w <= w && a.1 + p.h <= h), "{e:?} {t:?}");
                for y in 0..p.h {
                    for x in 0..p.w {
                        let from = (p.from.1 + y) * w + p.from.0 + x;
                        screen[((p.to.1 + y) * w + p.to.0 + x) as usize] = if p.next { 1_000_000 + from } else { old[from as usize] };
                    }
                }
            }
            out.push(screen.clone());
        }
        out
    }

    #[test]
    fn every_transition_ends_with_the_whole_new_slide() {
        let whole: Vec<i32> = (0..SIZE.0 * SIZE.1).map(|i| 1_000_000 + i).collect();
        for (kind, _, _, _, options) in TRANSITIONS {
            for option in options.iter().chain(&[""]) {
                for turn in 0..8 {
                    let e = effect(kind, option, turn);
                    let shown = play(&e, &[0, 130, 500, 777, WHOLE]);
                    assert!(shown.last() == Some(&whole), "{kind} {option}: {e:?}");
                    assert!(e == Effect::Cut || shown[1] != whole, "{kind} {option} is over too soon");
                    if *kind != "random" {
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn pushing_left_brings_the_new_slide_from_the_right() {
        let shown = play(&effect("push", "l", 0), &[0, 500, WHOLE]);
        assert!(shown[0][0] < 1_000_000 && shown[0][SIZE.0 as usize - 1] > 1_000_000);
        assert_eq!(shown[0][0], 1 + SIZE.0 / 2);
    }
}
