//! Fills, lines, shadows and text formatting as ODF properties.

use deckcraft_geom::Affine;
use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::style::{Dash, Gradient, GradientShape, LineCap, LineEnd, LineJoin, PictureFill, PictureMode, Shadow};
use deckcraft_model::text::{Align, Anchor, AutoFit, BodyProps, Caps, ParaProps, RunProps, Spacing, Strike, TextDir};
use deckcraft_model::{ColorBase, ColorRef, Fill, Line, Rgba};

use super::{Out, Props, num, pct, pt};

pub(super) fn hex(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// A colour as the model names it, when it says more than its red, green and blue.
fn named(c: &ColorRef) -> Option<String> {
    if matches!(c.base, ColorBase::Rgb { .. }) && c.mods.is_empty() {
        return None;
    }
    Out::own(c)
}

impl Out<'_> {
    pub(super) fn fill(&mut self, ctx: &Ctx, fill: Option<&Fill>, ph: Option<Rgba>, to: &mut Props) {
        match fill {
            None | Some(Fill::None | Fill::Group | Fill::Background) => {
                to.put("draw:fill", "none");
            }
            Some(Fill::Solid { color }) => {
                solid(ctx.color(color, ph), to);
                if ph.is_none()
                    && let Some(c) = named(color)
                {
                    to.put("deckcraft:fill", c);
                }
            }
            Some(Fill::Pattern(p)) => {
                solid(ctx.color(&p.bg, ph).lerp(ctx.color(&p.fg, ph), 0.4), to);
                if let Some(own) = Self::own(p) {
                    to.put("deckcraft:pattern", own);
                }
            }
            Some(Fill::Gradient(g)) => self.gradient(ctx, g, ph, to),
            Some(Fill::Picture(f)) => self.picture_fill(f, to),
        }
    }

    fn picture_fill(&mut self, f: &PictureFill, to: &mut Props) {
        let Some(file) = self.media(f.media) else {
            to.put("draw:fill", "none");
            return;
        };
        let mut a = Props::default();
        a.put("xlink:href", file).put("xlink:type", "simple").put("xlink:show", "embed").put("xlink:actuate", "onLoad");
        let name = self.shared.name("Fill", format!("image{}", a.attrs), |n| format!("<draw:fill-image draw:name=\"{n}\"{}/>", a.attrs));
        let repeat = if matches!(f.mode, PictureMode::Tile { .. }) { "repeat" } else { "stretch" };
        to.put("draw:fill", "bitmap").put("draw:fill-image-name", name).put("style:repeat", repeat);
        to.put("draw:opacity", pct(f.alpha.unwrap_or(1.0)));
    }

    fn gradient(&mut self, ctx: &Ctx, g: &Gradient, ph: Option<Rgba>, to: &mut Props) {
        let mut stops: Vec<(f64, Rgba)> = g.stops.iter().map(|s| (s.pos.clamp(0.0, 1.0), ctx.color(&s.color, ph))).collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (Some(first), Some(last)) = (stops.first().copied(), stops.last().copied()) else {
            to.put("draw:fill", "none");
            return;
        };
        let mut a = Props::default();
        match &g.shape {
            GradientShape::Linear { angle, .. } => {
                // ODF's 0° runs down and turns the other way round.
                a.put("draw:style", "linear").put("draw:angle", format!("{}deg", num((90.0 - angle).rem_euclid(360.0))));
            }
            GradientShape::Path { path, focus: [l, t, r, b] } => {
                // Ours runs from the focus out, ODF's from the edge in.
                stops = stops.iter().rev().map(|(p, c)| (1.0 - p, *c)).collect();
                a.put("draw:style", if path == "circle" { "radial" } else { "rectangular" }).put("draw:angle", "0deg");
                a.put("draw:cx", pct((l + 1.0 - r) / 2.0)).put("draw:cy", pct((t + 1.0 - b) / 2.0));
            }
        }
        let (from, till) = if matches!(g.shape, GradientShape::Linear { .. }) { (first.1, last.1) } else { (last.1, first.1) };
        a.put("draw:start-color", hex(from)).put("draw:end-color", hex(till)).put("draw:border", "0%");
        a.put("draw:start-intensity", "100%").put("draw:end-intensity", "100%");
        for (p, c) in &stops {
            a.child(&format!("<loext:gradient-stop svg:offset=\"{}\" loext:color-type=\"rgb\" loext:color-value=\"{}\"/>", num(*p), hex(*c)));
        }
        let name = self.shared.name("Gradient", format!("gradient{}{}", a.attrs, a.inner), |n| {
            format!("<draw:gradient draw:name=\"{n}\"{}>{}</draw:gradient>", a.attrs, a.inner)
        });
        let alpha = stops.iter().map(|(_, c)| f64::from(c.a) / 255.0).sum::<f64>() / stops.len().max(1) as f64;
        to.put("draw:fill", "gradient").put("draw:fill-gradient-name", name).put("draw:opacity", pct(alpha));
        // The stops' theme colours; a gradient that takes its colour from the shape's style has them
        // only there.
        if ph.is_none()
            && let Some(own) = Self::own(g)
        {
            to.put("deckcraft:gradient", own);
        }
    }

    pub(super) fn line(&mut self, ctx: &Ctx, line: &Line, ph: Option<Rgba>, to: &mut Props) {
        let color = match &line.fill {
            Some(Fill::Solid { color }) => {
                if ph.is_none()
                    && let Some(c) = named(color)
                {
                    to.put("deckcraft:line", c);
                }
                Some(ctx.color(color, ph))
            }
            Some(Fill::Gradient(g)) => g.stops.first().map(|s| ctx.color(&s.color, ph)),
            Some(Fill::Pattern(p)) => Some(ctx.color(&p.fg, ph)),
            _ => None,
        };
        let Some(color) = color else {
            to.put("draw:stroke", "none");
            return;
        };
        let width = line.width.unwrap_or(0.75).max(0.0);
        let pattern = line.dash.as_ref().map(Dash::pattern).unwrap_or_default();
        if pattern.is_empty() {
            to.put("draw:stroke", "solid");
        } else {
            let name = self.dash(&pattern, line.cap == Some(LineCap::Round));
            to.put("draw:stroke", "dash").put("draw:stroke-dash", name);
        }
        to.put("svg:stroke-width", pt(width)).put("svg:stroke-color", hex(color)).put("svg:stroke-opacity", pct(f64::from(color.a) / 255.0));
        let cap = match line.cap {
            Some(LineCap::Round) => "round",
            Some(LineCap::Square) => "square",
            _ => "butt",
        };
        let join = match line.join {
            Some(LineJoin::Miter) => "miter",
            Some(LineJoin::Bevel) => "bevel",
            _ => "round",
        };
        to.put("svg:stroke-linecap", cap).put("draw:stroke-linejoin", join);
        self.arrow("start", line.head.as_ref(), width, to);
        self.arrow("end", line.tail.as_ref(), width, to);
    }

    /// `[dash, gap, …]` in line widths. ODF has two lengths of dash and one gap.
    fn dash(&mut self, pattern: &[f64], round: bool) -> String {
        let dashes: Vec<f64> = pattern.iter().step_by(2).copied().collect();
        let first = dashes.first().copied().unwrap_or(1.0);
        let same = dashes.iter().take_while(|d| **d == first).count();
        let mut a = Props::default();
        a.put("draw:style", if round { "round" } else { "rect" }).put("draw:dots1", same).put("draw:dots1-length", pct(first));
        if let Some(second) = dashes.get(same) {
            a.put("draw:dots2", dashes.len() - same).put("draw:dots2-length", pct(*second));
        }
        a.put("draw:distance", pct(pattern.get(1).copied().unwrap_or(1.0)));
        self.shared.name("Dash", format!("dash{}", a.attrs), |n| format!("<draw:stroke-dash draw:name=\"{n}\"{}/>", a.attrs))
    }

    /// An arrowhead: a marker's tip is at the top, in the middle.
    fn arrow(&mut self, side: &str, end: Option<&LineEnd>, line: f64, to: &mut Props) {
        let Some(end) = end.filter(|e| !e.kind.is_empty() && e.kind != "none") else { return };
        let size = |s: &str| match s {
            "sm" => 2.0,
            "lg" => 5.0,
            _ => 3.0,
        };
        let (w, l) = (size(&end.w) * 10.0, size(&end.len) * 10.0);
        let d = match end.kind.as_str() {
            "stealth" => format!("M{} 0L{w} {l}L{} {}L0 {l}Z", w / 2.0, w / 2.0, l * 0.65),
            "diamond" => format!("M{} 0L{w} {}L{} {l}L0 {}Z", w / 2.0, l / 2.0, w / 2.0, l / 2.0),
            "oval" => {
                let (rx, ry) = (w / 2.0, l / 2.0);
                let (kx, ky) = (rx * 0.5523, ry * 0.5523);
                format!(
                    "M{rx} 0C{} 0 {w} {} {w} {ry}C{w} {} {} {l} {rx} {l}C{} {l} 0 {} 0 {ry}C0 {} {} 0 {rx} 0Z",
                    rx + kx,
                    ry - ky,
                    ry + ky,
                    rx + kx,
                    rx - kx,
                    ry + ky,
                    ry - ky,
                    rx - kx
                )
            }
            "arrow" => format!("M{} 0L{w} {l}L{} {l}L{} {}L{} {l}L0 {l}Z", w / 2.0, w * 0.8, w / 2.0, l * 0.35, w * 0.2),
            _ => format!("M{} 0L{w} {l}L0 {l}Z", w / 2.0),
        };
        let name = format!("{}_{}_{}", end.kind, end.w, end.len);
        let marker = format!("<draw:marker draw:name=\"{name}\" svg:viewBox=\"0 0 {w} {l}\" svg:d=\"{d}\"/>");
        self.shared.name("Marker", marker.clone(), |_| marker);
        // Lines thinner than 2 pt have the arrowheads of a 2 pt line.
        to.put(&format!("draw:marker-{side}"), name).put(&format!("draw:marker-{side}-width"), pt(size(&end.w) * line.max(2.0)));
        to.put(&format!("draw:marker-{side}-center"), end.kind == "oval" || end.kind == "diamond");
    }

    /// A shape's box, fill, line and shadow, and how its text sits in it.
    pub(super) fn graphic(&mut self, ctx: &Ctx, s: &deckcraft_model::Shape) -> Props {
        let mut to = Props::default();
        let (f, ph) = resolve::fill(ctx, s);
        // What the slide shows through such a shape is its background.
        if matches!(s.fill, Some(Fill::Background)) {
            let (f, ph) = resolve::background(ctx, None);
            self.fill(ctx, Some(&f), ph, &mut to);
        } else {
            self.fill(ctx, f.as_ref(), ph, &mut to);
        }
        let (l, ph) = resolve::line(ctx, s);
        self.line(ctx, &l, ph, &mut to);
        let (e, ph) = resolve::effects(ctx, s);
        if let Some(e) = e.filter(|e| !e.is_empty()) {
            if let Some(sh) = &e.outer_shadow {
                shadow(ctx, sh, ph, &mut to);
            }
            if s.effects.is_some()
                && let Some(own) = Self::own(&e)
            {
                to.put("deckcraft:effects", own);
            }
        }
        if s.locked {
            to.put("style:protect", "position size");
        }
        to
    }
}

fn solid(c: Rgba, to: &mut Props) {
    to.put("draw:fill", "solid").put("draw:fill-color", hex(c)).put("draw:opacity", pct(f64::from(c.a) / 255.0));
}

fn shadow(ctx: &Ctx, s: &Shadow, ph: Option<Rgba>, to: &mut Props) {
    let c = ctx.color(&s.color, ph);
    let a = s.dir.to_radians();
    to.put("draw:shadow", "visible").put("draw:shadow-color", hex(c)).put("draw:shadow-opacity", pct(f64::from(c.a) / 255.0));
    to.put("draw:shadow-offset-x", pt(s.dist * a.cos())).put("draw:shadow-offset-y", pt(s.dist * a.sin()));
    to.put("loext:shadow-blur", pt(s.blur));
}

/// How text sits in its box: the insets, where it is anchored, wrapping and fitting.
pub(super) fn body(b: &BodyProps, to: &mut Props) {
    for (side, v) in [("left", b.inset_l), ("top", b.inset_t), ("right", b.inset_r), ("bottom", b.inset_b)] {
        to.put(&format!("fo:padding-{side}"), pt(v.unwrap_or(0.0).max(0.0)));
    }
    to.put("draw:textarea-vertical-align", anchor(b.anchor));
    if b.anchor_ctr == Some(true) {
        to.put("draw:textarea-horizontal-align", "center");
    }
    let wrap = b.wrap != Some(false);
    to.put("fo:wrap-option", if wrap { "wrap" } else { "no-wrap" });
    let fit = b.autofit.unwrap_or(AutoFit::None);
    to.put("draw:auto-grow-height", fit == AutoFit::Shape).put("draw:auto-grow-width", fit == AutoFit::Shape && !wrap);
    if let AutoFit::Shrink { font_scale, line_reduction } = fit {
        to.put("draw:fit-to-size", "shrink-to-fit").put("style:shrink-to-fit", true);
        if let Some(own) = Out::own(&(font_scale, line_reduction)) {
            to.put("deckcraft:shrink", own);
        }
    }
    if let Some(m) = writing_mode(b.vert) {
        to.put("style:writing-mode", m);
    }
    if let Some(n) = b.columns.filter(|n| *n > 1) {
        to.child(&format!("<style:columns fo:column-count=\"{n}\" fo:column-gap=\"{}\"/>", pt(b.col_spacing.unwrap_or(0.0))));
    }
}

pub(super) fn anchor(a: Option<Anchor>) -> &'static str {
    match a {
        Some(Anchor::Middle) => "middle",
        Some(Anchor::Bottom) => "bottom",
        Some(Anchor::Justified | Anchor::Distributed) => "justify",
        _ => "top",
    }
}

pub(super) fn writing_mode(d: Option<TextDir>) -> Option<&'static str> {
    match d {
        None | Some(TextDir::Horizontal) => None,
        Some(TextDir::Vertical270) => Some("bt-lr"),
        Some(_) => Some("tb-rl"),
    }
}

/// Where a box goes: its corner and size, or, when it is turned, a transform.
pub(super) fn place(x: &deckcraft_model::Xfrm) -> Props {
    let mut to = Props::default();
    to.put("svg:width", pt(x.w)).put("svg:height", pt(x.h));
    if x.rot_norm() == 0.0 {
        to.put("svg:x", pt(x.x)).put("svg:y", pt(x.y));
    } else {
        // Turned about the origin, then moved: to where the turned box has its corner.
        let still = deckcraft_model::Xfrm { flip_h: false, flip_v: false, ..*x };
        let [.., tx, ty] = (still.affine() * Affine::IDENTITY).as_coeffs();
        to.put("draw:transform", format!("rotate ({:.9}) translate ({} {})", -x.rot.to_radians(), pt(tx), pt(ty)));
    }
    to
}

/// A paragraph's properties. In a list the list's levels carry the margins.
pub(super) fn para(p: &ParaProps, size: f64, in_list: bool) -> Props {
    let mut to = Props::default();
    to.put(
        "fo:text-align",
        match p.align {
            Some(Align::Center) => "center",
            Some(Align::Right) => "end",
            Some(Align::Justify | Align::JustLow | Align::Distributed | Align::ThaiDistributed) => "justify",
            _ => "start",
        },
    );
    let (left, indent) = if in_list { (0.0, 0.0) } else { (p.margin_left.unwrap_or(0.0), p.indent.unwrap_or(0.0)) };
    to.put("fo:margin-left", pt(left)).put("fo:margin-right", pt(p.margin_right.unwrap_or(0.0))).put("fo:text-indent", pt(indent));
    let gap = |s: Option<Spacing>| match s {
        Some(Spacing::Pct(v)) => v * size * 1.2,
        Some(Spacing::Pts(v)) => v,
        None => 0.0,
    };
    to.put("fo:margin-top", pt(gap(p.space_before))).put("fo:margin-bottom", pt(gap(p.space_after)));
    to.put(
        "fo:line-height",
        match p.line_spacing {
            Some(Spacing::Pct(v)) => pct(v),
            Some(Spacing::Pts(v)) => pt(v),
            None => "100%".into(),
        },
    );
    to.put("style:writing-mode", if p.rtl == Some(true) { "rl-tb" } else { "lr-tb" });
    if let Some(tabs) = p.tabs.as_ref().filter(|t| !t.is_empty()) {
        let mut t = String::from("<style:tab-stops>");
        for s in tabs {
            let kind = match s.align.as_str() {
                "ctr" => " style:type=\"center\"",
                "r" => " style:type=\"right\"",
                "dec" => " style:type=\"char\" style:char=\".\"",
                _ => "",
            };
            // Tabs count from the paragraph's margin.
            t.push_str(&format!("<style:tab-stop style:position=\"{}\"{kind}/>", pt(s.pos - p.margin_left.unwrap_or(0.0))));
        }
        t.push_str("</style:tab-stops>");
        to.child(&t);
    }
    to
}

pub(super) fn run(ctx: &Ctx, r: &RunProps) -> Props {
    let mut to = Props::default();
    let font = resolve::font_family(ctx, r);
    let size = pt(r.size.unwrap_or(18.0));
    let weight = if r.bold == Some(true) { "bold" } else { "normal" };
    let slant = if r.italic == Some(true) { "italic" } else { "normal" };
    let ea = r.font_ea.as_deref().map(|f| ctx.master.theme.font(f)).filter(|f| !f.is_empty()).unwrap_or_else(|| font.clone());
    let cs = r.font_cs.as_deref().map(|f| ctx.master.theme.font(f)).filter(|f| !f.is_empty()).unwrap_or_else(|| font.clone());
    to.put("fo:font-family", quoted(&font)).put("fo:font-size", &size).put("fo:font-weight", weight).put("fo:font-style", slant);
    for (kind, f) in [("asian", ea), ("complex", cs)] {
        to.put(&format!("style:font-family-{kind}"), quoted(&f)).put(&format!("style:font-size-{kind}"), &size);
        to.put(&format!("style:font-weight-{kind}"), weight).put(&format!("style:font-style-{kind}"), slant);
    }
    if let Some(f) = r.font.as_deref().filter(|f| f.starts_with('+')) {
        to.put("deckcraft:font", f);
    }
    let color = resolve::text_color(ctx, r);
    to.put("fo:color", hex(color));
    if color.a < 255 {
        // How much of the text is seen; the name says opacity, and so it is.
        to.put("loext:opacity", pct(f64::from(color.a) / 255.0));
    }
    if let Some(Fill::Solid { color }) = &r.fill
        && let Some(c) = named(color)
    {
        to.put("deckcraft:color", c);
    }
    underline(ctx, r, &mut to);
    match r.strike {
        Some(Strike::Single) => {
            to.put("style:text-line-through-style", "solid").put("style:text-line-through-type", "single");
        }
        Some(Strike::Double) => {
            to.put("style:text-line-through-style", "solid").put("style:text-line-through-type", "double");
        }
        _ => {}
    }
    if let Some(b) = r.baseline.filter(|b| *b != 0.0) {
        to.put("style:text-position", format!("{} 66%", pct(b)));
    }
    match r.caps {
        Some(Caps::All) => {
            to.put("fo:text-transform", "uppercase");
        }
        Some(Caps::Small) => {
            to.put("fo:font-variant", "small-caps");
        }
        _ => {}
    }
    if let Some(v) = r.spacing.filter(|v| *v != 0.0) {
        to.put("fo:letter-spacing", pt(v));
    }
    if let Some(h) = &r.highlight {
        to.put("fo:background-color", hex(ctx.color(h, None)));
    }
    if r.shadow.is_some() {
        to.put("fo:text-shadow", "1pt 1pt");
    }
    if matches!(r.fill, Some(Fill::None)) && r.outline.is_some() {
        to.put("style:text-outline", true);
    }
    if let Some((lang, country)) = r.lang.as_deref().and_then(|l| l.split_once('-')) {
        to.put("fo:language", lang).put("fo:country", country);
    }
    to
}

fn quoted(font: &str) -> String {
    if font.contains([' ', ',']) { format!("'{}'", font.replace('\'', "")) } else { font.to_string() }
}

fn underline(ctx: &Ctx, r: &RunProps, to: &mut Props) {
    let Some(u) = r.underline.as_deref().filter(|u| *u != "none") else { return };
    let style = match u {
        _ if u.starts_with("dotted") => "dotted",
        _ if u.starts_with("dotDotDash") => "dot-dot-dash",
        _ if u.starts_with("dotDash") => "dot-dash",
        _ if u.starts_with("dashLong") => "long-dash",
        _ if u.starts_with("dash") => "dash",
        _ if u.starts_with("wavy") => "wave",
        _ => "solid",
    };
    let heavy = u.to_ascii_lowercase().contains("heavy");
    to.put("style:text-underline-style", style).put("style:text-underline-width", if heavy { "bold" } else { "auto" });
    to.put("style:text-underline-type", if u == "dbl" || u == "wavyDbl" { "double" } else { "single" });
    let color = r.underline_color.as_ref().map_or_else(|| "font-color".into(), |c| hex(ctx.color(c, None)));
    to.put("style:text-underline-color", color);
}
