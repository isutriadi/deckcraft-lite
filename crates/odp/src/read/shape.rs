//! Shapes: the drawing elements, each as the shape of the model it is.

use craft_xml::El;
use deckcraft_geom::{Affine, BezPath, KurboShape, Point, Rect, preset};
use deckcraft_model::chart::Chart;
use deckcraft_model::style::PictureFill;
use deckcraft_model::text::Action;
use deckcraft_model::{CustomPath, Fill, Geom, InkStroke, MediaClip, MediaId, PhType, Placeholder, Shape, ShapeId, ShapeKind, Xfrm};

use super::Reader;
use super::look::{body_props, own_value};
use super::path;
use super::styles::{Chain, Part, len, percent};
use super::text::Base;
use crate::names::SHAPES;

/// Most shapes of a presentation.
const MAX_SHAPES: usize = 200_000;

impl<'a> Reader<'a> {
    /// The shapes of a page, master page or group.
    pub(super) fn shapes(&mut self, e: &'a El, part: Part, depth: usize, out: &mut Vec<Shape>) {
        if depth > 32 {
            return;
        }
        for c in e.elements() {
            if self.count >= MAX_SHAPES {
                return;
            }
            if c.name == "draw:a" {
                // A link around the shapes it is on.
                let from = out.len();
                self.shapes(c, part, depth + 1, out);
                let link = self.link(c.attr("xlink:href"), None);
                for s in out.iter_mut().skip(from).filter(|s| s.click.is_none()) {
                    s.click.clone_from(&link);
                }
            } else if let Some(s) = self.shape(c, part, depth) {
                out.push(s);
            }
        }
    }

    pub(super) fn shape(&mut self, e: &'a El, part: Part, depth: usize) -> Option<Shape> {
        let mut s = match e.name.as_str() {
            "draw:frame" => self.frame(e, part)?,
            "draw:custom-shape" => self.custom(e, part)?,
            "draw:g" => self.group(e, part, depth)?,
            "draw:line" | "draw:measure" | "draw:connector" => self.straight(e, part)?,
            "draw:rect" | "draw:caption" | "draw:circle" | "draw:ellipse" => {
                let round = e.has_attr("draw:corner-radius") && e.attr("draw:corner-radius").and_then(len).is_some_and(|r| r > 0.0);
                let name = if matches!(e.local(), "circle" | "ellipse") {
                    "ellipse"
                } else if round {
                    "roundRect"
                } else {
                    "rect"
                };
                let x = place(e)?;
                self.drawn(e, part, x, Geom::preset(name))
            }
            "draw:path" | "draw:polygon" | "draw:polyline" | "draw:regular-polygon" => {
                let x = place(e)?;
                let geom = freeform(e, &x)?;
                self.drawn(e, part, x, geom)
            }
            _ => return None,
        };
        self.count += 1;
        s.id = ShapeId(self.p.alloc_id()?);
        s.name = e.attr("draw:name").unwrap_or_default().chars().take(1000).collect();
        s.hidden = e.attr("draw:display") == Some("none");
        s.title = e.child_text("svg:title").map(|t| t.into_owned()).unwrap_or_default();
        s.descr = e.child_text("svg:desc").map(|t| t.into_owned()).unwrap_or_default();
        s.click = e.child("office:event-listeners").and_then(|l| self.click(l));
        for id in [e.attr("xml:id"), e.attr("draw:id")].into_iter().flatten() {
            self.ids.insert(id.to_string(), s.id);
        }
        Some(s)
    }

    fn click(&self, listeners: &El) -> Option<deckcraft_model::text::Hyperlink> {
        let l = listeners.children("presentation:event-listener").find(|l| l.attr("script:event-name").is_none_or(|n| n.ends_with("click")))?;
        let action = match l.attr("presentation:action")? {
            "next-page" => Action::NextSlide,
            "previous-page" => Action::PreviousSlide,
            "first-page" => Action::FirstSlide,
            "last-page" => Action::LastSlide,
            "stop" => Action::EndShow,
            "show" => return self.link(l.attr("xlink:href"), None),
            _ => return None,
        };
        let mut link = self.link(Some("https://x/"), None)?;
        link.action = action;
        Some(link)
    }

    /// The graphic style of an element, by either of the names it may have.
    pub(super) fn graphic(&self, e: &El, part: Part) -> Chain<'a> {
        match e.attr("presentation:style-name") {
            Some(n) => self.styles.chain(part, "presentation", Some(n)),
            None => self.styles.chain(part, "graphic", e.attr("draw:style-name")),
        }
    }

    /// Fill, line and shadow, which every shape has the same way.
    fn dress(&mut self, s: &mut Shape, c: &Chain<'a>, part: Part, drawn: bool) {
        let plain = drawn.then_some(Fill::None);
        s.fill = self.fill(c, part, plain).filter(|f| *f != Fill::None);
        s.line = Some(self.line(c, part, drawn)).filter(|l| l.fill != Some(Fill::None));
        s.effects = self.effects(c);
        s.locked = c.graphic("style:protect").is_some_and(|p| p.contains("position"));
    }

    /// Text into `s`, when there is any.
    fn write(&mut self, s: &mut Shape, e: &'a El, c: &Chain<'a>, base: Base<'a>, grows: bool) {
        let mut text = self.text(e, &base);
        text.body = body_props(c, grows, e.name == "draw:text-box");
        s.text = Some(text);
    }

    /// A shape with an outline of its own and text in it.
    fn drawn(&mut self, e: &'a El, part: Part, x: Xfrm, geom: Geom) -> Shape {
        let c = self.graphic(e, part);
        let mut s = Shape { xfrm: Some(x), geom, ..Default::default() };
        self.dress(&mut s, &c, part, true);
        self.write(&mut s, e, &c, Base { part, shape: self.text_base(e, &c, part), outline: None }, false);
        if s.text.as_ref().is_some_and(|t| t.paragraphs.is_empty()) {
            s.text = Some(Default::default());
        }
        s
    }

    /// What a shape's text builds on: `draw:text-style-name`, then the shape's own style.
    fn text_base(&self, e: &El, c: &Chain<'a>, part: Part) -> Chain<'a> {
        let mut own = self.styles.chain(part, "paragraph", e.attr("draw:text-style-name"));
        own.0.retain(|s| s.name != "style:default-style");
        own.over(c)
    }

    fn custom(&mut self, e: &'a El, part: Part) -> Option<Shape> {
        let mut x = place(e)?;
        let g = e.child("draw:enhanced-geometry");
        let on = |k: &str| g.and_then(|g| g.attr(k)) == Some("true");
        (x.flip_h, x.flip_v) = (x.flip_h ^ on("draw:mirror-horizontal"), x.flip_v ^ on("draw:mirror-vertical"));
        // As written: a shape that is mirrored one way turns against the direction it says.
        if x.flip_h != x.flip_v {
            x.rot = -x.rot;
        }
        let geom = g.and_then(|g| geometry(g, &x)).unwrap_or_default();
        let mut s = self.drawn(e, part, x, geom);
        if let Some((start, end)) = g.and_then(|g| own_value(g.attr("deckcraft:connects"))) {
            s.kind = ShapeKind::Connector { start, end };
        }
        Some(s)
    }

    fn straight(&mut self, e: &'a El, part: Part) -> Option<Shape> {
        let of = |k: &str| e.attr(k).and_then(len);
        let (p, q) = (Point::new(of("svg:x1")?, of("svg:y1")?), Point::new(of("svg:x2")?, of("svg:y2")?));
        let mut x = Xfrm::new(p.x.min(q.x), p.y.min(q.y), (q.x - p.x).abs(), (q.y - p.y).abs());
        (x.flip_h, x.flip_v) = (q.x < p.x, q.y < p.y);
        let connector = e.name == "draw:connector";
        let name = match e.attr("draw:type") {
            _ if !connector => "line",
            Some("line") => "straightConnector1",
            Some("curve") => "curvedConnector3",
            _ => "bentConnector3",
        };
        let mut s = self.drawn(e, part, x, Geom::preset(name));
        s.fill = None;
        if s.text.as_ref().is_some_and(|t| t.paragraphs.iter().all(|p| p.runs.is_empty())) {
            s.text = None;
        }
        if connector {
            let (start, end) = own_value(e.attr("deckcraft:connects")).unwrap_or((None, None));
            s.kind = ShapeKind::Connector { start, end };
        }
        Some(s)
    }

    fn group(&mut self, e: &'a El, part: Part, depth: usize) -> Option<Shape> {
        if let Some((x, strokes)) = own_value::<(Xfrm, Vec<InkStroke>)>(e.attr("deckcraft:ink")).filter(|(x, _)| x.is_finite()) {
            return Some(Shape { xfrm: Some(x), kind: ShapeKind::Ink { strokes }, ..Default::default() });
        }
        let mut children = vec![];
        self.shapes(e, part, depth + 1, &mut children);
        let all = children.iter().filter_map(|c| c.xfrm).map(|x| x.bounds()).reduce(|a, b| a.union(b))?;
        let x = Xfrm::new(all.x0, all.y0, all.width(), all.height());
        Some(Shape { xfrm: Some(x), kind: ShapeKind::Group { children, child: x }, ..Default::default() })
    }

    fn frame(&mut self, e: &'a El, part: Part) -> Option<Shape> {
        let x = place(e)?;
        let c = self.graphic(e, part);
        let mut s = Shape { xfrm: Some(x), ..Default::default() };
        self.dress(&mut s, &c, part, false);
        s.ph = own_placeholder(e).or_else(|| of_class(e.attr("presentation:class")?));
        // A master page's own title and text are the layouts' affair, not something it shows.
        if part == Part::Masters && s.ph.is_some() && !self.footers {
            return None;
        }
        if let Some(chart) = own_value::<Chart>(e.attr("deckcraft:chart")) {
            s.kind = ShapeKind::Chart(Box::new(chart));
            return Some(s);
        }
        for body in e.elements() {
            match body.name.as_str() {
                "draw:text-box" => {
                    let class = e.attr("presentation:class");
                    let outline = (class == Some("outline")).then(|| self.master.clone());
                    let base = Base { part, shape: self.text_base(e, &c, part), outline };
                    self.write(&mut s, body, &c, base, class.is_none());
                    s.text_box = s.ph.is_none();
                    return Some(s);
                }
                "table:table" => {
                    let t = self.table(body, part, &x)?;
                    s.xfrm = Some(Xfrm { w: t.width(), h: t.height(), ..x });
                    s.kind = ShapeKind::Table(t);
                    (s.fill, s.line, s.effects) = (None, None, None);
                    return Some(s);
                }
                "draw:object" | "draw:object-ole" => {
                    if let Some(chart) = body.attr("xlink:href").and_then(|h| self.chart(h)) {
                        s.kind = ShapeKind::Chart(Box::new(chart));
                        (s.fill, s.line, s.effects) = (None, None, None);
                        return Some(s);
                    }
                }
                "draw:plugin" => {
                    let media = self.media(body.attr("xlink:href")?)?;
                    let poster = e.child("draw:image").and_then(|i| i.attr("xlink:href")).and_then(|h| self.media(h));
                    let kind = self.p.media(media).map(|m| m.content_type.clone()).unwrap_or_default();
                    let clip = own_value::<MediaClip>(e.attr("deckcraft:clip"));
                    let clip = clip.unwrap_or_else(|| MediaClip { video: !kind.starts_with("audio/"), volume: 1.0, ..Default::default() });
                    s.kind = ShapeKind::Media(MediaClip { media, poster, ..clip });
                    return Some(s);
                }
                "draw:image" => {
                    // The same picture can follow in a form that every program can draw.
                    let href = |i: &El| i.attr("xlink:href").map(str::to_string);
                    let plain = e.children("draw:image").filter_map(href).find(|h| !is_vector(h));
                    if let Some(media) = plain.or_else(|| href(body)).and_then(|h| self.media(&h)) {
                        self.picture(&mut s, e, &c, media);
                        return Some(s);
                    }
                }
                _ => {}
            }
        }
        // Something that is not known here: its place is kept, so that it is seen to be missing.
        s.ph.is_some().then_some(s)
    }

    fn picture(&mut self, s: &mut Shape, e: &El, c: &Chain<'a>, media: MediaId) {
        let mut f = PictureFill { media, ..Default::default() };
        f.crop = own_value(e.attr("deckcraft:crop")).or_else(|| self.crop(c.graphic("fo:clip")?, media)).unwrap_or_default();
        f.alpha = c.graphic("draw:image-opacity").and_then(percent).filter(|a| *a < 1.0).map(|a| a.max(0.0));
        f.adjust.brightness = c.graphic("draw:luminance").and_then(percent).unwrap_or(0.0).clamp(-1.0, 1.0);
        f.adjust.contrast = c.graphic("draw:contrast").and_then(percent).unwrap_or(0.0).clamp(-1.0, 1.0);
        f.adjust.grayscale = c.graphic("draw:color-mode") == Some("greyscale");
        if let (Some(m), Some(x)) = (c.graphic("style:mirror"), &mut s.xfrm) {
            x.flip_h ^= m.contains("horizontal");
            x.flip_v ^= m.contains("vertical");
        }
        if let Some(g) = own_value::<Geom>(e.attr("deckcraft:outline")) {
            s.geom = g;
        }
        s.kind = ShapeKind::Picture { fill: f };
    }

    /// `rect(top, right, bottom, left)` as shares of the picture's own size.
    fn crop(&self, clip: &str, media: MediaId) -> Option<[f64; 4]> {
        let inner = clip.trim().strip_prefix("rect(")?.strip_suffix(')')?;
        let cut: Vec<f64> = inner.split([',', ' ']).filter(|v| !v.is_empty()).map(|v| len(v).unwrap_or(0.0)).collect();
        let [t, r, b, l] = cut[..] else { return None };
        if cut.iter().all(|v| v.abs() < 0.01) {
            return None;
        }
        let data = &self.p.media(media)?.data;
        let img = deckcraft_render::decode_image(data)?;
        let (dx, dy) = deckcraft_render::image_dpi(data).unwrap_or((96.0, 96.0));
        let (w, h) = (f64::from(img.width()) * 72.0 / dx, f64::from(img.height()) * 72.0 / dy);
        Some([l / w, t / h, r / w, b / h].map(|v| v.clamp(-10.0, 0.99)))
    }
}

/// `body 1`: the placeholder a slide's shape is, by what DeckCraft wrote.
fn own_placeholder(e: &El) -> Option<Placeholder> {
    let (kind, idx) = e.attr("deckcraft:placeholder")?.split_once(' ')?;
    Some(Placeholder { kind: PhType::from_xml(kind), idx: idx.parse().ok()?, ..Default::default() })
}

/// The placeholder of a frame that another program wrote, by its class; which one of its kind it is
/// comes from the layout.
fn of_class(class: &str) -> Option<Placeholder> {
    let kind = match class {
        "title" => PhType::Title,
        "subtitle" => PhType::SubTitle,
        "outline" => PhType::Body,
        "date-time" => PhType::Date,
        "footer" => PhType::Footer,
        "page-number" => PhType::SlideNum,
        "header" => PhType::Header,
        _ => return None,
    };
    Some(Placeholder { kind, ..Default::default() })
}

fn is_vector(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    ["svg", "svm", "emf", "wmf", "eps", "pdf"].contains(&end.as_str())
}

/// The box of an element, turned as its transform says.
fn place(e: &El) -> Option<Xfrm> {
    let of = |k: &str| e.attr(k).and_then(len);
    let mut r = Rect::new(0.0, 0.0, of("svg:width").unwrap_or(0.0).abs(), of("svg:height").unwrap_or(0.0).abs());
    if e.name == "draw:circle" || e.name == "draw:ellipse" {
        let (rx, ry) = (of("svg:rx").or(of("svg:r")), of("svg:ry").or(of("svg:r")));
        if let (Some(rx), Some(ry), Some(cx), Some(cy)) = (rx, ry, of("svg:cx"), of("svg:cy")) {
            return Some(Xfrm::new(cx - rx, cy - ry, rx * 2.0, ry * 2.0));
        }
    }
    r = r + deckcraft_geom::Vec2::new(of("svg:x").unwrap_or(0.0), of("svg:y").unwrap_or(0.0));
    let m = e.attr("draw:transform").map_or(Affine::IDENTITY, transform);
    if m == Affine::IDENTITY {
        return Some(Xfrm::new(r.x0, r.y0, r.width(), r.height()));
    }
    let x = Xfrm::from_affine(r, m).unwrap_or_else(|| {
        let b = m.transform_rect_bbox(r);
        Xfrm::new(b.x0, b.y0, b.width(), b.height())
    });
    x.is_finite().then_some(x)
}

/// `rotate (…) translate (… …)`: each done after the one before it.
fn transform(s: &str) -> Affine {
    let mut m = Affine::IDENTITY;
    for part in s.split(')') {
        let Some((name, args)) = part.split_once('(') else { continue };
        let v: Vec<f64> = args.split([' ', ',']).filter(|a| !a.is_empty()).map(|a| len(a).or_else(|| a.parse().ok()).unwrap_or(0.0)).collect();
        let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
        let one = match name.trim() {
            // Against the clock.
            "rotate" => Affine::rotate(-at(0)),
            "translate" => Affine::translate((at(0), at(1))),
            "scale" => Affine::scale_non_uniform(at(0), v.get(1).copied().unwrap_or(at(0))),
            "skewX" => Affine::skew(-at(0).tan(), 0.0),
            "skewY" => Affine::skew(0.0, -at(0).tan()),
            "matrix" => Affine::new([at(0), at(1), at(2), at(3), at(4), at(5)]),
            _ => continue,
        };
        m = one * m;
    }
    if m.is_finite() { m } else { Affine::IDENTITY }
}

fn known(name: &str) -> bool {
    preset::build(name, 100.0, 100.0, &[]).is_some()
}

fn geometry(g: &El, x: &Xfrm) -> Option<Geom> {
    let kind = g.attr("draw:type").unwrap_or("non-primitive");
    let modifiers: Vec<f64> = g.attr("draw:modifiers").unwrap_or_default().split_whitespace().take(64).filter_map(|v| v.parse().ok()).collect();
    if let Some(name) = kind.strip_prefix("ooxml-").filter(|n| known(n)) {
        return Some(Geom::Preset { name: name.into(), adj: modifiers });
    }
    if let Some((_, name)) = SHAPES.iter().find(|(k, _)| *k == kind).filter(|(_, n)| known(n)) {
        match modifiers[..] {
            [] => return Some(Geom::preset(name)),
            // The corner's size, in the coordinates of the shape.
            [r] if *name == "roundRect" => {
                return Some(Geom::Preset { name: (*name).into(), adj: vec![(r / 21600.0 * 100_000.0).clamp(0.0, 50_000.0)] });
            }
            _ => {}
        }
        // A shape that was adjusted is drawn by its own path, as the adjustments are not ours.
        return Some(path::outline(g, x.w, x.h).map_or_else(|| Geom::preset(name), |paths| Geom::Custom { paths }));
    }
    path::outline(g, x.w, x.h).map(|paths| Geom::Custom { paths })
}

/// A path or polygon in the coordinates of its view box.
fn freeform(e: &El, x: &Xfrm) -> Option<Geom> {
    let mut p = BezPath::new();
    if e.name == "draw:regular-polygon" {
        let n = e.attr_u32("draw:corners").unwrap_or(5).clamp(3, 100);
        let inner = if e.attr("draw:concave") == Some("true") { 1.0 - e.attr("draw:sharpness").and_then(percent).unwrap_or(0.5) } else { 1.0 };
        let steps = if inner < 1.0 { n * 2 } else { n };
        for i in 0..steps {
            let a = f64::from(i) / f64::from(steps) * std::f64::consts::TAU;
            let r = if inner < 1.0 && i % 2 == 1 { inner } else { 1.0 };
            let q = Point::new((1.0 + r * a.sin()) * x.w / 2.0, (1.0 - r * a.cos()) * x.h / 2.0);
            if i == 0 { p.move_to(q) } else { p.line_to(q) }
        }
        p.close_path();
    } else if let Some(points) = e.attr("draw:points") {
        let v: Vec<f64> = points.split([' ', ',']).filter_map(|v| v.parse().ok()).collect();
        for (i, &[a, b]) in v.as_chunks::<2>().0.iter().enumerate() {
            if i == 0 { p.move_to((a, b)) } else { p.line_to((a, b)) }
        }
        if e.name == "draw:polygon" && !p.elements().is_empty() {
            p.close_path();
        }
    } else {
        p = BezPath::from_svg(e.attr("svg:d")?).ok()?;
    }
    if p.elements().is_empty() || !p.is_finite() {
        return None;
    }
    let view: Vec<f64> = e.attr("svg:viewBox").unwrap_or_default().split_whitespace().filter_map(|v| v.parse().ok()).collect();
    let (left, top, w, h) = match view[..] {
        [a, b, w, h] if w > 0.0 && h > 0.0 => (a, b, w, h),
        _ => {
            let b = p.bounding_box();
            (b.x0, b.y0, b.width().max(0.1), b.height().max(0.1))
        }
    };
    p.apply_affine(Affine::translate((-left, -top)));
    let closed = p.elements().iter().any(|e| matches!(e, deckcraft_geom::PathEl::ClosePath));
    let fill = if closed { preset::FillMode::Norm } else { preset::FillMode::None };
    Some(Geom::Custom { paths: vec![CustomPath { w, h, d: path::spaced(&p), fill, stroke: true }] })
}
