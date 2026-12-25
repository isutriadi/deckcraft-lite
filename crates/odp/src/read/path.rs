//! Custom shapes' geometry: `draw:enhanced-path` with its modifiers and equations, as ODF 1.3
//! Part 3 section 19.145 and Part 4 describe them.

use std::collections::HashMap;

use craft_xml::El;
use deckcraft_geom::preset::FillMode;
use deckcraft_geom::{Affine, BezPath, Point, Vec2};
use deckcraft_model::CustomPath;

/// Most parts of a path, and most steps of working out its numbers.
const MAX_PARTS: usize = 20_000;
const MAX_STEPS: usize = 200_000;

struct Shape<'a> {
    /// Left, top, width and height of the shape's own coordinates.
    view: [f64; 4],
    /// The shape's size in hundredths of a millimetre.
    size: [f64; 2],
    modifiers: Vec<f64>,
    equations: HashMap<&'a str, &'a str>,
    known: HashMap<String, f64>,
    steps: usize,
}

/// A shape's outline, scaled to `w` by `h` points. `None` for one that uses what is not known here.
pub(super) fn outline(e: &El, w: f64, h: f64) -> Option<Vec<CustomPath>> {
    let size = [w * 2540.0 / 72.0, h * 2540.0 / 72.0];
    let mut view: Vec<f64> = e.attr("svg:viewBox").unwrap_or("0 0 21600 21600").split_whitespace().filter_map(|v| v.parse().ok()).collect();
    view.resize(4, 0.0);
    let view = match view[..] {
        [x, y, vw, vh] if vw > 0.0 && vh > 0.0 => [x, y, vw, vh],
        // The shape's own size stands in for an empty view.
        _ => [0.0, 0.0, size[0].max(1.0), size[1].max(1.0)],
    };
    let mut s = Shape {
        view,
        size,
        modifiers: e.attr("draw:modifiers").unwrap_or_default().split_whitespace().take(256).map(|v| v.parse().unwrap_or(0.0)).collect(),
        equations: e.children("draw:equation").filter_map(|q| Some((q.attr("draw:name")?, q.attr("draw:formula")?))).collect(),
        known: HashMap::new(),
        steps: 0,
    };
    let toks = tokens(e.attr("draw:enhanced-path")?);
    if toks.len() > MAX_PARTS {
        return None;
    }
    s.paths(&toks)
}

/// Letters by themselves, and numbers, `$0` and `?f0` whole.
fn tokens(d: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    for c in d.chars() {
        let named = cur.starts_with(['?', '$']);
        let begins = matches!(c, '?' | '$') || (c == '-' && !cur.ends_with('e')) || (c.is_ascii_uppercase() && !named);
        if (c.is_whitespace() || c == ',' || begins) && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if c.is_ascii_uppercase() && !named {
            out.push(c.to_string());
        } else if !c.is_whitespace() && c != ',' {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

impl Shape<'_> {
    fn paths(&mut self, toks: &[String]) -> Option<Vec<CustomPath>> {
        let mut out = vec![];
        let mut bp = BezPath::new();
        let (mut filled, mut stroked) = (true, true);
        let mut at = Point::ORIGIN;
        let mut i = 0;
        while let Some(t) = toks.get(i) {
            i += 1;
            let is_command = |t: &String| t.len() == 1 && t.starts_with(|c: char| c.is_ascii_uppercase());
            if !is_command(t) {
                return None;
            }
            let mut args = vec![];
            while let Some(a) = toks.get(i).filter(|a| !is_command(a)) {
                args.push(self.value(a, 0)?);
                i += 1;
            }
            let pts: Vec<Point> = args.as_chunks::<2>().0.iter().map(|[x, y]| Point::new(*x, *y)).collect();
            match t.as_str() {
                "M" => {
                    for (n, p) in pts.iter().enumerate() {
                        if n == 0 {
                            bp.move_to(*p)
                        } else {
                            bp.line_to(*p)
                        }
                        at = *p;
                    }
                }
                "Z" => {
                    if !bp.elements().is_empty() {
                        bp.close_path();
                    }
                }
                "F" => filled = false,
                "S" => stroked = false,
                "N" => {
                    self.finish(&mut bp, filled, stroked, &mut out);
                    (filled, stroked) = (true, true);
                }
                _ => self.segment(t, &args, &pts, &mut bp, &mut at)?,
            }
        }
        self.finish(&mut bp, filled, stroked, &mut out);
        (!out.is_empty()).then_some(out)
    }

    fn segment(&self, t: &str, args: &[f64], pts: &[Point], bp: &mut BezPath, at: &mut Point) -> Option<()> {
        if bp.elements().is_empty() && !matches!(t, "U" | "B" | "V") {
            bp.move_to(*at);
        }
        match t {
            "L" => pts.iter().for_each(|p| bp.line_to(*p)),
            "C" => pts.as_chunks::<3>().0.iter().for_each(|[a, b, p]| bp.curve_to(*a, *b, *p)),
            "Q" => pts.as_chunks::<2>().0.iter().for_each(|[a, p]| bp.quad_to(*a, *p)),
            // Quarters of an ellipse, first along x or along y.
            "X" | "Y" => {
                let mut along_x = t == "X";
                let mut from = *at;
                for p in pts {
                    let k = 0.552_284_75;
                    let corner = if along_x { Point::new(p.x, from.y) } else { Point::new(from.x, p.y) };
                    bp.curve_to(from.lerp(corner, k), p.lerp(corner, k), *p);
                    from = *p;
                    along_x = !along_x;
                }
            }
            // Centre, radii, and the angles from and to.
            "T" | "U" => {
                for &[x, y, rx, ry, a, b] in args.as_chunks::<6>().0 {
                    let sweep = b - a;
                    arc(bp, Point::new(x, y), [rx, ry], a, sweep, t == "U");
                }
            }
            // Radii, where to start and how far to go.
            "G" => {
                for &[rx, ry, start, sweep] in args.as_chunks::<4>().0 {
                    let from = end(bp).unwrap_or(*at);
                    let a = start.to_radians();
                    let center = from - Vec2::new(rx * a.cos(), ry * a.sin());
                    arc(bp, center, [rx, ry], start, sweep, false);
                }
            }
            // A box, and the points that the arc's ends lie towards.
            "A" | "B" | "W" | "V" => {
                for [p, q, from, till] in pts.as_chunks::<4>().0 {
                    let center = p.midpoint(*q);
                    let r = [(q.x - p.x).abs() / 2.0, (q.y - p.y).abs() / 2.0];
                    let angle = |v: &Point| ((v.y - center.y) * r[0]).atan2((v.x - center.x) * r[1]).to_degrees();
                    let (a, b) = (angle(from), angle(till));
                    let clockwise = matches!(t, "W" | "V");
                    let sweep = if clockwise { (b - a).rem_euclid(360.0) } else { -(a - b).rem_euclid(360.0) };
                    arc(bp, center, r, a, sweep, matches!(t, "B" | "V"));
                }
            }
            _ => return None,
        }
        if let Some(p) = end(bp) {
            *at = p;
        }
        Some(())
    }

    fn finish(&self, bp: &mut BezPath, filled: bool, stroked: bool, out: &mut Vec<CustomPath>) {
        let mut path = std::mem::take(bp);
        if path.elements().is_empty() || !path.is_finite() {
            return;
        }
        let [x, y, w, h] = self.view;
        path.apply_affine(Affine::translate((-x, -y)));
        out.push(CustomPath { w, h, d: spaced(&path), fill: if filled { FillMode::Norm } else { FillMode::None }, stroke: stroked });
    }

    /// The value of a number, a modifier, an equation or a word.
    fn value(&mut self, t: &str, depth: usize) -> Option<f64> {
        self.steps += 1;
        if depth > 64 || self.steps > MAX_STEPS {
            return None;
        }
        if let Some(name) = t.strip_prefix('?') {
            if let Some(v) = self.known.get(name) {
                return Some(*v);
            }
            let formula = *self.equations.get(name)?;
            let v = self.formula(formula, depth + 1)?;
            self.known.insert(name.to_string(), v);
            return Some(v);
        }
        if let Some(n) = t.strip_prefix('$') {
            return Some(n.parse::<usize>().ok().and_then(|n| self.modifiers.get(n)).copied().unwrap_or(0.0));
        }
        let [x, y, w, h] = self.view;
        Some(match t {
            "left" => x,
            "top" => y,
            "right" => x + w,
            "bottom" => y + h,
            "width" => w,
            "height" => h,
            "xstretch" | "ystretch" => 0.0,
            "hasstroke" | "hasfill" => 1.0,
            "logwidth" => self.size[0],
            "logheight" => self.size[1],
            "pi" => std::f64::consts::PI,
            _ => t.parse().ok().filter(|v: &f64| v.is_finite())?,
        })
    }

    fn formula(&mut self, f: &str, depth: usize) -> Option<f64> {
        let f: Vec<char> = f.chars().filter(|c| !c.is_whitespace()).take(4096).collect();
        let mut p = Formula { f: &f, i: 0 };
        let v = p.sum(self, depth)?;
        (p.i == f.len() && v.is_finite()).then_some(v)
    }
}

struct Formula<'f> {
    f: &'f [char],
    i: usize,
}

impl Formula<'_> {
    fn next_is(&mut self, c: char) -> bool {
        let yes = self.f.get(self.i) == Some(&c);
        self.i += usize::from(yes);
        yes
    }

    fn sum(&mut self, s: &mut Shape, depth: usize) -> Option<f64> {
        let mut v = self.product(s, depth)?;
        loop {
            if self.next_is('+') {
                v += self.product(s, depth)?;
            } else if self.next_is('-') {
                v -= self.product(s, depth)?;
            } else {
                return Some(v);
            }
        }
    }

    fn product(&mut self, s: &mut Shape, depth: usize) -> Option<f64> {
        let mut v = self.factor(s, depth)?;
        loop {
            if self.next_is('*') {
                v *= self.factor(s, depth)?;
            } else if self.next_is('/') {
                let by = self.factor(s, depth)?;
                v = if by == 0.0 { 0.0 } else { v / by };
            } else {
                return Some(v);
            }
        }
    }

    fn factor(&mut self, s: &mut Shape, depth: usize) -> Option<f64> {
        if depth > 64 {
            return None;
        }
        if self.next_is('-') {
            return self.factor(s, depth + 1).map(|v| -v);
        }
        if self.next_is('+') {
            return self.factor(s, depth + 1);
        }
        if self.next_is('(') {
            let v = self.sum(s, depth + 1)?;
            return self.next_is(')').then_some(v);
        }
        let from = self.i;
        while self.f.get(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '?' | '$' | '_')) {
            self.i += 1;
        }
        let word: String = self.f.get(from..self.i)?.iter().collect();
        if word.is_empty() || !self.next_is('(') {
            return s.value(&word, depth + 1);
        }
        let mut args = vec![];
        loop {
            args.push(self.sum(s, depth + 1)?);
            if self.next_is(')') {
                break;
            }
            if !self.next_is(',') {
                return None;
            }
        }
        Some(match (word.as_str(), &args[..]) {
            ("abs", [a]) => a.abs(),
            ("sqrt", [a]) => a.max(0.0).sqrt(),
            ("sin", [a]) => a.sin(),
            ("cos", [a]) => a.cos(),
            ("tan", [a]) => a.tan(),
            ("atan", [a]) => a.atan(),
            ("atan2", [a, b]) => a.atan2(*b),
            ("min", [a, b]) => a.min(*b),
            ("max", [a, b]) => a.max(*b),
            ("if", [c, a, b]) => {
                if *c > 0.0 {
                    *a
                } else {
                    *b
                }
            }
            _ => return None,
        })
    }
}

fn end(bp: &BezPath) -> Option<Point> {
    bp.elements().iter().rev().find_map(deckcraft_geom::PathEl::end_point)
}

/// Adds an arc about `c`, its angles in degrees clockwise, joined to what is before it or not.
fn arc(bp: &mut BezPath, c: Point, [rx, ry]: [f64; 2], start: f64, sweep: f64, apart: bool) {
    let sweep = sweep.clamp(-360.0, 360.0);
    let a = kurbo::Arc::new(c, Vec2::new(rx, ry), start.to_radians(), sweep.to_radians(), 0.0);
    let from = c + Vec2::new(rx * start.to_radians().cos(), ry * start.to_radians().sin());
    if apart || bp.elements().is_empty() {
        bp.move_to(from)
    } else {
        bp.line_to(from)
    }
    bp.extend(a.append_iter(0.1));
}

/// A path in the words of the model: every number and letter by itself.
pub(super) fn spaced(p: &BezPath) -> String {
    use deckcraft_geom::PathEl;
    let mut out = String::new();
    let mut put = |c: &str, pts: &[Point]| {
        out.push_str(c);
        for p in pts {
            out.push_str(&format!(" {:.3} {:.3}", p.x, p.y));
        }
        out.push(' ');
    };
    for el in p.elements() {
        match *el {
            PathEl::MoveTo(p) => put("M", &[p]),
            PathEl::LineTo(p) => put("L", &[p]),
            PathEl::QuadTo(a, p) => put("Q", &[a, p]),
            PathEl::CurveTo(a, b, p) => put("C", &[a, b, p]),
            PathEl::ClosePath => put("Z", &[]),
        }
    }
    out.trim_end().to_string()
}
