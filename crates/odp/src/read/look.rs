//! Colours, fills, lines, and the formatting of paragraphs and runs.

use craft_xml::El;
use deckcraft_color::ColorScheme;
use deckcraft_model::style::{
    Dash, Gradient, GradientShape, GradientStop, LineCap, LineEnd, LineJoin, PatternFill, PictureFill, PictureMode, Shadow,
};
use deckcraft_model::text::{Align, Anchor, AutoFit, BodyProps, Caps, ParaProps, RunProps, Spacing, Strike, TabStop, TextDir};
use deckcraft_model::{ColorBase, ColorRef, ColorTransform, Effects, Fill, Line, Master, Rgba, SchemeSlot};
use serde::de::DeserializeOwned;

use super::Reader;
use super::styles::{Chain, Part, len, percent};
use crate::names::THEME_COLORS;

/// The theme's colours and what `bg1`, `tx1` and so on stand for.
#[derive(Clone)]
pub(super) struct Colors {
    scheme: ColorScheme,
    map: Vec<(String, String)>,
}

impl Colors {
    pub fn of(m: &Master) -> Colors {
        Colors { scheme: m.theme.colors.clone(), map: m.color_map.clone() }
    }

    fn resolve(&self, c: &ColorRef) -> Rgba {
        let mut c = c.clone();
        if let ColorBase::Scheme { slot } = &mut c.base {
            *slot = deckcraft_model::map_slot(&self.map, *slot);
        }
        c.resolve(&self.scheme, None)
    }

    /// `shown`, or the theme's colour it was made from when that still gives the same.
    fn pick(&self, shown: Rgba, own: Option<&str>, theme: Option<&El>) -> ColorRef {
        let same = |c: &ColorRef| {
            let r = self.resolve(c);
            (r.r, r.g, r.b) == (shown.r, shown.g, shown.b)
        };
        if let Some(c) = own_value::<ColorRef>(own).filter(|c| same(c)) {
            return c;
        }
        let slot = theme.and_then(|t| t.attr("loext:theme-type")).and_then(|t| THEME_COLORS.iter().find(|(_, n)| *n == t));
        if let Some(c) = slot.and_then(|(s, _)| SchemeSlot::from_xml(s)).map(ColorRef::scheme).filter(same) {
            return with_alpha(c, shown.a);
        }
        with_alpha(ColorRef::rgb(Rgba { a: 255, ..shown }), shown.a)
    }
}

fn with_alpha(c: ColorRef, a: u8) -> ColorRef {
    if a == 255 { c } else { c.with(ColorTransform::Alpha(i32::from(a) * 100_000 / 255)) }
}

/// A value that DeckCraft wrote for itself.
pub(super) fn own_value<T: DeserializeOwned>(s: Option<&str>) -> Option<T> {
    serde_json::from_str(s?).ok()
}

pub(super) fn color(s: &str) -> Option<Rgba> {
    Rgba::from_hex(s.trim().strip_prefix('#')?)
}

/// A gradient with these colours, laid out as `g` says: a `draw:gradient` or a `draw:opacity`.
fn spread(g: &El, mut stops: Vec<GradientStop>) -> Gradient {
    let border = g.attr("draw:border").and_then(percent).unwrap_or(0.0).clamp(0.0, 0.99);
    for s in &mut stops {
        s.pos = border + s.pos * (1.0 - border);
    }
    let style = g.attr("draw:style").unwrap_or("linear");
    let angle = g.attr("draw:angle").and_then(degrees).unwrap_or(0.0);
    let shape = match style {
        "linear" => GradientShape::Linear { angle: (90.0 - angle).rem_euclid(360.0), scaled: false },
        "axial" => {
            // The middle is where the end colour is.
            let half: Vec<GradientStop> = stops.iter().map(|s| GradientStop { pos: s.pos / 2.0, color: s.color.clone() }).collect();
            stops = half.iter().cloned().chain(half.iter().rev().map(|s| GradientStop { pos: 1.0 - s.pos, color: s.color.clone() })).collect();
            GradientShape::Linear { angle: (90.0 - angle).rem_euclid(360.0), scaled: false }
        }
        _ => {
            stops.reverse();
            for s in &mut stops {
                s.pos = 1.0 - s.pos;
            }
            let at = |k: &str| g.attr(k).and_then(percent).unwrap_or(0.5).clamp(0.0, 1.0);
            let (cx, cy) = (at("draw:cx"), at("draw:cy"));
            let path = if matches!(style, "radial" | "ellipsoid") { "circle" } else { "rect" };
            GradientShape::Path { path: path.into(), focus: [cx, cy, 1.0 - cx, 1.0 - cy] }
        }
    };
    Gradient { stops, shape, flip: None, rotate_with_shape: true, tile: [0.0; 4] }
}

fn faded(c: Rgba, opacity: Option<&str>) -> Rgba {
    match opacity.and_then(percent) {
        Some(o) => c.with_alpha((o.clamp(0.0, 1.0) * 255.0).round() as u8),
        None => c,
    }
}

impl<'a> Reader<'a> {
    pub(super) fn fill(&mut self, c: &Chain<'a>, part: Part, default: Option<Fill>) -> Option<Fill> {
        match c.graphic("draw:fill") {
            None => default.map(|_| self.solid(c)),
            Some("none") => Some(Fill::None),
            Some("gradient") => Some(self.gradient(c, part).unwrap_or(Fill::None)),
            Some("bitmap") => Some(self.bitmap(c, part).unwrap_or(Fill::None)),
            Some("hatch") => Some(self.hatch(c, part)),
            _ => {
                let pattern: Option<PatternFill> = own_value(c.graphic("deckcraft:pattern"));
                Some(pattern.map(Fill::Pattern).or_else(|| self.veil(c, part)).unwrap_or_else(|| self.solid(c)))
            }
        }
    }

    /// One colour that can be seen through more in some places than in others.
    fn veil(&self, c: &Chain<'a>, part: Part) -> Option<Fill> {
        let o = self.styles.find(part, "draw:opacity", c.graphic("draw:opacity-name")?)?;
        let rgb = c.graphic("draw:fill-color").and_then(color)?;
        let stop = |pos: f64, k: &str| GradientStop { pos, color: with_alpha(ColorRef::rgb(rgb), faded(rgb, o.attr(k)).a) };
        Some(Fill::Gradient(spread(o, vec![stop(0.0, "draw:start"), stop(1.0, "draw:end")])))
    }

    fn solid(&self, c: &Chain<'a>) -> Fill {
        let rgb = c.graphic("draw:fill-color").and_then(color).unwrap_or(Rgba::rgb(0x72, 0x9F, 0xCF));
        let theme = c.0.iter().find_map(|s| s.child("style:graphic-properties")?.child("loext:fill-complex-color"));
        Fill::solid(self.colors.pick(faded(rgb, c.graphic("draw:opacity")), c.graphic("deckcraft:fill"), theme))
    }

    /// Lines across a shape, as the pattern that is most like them.
    fn hatch(&self, c: &Chain<'a>, part: Part) -> Fill {
        let Some(h) = c.graphic("draw:fill-hatch-name").and_then(|n| self.styles.find(part, "draw:hatch", n)) else { return self.solid(c) };
        // Degrees, or tenths of them in older files.
        let turned = h.attr_f64("draw:rotation").unwrap_or(0.0);
        let turned = (if turned.abs() > 360.0 { turned / 10.0 } else { turned }).rem_euclid(180.0);
        let sloped = (22.5..67.5).contains(&(turned % 90.0));
        let preset = match (h.attr("draw:style"), sloped) {
            (None | Some("single"), true) if turned < 90.0 => "wdUpDiag",
            (None | Some("single"), true) => "wdDnDiag",
            (None | Some("single"), false) if (67.5..112.5).contains(&turned) => "ltVert",
            (None | Some("single"), false) => "ltHorz",
            (_, true) => "openDmnd",
            (_, false) => "smGrid",
        };
        let behind = c.graphic("draw:fill-color").and_then(color).filter(|_| c.graphic("draw:fill-hatch-solid") == Some("true"));
        Fill::Pattern(PatternFill {
            preset: preset.into(),
            fg: ColorRef::rgb(h.attr("draw:color").and_then(color).unwrap_or(Rgba::BLACK)),
            bg: behind.map_or_else(|| with_alpha(ColorRef::rgb(Rgba::WHITE), 0), ColorRef::rgb),
        })
    }

    fn gradient(&self, c: &Chain<'a>, part: Part) -> Option<Fill> {
        if let Some(g) = own_value::<Gradient>(c.graphic("deckcraft:gradient")).filter(|g| !g.stops.is_empty()) {
            return Some(Fill::Gradient(g));
        }
        let g = self.styles.find(part, "draw:gradient", c.graphic("draw:fill-gradient-name")?)?;
        let opacity = c.graphic("draw:opacity");
        let stop = |pos: f64, c: Rgba| GradientStop { pos: pos.clamp(0.0, 1.0), color: with_alpha(ColorRef::rgb(c), faded(c, opacity).a) };
        let mut stops: Vec<GradientStop> =
            g.children("loext:gradient-stop").filter_map(|s| Some(stop(s.attr_f64("svg:offset")?, color(s.attr("loext:color-value")?)?))).collect();
        if stops.len() < 2 {
            let (a, b) = (color(g.attr("draw:start-color")?)?, color(g.attr("draw:end-color")?)?);
            stops = vec![stop(0.0, a), stop(1.0, b)];
        }
        Some(Fill::Gradient(spread(g, stops)))
    }

    fn bitmap(&mut self, c: &Chain<'a>, part: Part) -> Option<Fill> {
        let image = self.styles.find(part, "draw:fill-image", c.graphic("draw:fill-image-name")?)?;
        let media = self.media(image.attr("xlink:href")?)?;
        let mode = match c.graphic("style:repeat") {
            Some("repeat") => PictureMode::Tile { tx: 0.0, ty: 0.0, sx: 1.0, sy: 1.0, flip: "none".into(), align: "tl".into() },
            _ => PictureMode::default(),
        };
        let alpha = c.graphic("draw:opacity").and_then(percent).filter(|a| *a < 1.0);
        Some(Fill::Picture(PictureFill { media, mode, alpha, ..Default::default() }))
    }

    pub(super) fn line(&self, c: &Chain<'a>, part: Part, drawn: bool) -> Line {
        let kind = c.graphic("draw:stroke").unwrap_or(if drawn { "solid" } else { "none" });
        if kind == "none" {
            return Line::none();
        }
        let rgb = c.graphic("svg:stroke-color").and_then(color).unwrap_or(Rgba::BLACK);
        let theme = c.0.iter().find_map(|s| s.child("style:graphic-properties")?.child("loext:stroke-complex-color"));
        let color = self.colors.pick(faded(rgb, c.graphic("svg:stroke-opacity")), c.graphic("deckcraft:line"), theme);
        // A line of no width is as thin as can be drawn.
        let width = c.graphic_len("svg:stroke-width").unwrap_or(0.0).clamp(0.0, 1584.0);
        let mut line = Line::solid(color, if width < 0.05 { 0.25 } else { width });
        if kind == "dash" {
            line.dash = c.graphic("draw:stroke-dash").and_then(|n| self.styles.find(part, "draw:stroke-dash", n)).and_then(|d| dash(d, width));
        }
        line.cap = match c.graphic("svg:stroke-linecap") {
            Some("round") => Some(LineCap::Round),
            Some("square") => Some(LineCap::Square),
            _ => None,
        };
        line.join = match c.graphic("draw:stroke-linejoin") {
            Some("miter") => Some(LineJoin::Miter),
            Some("bevel") => Some(LineJoin::Bevel),
            _ => None,
        };
        line.head = self.arrow(c, part, "start");
        line.tail = self.arrow(c, part, "end");
        line
    }

    fn arrow(&self, c: &Chain<'a>, part: Part, side: &str) -> Option<LineEnd> {
        let name = c.graphic(&format!("draw:marker-{side}")).filter(|n| !n.is_empty())?;
        // The names we write say it all.
        let own: Vec<&str> = name.split('_').collect();
        if let [kind @ ("triangle" | "stealth" | "diamond" | "oval" | "arrow"), w, l] = own[..] {
            return Some(LineEnd { kind: kind.into(), w: w.into(), len: l.into() });
        }
        self.styles.find(part, "draw:marker", name)?;
        let lower = name.to_ascii_lowercase();
        let kind = if lower.contains("circle") || lower.contains("oval") {
            "oval"
        } else if lower.contains("diamond") || lower.contains("square") {
            "diamond"
        } else if lower.contains("concave") || lower.contains("stealth") {
            "stealth"
        } else {
            "triangle"
        };
        Some(LineEnd { kind: kind.into(), w: "med".into(), len: "med".into() })
    }

    pub(super) fn effects(&self, c: &Chain<'a>) -> Option<Effects> {
        if let Some(e) = own_value(c.graphic("deckcraft:effects")) {
            return Some(e);
        }
        if c.graphic("draw:shadow") != Some("visible") {
            return None;
        }
        let rgb = c.graphic("draw:shadow-color").and_then(color).unwrap_or(Rgba::rgb(0x80, 0x80, 0x80));
        let (x, y) = (c.graphic_len("draw:shadow-offset-x").unwrap_or(0.0), c.graphic_len("draw:shadow-offset-y").unwrap_or(0.0));
        let shadow = Shadow {
            color: with_alpha(ColorRef::rgb(rgb), faded(rgb, c.graphic("draw:shadow-opacity")).a),
            blur: c.graphic_len("loext:shadow-blur").unwrap_or(0.0).clamp(0.0, 100.0),
            dist: x.hypot(y),
            dir: y.atan2(x).to_degrees().rem_euclid(360.0),
            inner: false,
            sx: 1.0,
            sy: 1.0,
            kx: 0.0,
            ky: 0.0,
            align: "ctr".into(),
            rotate_with_shape: false,
        };
        Some(Effects { outer_shadow: Some(shadow), ..Default::default() })
    }

    /// The formatting of characters, all of it said.
    pub(super) fn run_props(&self, c: &Chain<'a>) -> RunProps {
        let font = self.styles.font(c, "fo:font-family", "style:font-name");
        let ea = self.styles.font(c, "style:font-family-asian", "style:font-name-asian").filter(|f| Some(f) != font.as_ref());
        let cs = self.styles.font(c, "style:font-family-complex", "style:font-name-complex").filter(|f| Some(f) != font.as_ref());
        // A theme's font counts while the style that names it is the one the font comes from.
        let nearest =
            c.0.iter().find_map(|s| s.child("style:text-properties").filter(|p| p.has_attr("fo:font-family") || p.has_attr("style:font-name")));
        let of_theme = nearest.and_then(|p| p.attr("deckcraft:font")).map(str::to_string);
        let rgb = c.text("fo:color").and_then(color).unwrap_or(Rgba::BLACK);
        let colored = c.0.iter().find_map(|s| s.child("style:text-properties").filter(|p| p.has_attr("fo:color")));
        let own = colored.and_then(|p| p.attr("deckcraft:color"));
        let shown = faded(rgb, colored.and_then(|p| p.attr("loext:opacity")).filter(|o| *o != "0%"));
        let fill = self.colors.pick(shown, own, colored.and_then(|p| p.child("loext:char-complex-color")));
        let bold = c.text("fo:font-weight").is_some_and(|w| w == "bold" || w.parse::<u32>().is_ok_and(|w| w >= 600));
        RunProps {
            font: of_theme.or(font),
            font_ea: ea,
            font_cs: cs,
            size: Some(size(c)),
            bold: Some(bold),
            italic: Some(matches!(c.text("fo:font-style"), Some("italic" | "oblique"))),
            underline: underline(c),
            strike: match c.text("style:text-line-through-style") {
                None | Some("none") => None,
                _ if c.text("style:text-line-through-type") == Some("double") => Some(Strike::Double),
                _ => Some(Strike::Single),
            },
            baseline: c.text("style:text-position").and_then(baseline),
            caps: match (c.text("fo:text-transform"), c.text("fo:font-variant")) {
                (Some("uppercase"), _) => Some(Caps::All),
                (_, Some("small-caps")) => Some(Caps::Small),
                _ => None,
            },
            spacing: c.text("fo:letter-spacing").and_then(len).filter(|v| *v != 0.0),
            fill: Some(Fill::solid(fill)),
            highlight: c.text("fo:background-color").and_then(color).map(ColorRef::rgb),
            lang: c.text("fo:language").filter(|l| *l != "none").map(|l| match c.text("fo:country").filter(|c| *c != "none") {
                Some(country) => format!("{l}-{country}"),
                None => l.to_string(),
            }),
            ..Default::default()
        }
    }
}

/// `90deg`, `1.57rad`, or tenths of a degree as old files have.
fn degrees(s: &str) -> Option<f64> {
    let s = s.trim();
    let v = if let Some(d) = s.strip_suffix("deg") {
        d.parse::<f64>().ok()?
    } else if let Some(r) = s.strip_suffix("rad") {
        r.parse::<f64>().ok()?.to_degrees()
    } else {
        s.parse::<f64>().ok()? / 10.0
    };
    v.is_finite().then_some(v)
}

fn dash(d: &El, width: f64) -> Option<Dash> {
    let width = width.max(0.1);
    let long = |k: &str| d.attr(k).and_then(|v| percent(v).or_else(|| len(v).map(|l| l / width))).map(|v| v.clamp(0.1, 1000.0));
    let count = |k: &str| d.attr_u32(k).unwrap_or(0).min(8) as usize;
    let gap = long("draw:distance").unwrap_or(1.0);
    let mut pattern = vec![(long("draw:dots1-length").unwrap_or(1.0), gap); count("draw:dots1")];
    pattern.extend(vec![(long("draw:dots2-length").unwrap_or(1.0), gap); count("draw:dots2")]);
    if pattern.is_empty() {
        return None;
    }
    let flat: Vec<f64> = pattern.iter().flat_map(|(a, b)| [*a, *b]).collect();
    let near = |p: &Vec<f64>| p.len() == flat.len() && p.iter().zip(&flat).all(|(a, b)| (a - b).abs() < 0.02);
    let named = Dash::PRESETS.iter().map(|n| Dash::Preset { name: (*n).into() }).find(|d| near(&d.pattern()));
    Some(named.unwrap_or(Dash::Custom { pattern }))
}

/// A size may be a share of the one it builds on.
pub(super) fn size(c: &Chain) -> f64 {
    let mut share = 1.0;
    for s in &c.0 {
        let Some(v) = s.child("style:text-properties").and_then(|p| p.attr("fo:font-size")) else { continue };
        if let Some(l) = len(v) {
            return (l * share).clamp(1.0, 4000.0);
        }
        share *= percent(v).unwrap_or(1.0);
    }
    (18.0 * share).clamp(1.0, 4000.0)
}

fn underline(c: &Chain) -> Option<String> {
    let style = c.text("style:text-underline-style").filter(|s| *s != "none")?;
    let heavy = matches!(c.text("style:text-underline-width"), Some("bold" | "thick"));
    let double = c.text("style:text-underline-type") == Some("double");
    let name = match (style, heavy) {
        ("solid", true) => "heavy",
        ("solid", false) if double => "dbl",
        ("wave", _) if double => "wavyDbl",
        ("dotted", true) => "dottedHeavy",
        ("dotted", false) => "dotted",
        ("dash", true) => "dashHeavy",
        ("dash", false) => "dash",
        ("long-dash", true) => "dashLongHeavy",
        ("long-dash", false) => "dashLong",
        ("dot-dash", true) => "dotDashHeavy",
        ("dot-dash", false) => "dotDash",
        ("dot-dot-dash", true) => "dotDotDashHeavy",
        ("dot-dot-dash", false) => "dotDotDash",
        ("wave", true) => "wavyHeavy",
        ("wave", false) => "wavy",
        _ => "sng",
    };
    Some(name.into())
}

fn baseline(s: &str) -> Option<f64> {
    let first = s.split_whitespace().next()?;
    match first {
        "super" => Some(0.3),
        "sub" => Some(-0.25),
        _ => percent(first).filter(|v| *v != 0.0).map(|v| v.clamp(-1.0, 1.0)),
    }
}

fn spacing(s: Option<&str>) -> Option<Spacing> {
    let s = s?;
    percent(s).map(Spacing::Pct).or_else(|| len(s).map(Spacing::Pts))
}

/// A paragraph's own formatting, all of it said but for its bullet.
pub(super) fn para_props(c: &Chain) -> ParaProps {
    let length = |k: &str| c.para(k).and_then(len);
    let rtl = c.para("style:writing-mode").is_some_and(|m| m.starts_with("rl"));
    let left = length("fo:margin-left").unwrap_or(0.0);
    let stops = c.0.iter().find_map(|s| s.child("style:paragraph-properties")?.child("style:tab-stops"));
    let tabs: Vec<TabStop> = stops
        .into_iter()
        .flat_map(|t| t.children("style:tab-stop"))
        .filter_map(|t| {
            let align = match t.attr("style:type") {
                Some("center") => "ctr",
                Some("right") => "r",
                Some("char") => "dec",
                _ => "l",
            };
            Some(TabStop { pos: len(t.attr("style:position")?)? + left, align: align.into() })
        })
        .take(256)
        .collect();
    ParaProps {
        align: Some(match c.para("fo:text-align") {
            Some("center") => Align::Center,
            Some("end") => {
                if rtl {
                    Align::Left
                } else {
                    Align::Right
                }
            }
            Some("right") => Align::Right,
            Some("justify") => Align::Justify,
            Some("start") | None if rtl => Align::Right,
            _ => Align::Left,
        }),
        margin_left: Some(left),
        margin_right: length("fo:margin-right").filter(|v| *v != 0.0),
        indent: Some(length("fo:text-indent").unwrap_or(0.0)),
        line_spacing: spacing(c.para("fo:line-height").filter(|v| *v != "normal")).or(Some(Spacing::Pct(1.0))),
        space_before: Some(Spacing::Pts(length("fo:margin-top").unwrap_or(0.0))),
        space_after: Some(Spacing::Pts(length("fo:margin-bottom").unwrap_or(0.0))),
        tabs: (!tabs.is_empty()).then_some(tabs),
        rtl: rtl.then_some(true),
        ..Default::default()
    }
}

/// How text sits in its box.
/// `frame`: a frame's text, which stays in the frame unless this grows sideways. Only in other
/// shapes does `fo:wrap-option` count.
pub(super) fn body_props(c: &Chain, grows: bool, frame: bool) -> BodyProps {
    let on = |k: &str| c.graphic(k).map(|v| v == "true");
    let side = |k: &str, all: f64| Some(c.graphic_len(k).or_else(|| c.graphic_len("fo:padding")).unwrap_or(all).clamp(0.0, 4000.0));
    let shrinks = c.graphic("draw:fit-to-size") == Some("shrink-to-fit") || on("style:shrink-to-fit") == Some(true);
    let wrap = (frame || c.graphic("fo:wrap-option") != Some("no-wrap")) && on("draw:auto-grow-width") != Some(true);
    let columns = c.0.iter().find_map(|s| s.child("style:graphic-properties")?.child("style:columns"));
    BodyProps {
        inset_l: side("fo:padding-left", 7.2),
        inset_t: side("fo:padding-top", 3.6),
        inset_r: side("fo:padding-right", 7.2),
        inset_b: side("fo:padding-bottom", 3.6),
        anchor: Some(anchor(c.graphic("draw:textarea-vertical-align"))),
        anchor_ctr: (c.graphic("draw:textarea-horizontal-align") == Some("center")).then_some(true),
        wrap: Some(wrap),
        autofit: Some(if shrinks {
            let (font_scale, line_reduction) = own_value(c.graphic("deckcraft:shrink")).unwrap_or((None, 0.0));
            AutoFit::Shrink { font_scale, line_reduction }
        } else if on("draw:auto-grow-height").unwrap_or(grows) {
            AutoFit::Shape
        } else {
            AutoFit::None
        }),
        vert: match c.graphic("style:writing-mode") {
            Some("tb-rl" | "tb") => Some(TextDir::Vertical),
            Some("bt-lr") => Some(TextDir::Vertical270),
            _ => None,
        },
        columns: columns.and_then(|e| e.attr_u32("fo:column-count")).filter(|n| (2..=16).contains(n)),
        col_spacing: columns.and_then(|e| e.attr("fo:column-gap")).and_then(len),
        ..Default::default()
    }
}

pub(super) fn anchor(a: Option<&str>) -> Anchor {
    match a {
        Some("middle") => Anchor::Middle,
        Some("bottom") => Anchor::Bottom,
        Some("justify") => Anchor::Justified,
        _ => Anchor::Top,
    }
}
