//! Shapes: text boxes, custom shapes, lines, groups, pictures, clips and what else a slide holds.

use deckcraft_geom::preset::FillMode;
use deckcraft_geom::{Affine, BezPath, PathEl, Point, Rect, group_child_affine};
use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::style::PictureFill;
use deckcraft_model::text::{Action, TextBody};
use deckcraft_model::{
    Chart, ColorRef, Fill, Geom, InkStroke, Line, MediaClip, MediaId, PhType, Shape, ShapeKind, Xfrm, ink_pressure_is_legacy, ink_sample_width,
};

use super::look::{self, place};
use super::{Out, Props, num, pct, pt};

/// Units of a custom shape's own coordinates in a point: hundredths of a millimetre, since a shape
/// of a preset's type may have its text placed in that unit whatever its view box is.
const FINE: f64 = 2540.0 / 72.0;

/// The presentation class of a placeholder that holds text.
fn class(k: PhType) -> Option<&'static str> {
    Some(match k {
        PhType::Title | PhType::CtrTitle => "title",
        PhType::SubTitle => "subtitle",
        PhType::Body | PhType::Obj => "outline",
        _ => return None,
    })
}

fn empty(t: Option<&TextBody>) -> bool {
    t.is_none_or(|t| t.paragraphs.iter().all(|p| p.runs.is_empty()))
}

impl Out<'_> {
    pub(super) fn shapes(&mut self, ctx: &Ctx, list: &[Shape]) {
        for s in list {
            self.shape(ctx, s, resolve::xfrm(ctx, s), 0);
        }
    }

    fn shape(&mut self, ctx: &Ctx, s: &Shape, x: Xfrm, depth: usize) {
        if depth > 32 || !x.is_finite() {
            return;
        }
        match &s.kind {
            ShapeKind::Group { children, child } => self.group(ctx, s, &x, children, child, depth),
            ShapeKind::Picture { fill } => self.picture(ctx, s, &x, fill),
            ShapeKind::Media(m) => self.clip(ctx, s, &x, m),
            ShapeKind::Ink { strokes } => self.ink(ctx, s, &x, strokes),
            ShapeKind::Table(t) => {
                self.frame(s, &x, None, None);
                self.table(ctx, t);
                self.about(s, true);
                self.close_raw();
            }
            ShapeKind::Chart(c) => {
                let mut own = Props::default();
                if let Some(c) = Self::own(&Chart { raw: None, verbatim: false, kept: Default::default(), ..c.as_ref().clone() }) {
                    own.put("deckcraft:chart", c);
                }
                self.frame(s, &x, None, Some(own));
                self.chart(ctx, c, &x);
                self.about(s, true);
                self.close_raw();
            }
            ShapeKind::Model3d { poster, .. } => self.stand_in(ctx, s, &x, *poster),
            ShapeKind::Opaque { preview, label, .. } => {
                if preview.is_some() {
                    self.stand_in(ctx, s, &x, *preview);
                } else {
                    let text = TextBody::from_text(label);
                    let plain = Shape {
                        kind: ShapeKind::Shape,
                        text: Some(text),
                        line: Some(Line::solid(ColorRef::rgb(deckcraft_model::Rgba::BLACK), 0.75)),
                        ..s.clone()
                    };
                    self.custom(ctx, &plain, &x);
                }
            }
            ShapeKind::Shape | ShapeKind::Connector { .. } => {
                let preset = s.geom.preset_name().unwrap_or("");
                if preset == "line" || preset == "straightConnector1" {
                    self.straight(ctx, s, &x);
                } else if matches!(s.kind, ShapeKind::Shape) && preset == "rect" && (s.text_box || s.ph.is_some()) {
                    self.text_box(ctx, s, &x);
                } else {
                    self.custom(ctx, s, &x);
                }
            }
        }
    }

    /// What every shape's element starts with: its name, id, place, and what only DeckCraft reads.
    fn head(&self, s: &Shape, at: &Props) -> Props {
        let mut a = Props::default();
        a.put("draw:name", &s.name);
        if self.on_master {
            a.put("draw:layer", "backgroundobjects");
        } else {
            a.put("draw:layer", "layout");
            if s.id.0 != 0 {
                a.put("xml:id", format!("s{}", s.id)).put("draw:id", format!("s{}", s.id));
            }
            if let Some(p) = &s.ph {
                a.put("deckcraft:placeholder", format!("{} {}", p.kind.xml(), p.idx));
            }
        }
        if s.hidden {
            a.put("draw:display", "none");
        }
        a.attrs.push_str(&at.attrs);
        a
    }

    fn open(&mut self, name: &str, a: &Props, style: Option<&str>) {
        // The style's name comes first, as it is read before the box.
        let attrs = style.map(|s| format!(" draw:style-name=\"{s}\"")).unwrap_or_default();
        self.open_raw(name, &format!("{attrs}{}", a.attrs));
    }

    fn open_raw(&mut self, name: &str, attrs: &str) {
        // `attrs` is escaped already, so it can only go in as it is.
        self.w.raw(&format!("<{name}{attrs}>"));
        self.opened.push(format!("</{name}>"));
    }

    pub(super) fn close_raw(&mut self) {
        if let Some(end) = self.opened.pop() {
            self.w.raw(&end);
        }
    }

    /// The title and description for those who cannot see the shape, and what a click on it does.
    fn about(&mut self, s: &Shape, listeners_first: bool) {
        if listeners_first {
            self.click(s);
        }
        if !s.title.is_empty() {
            self.w.leaf("svg:title", &[], &s.title);
        }
        if !s.descr.is_empty() {
            self.w.leaf("svg:desc", &[], &s.descr);
        }
        if !listeners_first {
            self.click(s);
        }
    }

    fn click(&mut self, s: &Shape) {
        let Some(h) = &s.click else { return };
        let action = match &h.action {
            Action::NextSlide => "next-page",
            Action::PreviousSlide => "previous-page",
            Action::FirstSlide => "first-page",
            Action::LastSlide => "last-page",
            Action::EndShow => "stop",
            _ => "show",
        };
        let href = self.href(h);
        if action == "show" && href.is_none() {
            return;
        }
        self.w.open("office:event-listeners", &[]);
        let mut tag = self.w.tag("presentation:event-listener").attr("script:event-name", "dom:click").attr("presentation:action", action);
        if action == "show" {
            tag = tag.attr_opt("xlink:href", href).attr("xlink:type", "simple").attr("xlink:show", "embed").attr("xlink:actuate", "onRequest");
        }
        tag.empty();
        self.w.close();
    }

    /// Opens a frame. Its box says all a table, chart or picture needs of a style but `style`.
    fn frame(&mut self, s: &Shape, x: &Xfrm, style: Option<&str>, extra: Option<Props>) {
        let mut a = self.head(s, &place(x));
        if let Some(e) = extra {
            a.attrs.push_str(&e.attrs);
        }
        self.open("draw:frame", &a, style);
    }

    fn text_box(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm) {
        let mut g = self.graphic(ctx, s);
        let b = resolve::body(ctx, s);
        look::body(&b, &mut g);
        let mut a = self.head(s, &place(x));
        let kind = s.ph_type().and_then(class);
        if let Some(c) = kind {
            let parent = format!("{}-{}", self.page_master, if c == "outline" { "outline1" } else { c });
            let name = self.style("pr", "presentation", Some(&parent), "", &g.element("style:graphic-properties"));
            a.put("presentation:style-name", name).put("presentation:class", c);
            if empty(s.text.as_ref()) {
                a.put("presentation:placeholder", true);
            } else {
                a.put("presentation:user-transformed", true);
            }
            self.open("draw:frame", &a, None);
        } else {
            let name = self.style("gr", "graphic", None, "", &g.element("style:graphic-properties"));
            self.open("draw:frame", &a, Some(&name));
        }
        self.w.open("draw:text-box", &[]);
        if let Some(t) = s.text.as_ref().filter(|t| kind.is_none() || !empty(Some(t))) {
            self.text(ctx, s, t);
        }
        self.w.close();
        self.about(s, true);
        self.close_raw();
    }

    fn graphic_style(&mut self, ctx: &Ctx, s: &Shape, more: impl FnOnce(&mut Props)) -> String {
        let mut g = self.graphic(ctx, s);
        more(&mut g);
        self.style("gr", "graphic", None, "", &g.element("style:graphic-properties"))
    }

    /// A shape of any outline, its path written out.
    fn custom(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm) {
        let b = resolve::body(ctx, s);
        let style = self.graphic_style(ctx, s, |g| look::body(&b, g));
        // Other programs turn a shape that is mirrored one way against the direction it says.
        let at = if x.flip_h == x.flip_v { *x } else { Xfrm { rot: -x.rot, ..*x } };
        let a = self.head(s, &place(&at));
        self.open("draw:custom-shape", &a, Some(&style));
        self.about(s, false);
        if let Some(t) = &s.text {
            self.text(ctx, s, t);
        }
        let g = deckcraft_render::shape_geometry(s, x.w, x.h);
        let mut e = Props::default();
        e.put("svg:viewBox", format!("0 0 {} {}", (x.w * FINE).round().max(1.0), (x.h * FINE).round().max(1.0)));
        let t = g.text_rect;
        let corners = [t.x0, t.y0, t.x1, t.y1].map(|v| (v * FINE).round().to_string());
        e.put("draw:text-areas", corners.join(" "));
        if x.flip_h {
            e.put("draw:mirror-horizontal", true);
        }
        if x.flip_v {
            e.put("draw:mirror-vertical", true);
        }
        match &s.geom {
            Geom::Preset { name, adj } => {
                e.put("draw:type", format!("ooxml-{name}"));
                if !adj.is_empty() {
                    e.put("draw:modifiers", adj.iter().map(|v| num(*v).to_string()).collect::<Vec<_>>().join(" "));
                }
            }
            Geom::Custom { .. } => {
                e.put("draw:type", "non-primitive");
            }
        }
        let mut path = String::new();
        for p in &g.paths {
            enhanced(&p.path, &mut path);
            if p.fill == FillMode::None {
                path.push_str("F ");
            }
            if !p.stroke {
                path.push_str("S ");
            }
            path.push_str("N ");
        }
        e.put("draw:enhanced-path", path.trim_end());
        if let ShapeKind::Connector { start, end } = &s.kind
            && let Some(own) = Self::own(&(start, end))
        {
            e.put("deckcraft:connects", own);
        }
        let xml = e.element("draw:enhanced-geometry");
        self.w.raw(&xml);
        self.close_raw();
    }

    fn straight(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm) {
        let style = self.graphic_style(ctx, s, |_| {});
        let m = x.affine();
        let (p, q) = (m * Point::ORIGIN, m * Point::new(x.w, x.h));
        let mut at = Props::default();
        at.put("svg:x1", pt(p.x)).put("svg:y1", pt(p.y)).put("svg:x2", pt(q.x)).put("svg:y2", pt(q.y));
        let mut a = self.head(s, &at);
        if let ShapeKind::Connector { start, end } = &s.kind {
            a.put("draw:type", "line");
            if let Some(own) = Self::own(&(start, end)) {
                a.put("deckcraft:connects", own);
            }
            self.open("draw:connector", &a, Some(&style));
        } else {
            self.open("draw:line", &a, Some(&style));
        }
        self.about(s, false);
        if let Some(t) = s.text.as_ref().filter(|t| !empty(Some(t))) {
            self.text(ctx, s, t);
        }
        self.close_raw();
    }

    fn group(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm, children: &[Shape], child: &Xfrm, depth: usize) {
        let a = self.head(s, &Props::default());
        self.open("draw:g", &a, None);
        self.about(s, false);
        let m = group_child_affine(x, child.rect());
        for c in children {
            let own = resolve::xfrm(ctx, c);
            let whole = m * own.affine();
            let mut to = Xfrm::from_affine(Rect::new(0.0, 0.0, own.w, own.h), whole).unwrap_or_else(|| {
                // Squeezed at an angle, which a box cannot be: the box around it.
                let r = whole.transform_rect_bbox(Rect::new(0.0, 0.0, own.w, own.h));
                Xfrm::new(r.x0, r.y0, r.width(), r.height())
            });
            if to.rot_norm() == 180.0 && to.flip_v {
                to = Xfrm { rot: 0.0, flip_h: true, flip_v: false, ..to };
            }
            self.shape(ctx, c, to, depth + 1);
        }
        self.close_raw();
    }

    fn image(&mut self, id: Option<MediaId>) {
        let Some(file) = id.and_then(|m| self.media(m)) else { return };
        let kind = id.and_then(|m| self.p.media(m)).map(|m| m.content_type.clone());
        self.w
            .tag("draw:image")
            .attr("xlink:href", file)
            .attr("xlink:type", "simple")
            .attr("xlink:show", "embed")
            .attr("xlink:actuate", "onLoad")
            .attr_opt("draw:mime-type", kind)
            .empty();
    }

    fn picture(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm, f: &PictureFill) {
        let crop = f.crop;
        let clip = crop.iter().any(|v| *v != 0.0).then(|| self.clip_rect(f)).flatten();
        let style = self.graphic_style(ctx, s, |g| {
            if let Some(c) = clip {
                g.put("fo:clip", c);
            }
            if let Some(a) = f.alpha.filter(|a| *a < 1.0) {
                g.put("draw:image-opacity", pct(a));
            }
            if f.adjust.brightness != 0.0 {
                g.put("draw:luminance", pct(f.adjust.brightness));
            }
            if f.adjust.contrast != 0.0 {
                g.put("draw:contrast", pct(f.adjust.contrast));
            }
            if f.adjust.grayscale {
                g.put("draw:color-mode", "greyscale");
            }
            let mirror = [(x.flip_h, "horizontal"), (x.flip_v, "vertical")].iter().filter(|(on, _)| *on).map(|(_, m)| *m).collect::<Vec<_>>();
            if !mirror.is_empty() {
                g.put("style:mirror", mirror.join(" "));
            }
        });
        let mut own = Props::default();
        if crop.iter().any(|v| *v != 0.0)
            && let Some(c) = Self::own(&crop)
        {
            own.put("deckcraft:crop", c);
        }
        if !matches!(&s.geom, Geom::Preset { name, .. } if name == "rect")
            && let Some(g) = Self::own(&s.geom)
        {
            own.put("deckcraft:outline", g);
        }
        self.frame(s, x, Some(&style), Some(own));
        self.image(Some(f.media));
        self.about(s, true);
        self.close_raw();
    }

    /// `rect(top, right, bottom, left)` in the picture's own size.
    fn clip_rect(&self, f: &PictureFill) -> Option<String> {
        let data = &self.p.media(f.media)?.data;
        let img = deckcraft_render::decode_image(data)?;
        let (dx, dy) = deckcraft_render::image_dpi(data).unwrap_or((96.0, 96.0));
        let (w, h) = (f64::from(img.width()) * 72.0 / dx, f64::from(img.height()) * 72.0 / dy);
        let [l, t, r, b] = f.crop;
        Some(format!("rect({}, {}, {}, {})", pt(t * h), pt(r * w), pt(b * h), pt(l * w)))
    }

    fn stand_in(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm, picture: Option<MediaId>) {
        let style = self.graphic_style(ctx, s, |_| {});
        self.frame(s, x, Some(&style), None);
        self.image(picture);
        self.about(s, true);
        self.close_raw();
    }

    fn clip(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm, m: &MediaClip) {
        let style = self.graphic_style(ctx, s, |_| {});
        let mut own = Props::default();
        // The two media are the package's files, whose ids are not those of the next reading.
        if let Some(c) = Self::own(&MediaClip { media: MediaId(0), poster: None, ..m.clone() }) {
            own.put("deckcraft:clip", c);
        }
        self.frame(s, x, Some(&style), Some(own));
        if let Some(file) = self.media(m.media) {
            let kind = self.p.media(m.media).map(|m| m.content_type.clone());
            self.w
                .tag("draw:plugin")
                .attr("xlink:href", file)
                .attr("xlink:type", "simple")
                .attr("xlink:show", "embed")
                .attr("xlink:actuate", "onLoad")
                .attr_opt("draw:mime-type", kind)
                .empty();
        }
        self.image(m.poster);
        self.about(s, true);
        self.close_raw();
    }

    /// Pen strokes, each a path of its own.
    fn ink(&mut self, ctx: &Ctx, s: &Shape, x: &Xfrm, strokes: &[InkStroke]) {
        let mut a = self.head(s, &Props::default());
        if let Some(own) = Self::own(&(x, strokes)) {
            a.put("deckcraft:ink", own);
        }
        self.open("draw:g", &a, None);
        self.about(s, false);
        for k in strokes {
            let mut path = BezPath::new();
            for (i, (px, py, _)) in k.points.iter().enumerate() {
                let p = x.affine() * Point::new(*px, *py);
                if i == 0 { path.move_to(p) } else { path.line_to(p) }
            }
            if k.points.len() < 2 {
                continue;
            }
            let legacy = ink_pressure_is_legacy(&k.points);
            let width = k.points.iter().map(|p| ink_sample_width(k.width, p.2, legacy)).sum::<f64>() / k.points.len() as f64;
            let color = if k.highlighter { k.color.with_alpha(k.color.a / 2) } else { k.color };
            let mut line = Line::solid(ColorRef::rgb(color), width);
            line.cap = Some(deckcraft_model::style::LineCap::Round);
            let mut g = Props::default();
            self.fill(ctx, Some(&Fill::None), None, &mut g);
            self.line(ctx, &line, None, &mut g);
            let style = self.style("gr", "graphic", None, "", &g.element("style:graphic-properties"));
            let b = deckcraft_geom::KurboShape::bounding_box(&path);
            let mut at = place(&Xfrm::new(b.x0, b.y0, b.width().max(0.1), b.height().max(0.1)));
            at.put("svg:viewBox", format!("0 0 {} {}", (b.width() * FINE).round().max(1.0), (b.height() * FINE).round().max(1.0)));
            path.apply_affine(Affine::scale(FINE) * Affine::translate((-b.x0, -b.y0)));
            at.put("svg:d", path.to_svg());
            self.open("draw:path", &at, Some(&style));
            self.close_raw();
        }
        self.close_raw();
    }
}

fn enhanced(path: &BezPath, out: &mut String) {
    let mut put = |c: &str, pts: &[Point]| {
        out.push_str(c);
        out.push(' ');
        for p in pts {
            out.push_str(&format!("{} {} ", (p.x * FINE).round(), (p.y * FINE).round()));
        }
    };
    let mut at = Point::ORIGIN;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => put("M", &[p]),
            PathEl::LineTo(p) => put("L", &[p]),
            PathEl::QuadTo(c, p) => put("C", &[at + (c - at) * (2.0 / 3.0), p + (c - p) * (2.0 / 3.0), p]),
            PathEl::CurveTo(a, b, p) => put("C", &[a, b, p]),
            PathEl::ClosePath => put("Z", &[]),
        }
        at = el.end_point().unwrap_or(at);
    }
}
