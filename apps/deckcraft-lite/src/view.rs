//! The slide being edited. Its picture is kept, and after a change only the boxes of the shapes that
//! changed are drawn again. Handles, caret and marked text are lines over the picture.
use std::sync::Arc;

use deckcraft_engine::tools::{Hit, Mods, PointerEvent, PointerKind, ToolKind, box_handles};
use deckcraft_engine::{DocState, Selection, Session, Target, cmd, page_size, shapes_of};
use deckcraft_geom::{Point, Rect, Size, Xfrm};
use deckcraft_model::{Presentation, Shape, ShapeId, ShapeKind, Slide};
use deckcraft_render::{Image, RenderOpts};
use deckcraft_text::Pos;

use crate::canvas::{Canvas, INK, LIGHT, R, SELECT};
use crate::lang::tr;
use crate::xwin::Pointer;

/// Around the slide.
pub(crate) const DESK: u32 = 0x808080;
/// Pixels per point at 100%.
const FULL: f64 = 96.0 / 72.0;
/// Room left around a slide that fits the window.
const MARGIN: i32 = 8;
const HANDLE: i32 = 7;
const TURN: u32 = 0x40c040;
const ADJUST: u32 = 0xffe040;

type P = (i32, i32);

/// What the kept picture shows.
struct Drawn {
    doc: Arc<Presentation>,
    slide: usize,
    target: Target,
    editing: Option<ShapeId>,
    area: R,
    page: R,
}

#[derive(Default)]
pub(crate) struct View {
    /// Where the slide can be seen, in the window.
    pub area: R,
    /// Per cent, or as large as fits.
    pub zoom: Option<i32>,
    /// The slide's place in the window, which can reach out of the area.
    pub page: R,
    /// Pixels per point.
    pub scale: f64,
    scroll: P,
    px: Vec<u32>,
    drawn: Option<Drawn>,
}

/// What an edit did to the picture.
#[derive(Debug, PartialEq)]
enum Change {
    Nothing,
    Part(Rect),
    All,
}

/// The pixels of an opaque picture as the canvas has them.
pub(crate) fn pixels(image: &Image) -> impl Iterator<Item = u32> + '_ {
    image.pixels.as_chunks::<4>().0.iter().map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
}

impl View {
    /// Take the area and the page size. True if the slide moved.
    pub fn fit(&mut self, area: R, page: Size) -> bool {
        let (pw, ph) = (page.width.max(1.0), page.height.max(1.0));
        let room = (f64::from((area.w - 2 * MARGIN).max(16)), f64::from((area.h - 2 * MARGIN).max(16)));
        self.scale = match self.zoom {
            Some(percent) => f64::from(percent) / 100.0 * FULL,
            None => (room.0 / pw).min(room.1 / ph),
        };
        let (w, h) = ((pw * self.scale).round() as i32, (ph * self.scale).round() as i32);
        let place = |room: i32, size: i32, scroll: &mut i32| {
            let over = size + 2 * MARGIN - room;
            *scroll = (*scroll).clamp(0, over.max(0));
            if over > 0 { MARGIN - *scroll } else { (room - size) / 2 }
        };
        let page = R::new(area.x + place(area.w, w, &mut self.scroll.0), area.y + place(area.h, h, &mut self.scroll.1), w, h);
        let moved = (self.area, self.page) != (area, page);
        (self.area, self.page) = (area, page);
        moved
    }

    /// The zoom shown in the toolbar.
    pub fn percent(&self) -> i32 {
        (self.scale / FULL * 100.0).round() as i32
    }

    /// How far a slide larger than the area can be scrolled, and how far it is: across or down.
    pub fn slack(&self, down: bool) -> (i32, i32) {
        if down {
            ((self.page.h + 2 * MARGIN - self.area.h).max(0), self.scroll.1)
        } else {
            ((self.page.w + 2 * MARGIN - self.area.w).max(0), self.scroll.0)
        }
    }

    pub fn scroll_to(&mut self, at: i32, down: bool) {
        let at = at.clamp(0, self.slack(down).0);
        if down { self.scroll.1 = at } else { self.scroll.0 = at }
    }

    /// Scroll a place of the slide into sight.
    fn reveal(&mut self, a: P, b: P) {
        let by = |from: i32, to: i32, low: i32, high: i32| if from < low { from - low - 10 } else { (to - high + 10).max(0) };
        let (x, y) =
            (by(a.0.min(b.0), a.0.max(b.0), self.area.x, self.area.right()), by(a.1.min(b.1), a.1.max(b.1), self.area.y, self.area.bottom()));
        if self.slack(false).0 > 0 {
            self.scroll_to(self.scroll.0 + x, false);
        }
        if self.slack(true).0 > 0 {
            self.scroll_to(self.scroll.1 + y, true);
        }
    }

    pub fn point(&self, x: i32, y: i32) -> Point {
        Point::new(f64::from(x - self.page.x) / self.scale, f64::from(y - self.page.y) / self.scale)
    }

    fn pixel(&self, p: Point) -> P {
        // Points far off the slide stay off the window without overflowing.
        let at = |v: f64| (v * self.scale).round().clamp(-30_000.0, 30_000.0) as i32;
        (self.page.x + at(p.x), self.page.y + at(p.y))
    }

    fn cover(&self, r: Rect) -> R {
        let (a, b) = (self.pixel(Point::new(r.x0, r.y0)), self.pixel(Point::new(r.x1, r.y1)));
        R::new(a.0 - 2, a.1 - 2, b.0 - a.0 + 4, b.1 - a.1 + 4).cut(self.area)
    }

    /// Bring the picture up to date and return the part of the window that changed.
    pub fn update(&mut self, st: &DocState) -> R {
        let sel = &st.selection;
        let editing = sel.text.as_ref().filter(|t| !t.notes && t.cell.is_none()).map(|t| t.shape);
        let change = match &self.drawn {
            Some(d) if (d.slide, d.target, d.area, d.page) == (sel.slide, sel.target, self.area, self.page) => {
                let mut change = changed(&d.doc, &st.doc, sel);
                if d.editing != editing {
                    // The prompt of an empty placeholder goes away while its text is typed.
                    for id in [d.editing, editing].into_iter().flatten() {
                        change = change.with(prompt_box(&st.doc, sel, id));
                    }
                }
                change
            }
            _ => Change::All,
        };
        let part = match change {
            Change::Nothing => R::default(),
            Change::Part(r) => self.cover(r),
            Change::All => self.area,
        };
        self.drawn = Some(Drawn { doc: st.doc.clone(), slide: sel.slide, target: sel.target, editing, area: self.area, page: self.page });
        if !part.empty() {
            self.draw(st, editing, part);
        }
        part
    }

    /// Where a shape is in the window.
    pub fn place_of(&self, st: &DocState, id: ShapeId) -> Option<R> {
        let shape = st.shape(id)?;
        let x = cmd::xfrm_of(&st.doc, &st.selection, shape);
        Some(self.cover(x.affine().transform_rect_bbox(Rect::new(0.0, 0.0, x.w, x.h))))
    }

    fn draw(&mut self, st: &DocState, editing: Option<ShapeId>, part: R) {
        self.px.resize((self.area.w * self.area.h) as usize, DESK);
        let seen = part.cut(self.page);
        let row = |y: i32, x: i32| ((y - self.area.y) * self.area.w + x - self.area.x) as usize;
        for y in part.y..part.bottom() {
            if let Some(line) = self.px.get_mut(row(y, part.x)..row(y, part.right())) {
                line.fill(DESK);
            }
        }
        if seen.empty() {
            return;
        }
        // Shapes that do not reach into the part need not be drawn for it.
        let (a, b) = (self.point(seen.x, seen.y), self.point(seen.right(), seen.bottom()));
        let window = Rect::from_points(a, b);
        let whole = seen == self.page.cut(self.area) && self.zoom.is_none();
        let shapes = shapes_of(&st.doc, &st.selection);
        let away = |s: &&Shape| reach(&st.doc, &st.selection, s).is_some_and(|r| r.intersect(window).is_zero_area());
        let skip: Vec<ShapeId> = if whole { Vec::new() } else { shapes.iter().filter(away).map(|s| s.id).collect() };
        let words = |text: &str| tr(text).to_owned();
        let opts = RenderOpts {
            scale: self.scale,
            edit: true,
            prompt: Some(&words),
            skip: &skip,
            editing_text: editing,
            offset: (f64::from(self.page.x - seen.x), f64::from(self.page.y - seen.y)),
            size: Some((seen.w as u32, seen.h as u32)),
            ..RenderOpts::default()
        };
        let image = match st.selection.target {
            Target::Master { master } => deckcraft_render::render_layout(&st.doc, master, None, &opts),
            Target::Layout { master, layout } => deckcraft_render::render_layout(&st.doc, master, Some(layout), &opts),
            _ => deckcraft_render::render_slide(&st.doc, st.selection.slide, &opts),
        };
        if image.width as i32 != seen.w {
            return;
        }
        let mut from = pixels(&image);
        for y in seen.y..seen.bottom() {
            if let Some(line) = self.px.get_mut(row(y, seen.x)..row(y, seen.right())) {
                line.iter_mut().zip(&mut from).for_each(|(to, p)| *to = p);
            }
        }
    }

    pub fn paint(&self, c: &mut Canvas, marks: &Marks) {
        if self.px.len() == (self.area.w * self.area.h) as usize {
            c.paste(self.area, &self.px);
        } else {
            c.fill(self.area, DESK);
        }
        let old = c.clip(c.clipped(self.area));
        c.edge(self.page.inset(-1), INK, INK);
        marks.draw(c);
        c.clip(old);
    }
}

impl Change {
    fn with(self, r: Option<Rect>) -> Self {
        match (self, r) {
            (Self::All, _) => Self::All,
            (c, None) => c,
            (Self::Nothing, Some(r)) => Self::Part(r),
            (Self::Part(a), Some(b)) => Self::Part(a.union(b)),
        }
    }
}

/// Everything a slide shows except the slide's own shapes.
fn same_frame(old: &Presentation, new: &Presentation) -> bool {
    old.slide_size == new.slide_size
        && old.masters.len() == new.masters.len()
        && old.masters.iter().zip(&new.masters).all(|(a, b)| Arc::ptr_eq(a, b) || a == b)
        && old.header_footer == new.header_footer
        && old.first_slide_number == new.first_slide_number
        && old.default_text_style == new.default_text_style
        && old.media.len() <= new.media.len()
}

fn same_ground(a: &Slide, b: &Slide) -> bool {
    a.id == b.id && a.layout == b.layout && a.background == b.background && a.show_master_shapes == b.show_master_shapes && a.color_map == b.color_map
}

/// The part of the slide that looks different in `new`. Both are at the selection's slide.
fn changed(old: &Arc<Presentation>, new: &Arc<Presentation>, sel: &Selection) -> Change {
    if Arc::ptr_eq(old, new) {
        return Change::Nothing;
    }
    if sel.target != Target::Slides || !same_frame(old, new) {
        return Change::All;
    }
    let (Some(a), Some(b)) = (old.slides.get(sel.slide), new.slides.get(sel.slide)) else { return Change::All };
    if Arc::ptr_eq(a, b) {
        return Change::Nothing;
    }
    if !same_ground(a, b) {
        return Change::All;
    }
    // Shapes at the same place in both lists were edited; after the first that differs in id,
    // some were added, removed or reordered.
    let mut change = Change::Nothing;
    let place = |doc: &Presentation, s: &Shape| reach(doc, sel, s);
    let same = a.shapes.iter().zip(&b.shapes).take_while(|(x, y)| x.id == y.id).count();
    for (x, y) in a.shapes.iter().zip(&b.shapes).take(same).filter(|(x, y)| x != y) {
        let (Some(from), Some(to)) = (place(old, x), place(new, y)) else { return Change::All };
        change = change.with(Some(from.union(to)));
    }
    for (doc, s) in a.shapes[same..].iter().map(|s| (old, s)).chain(b.shapes[same..].iter().map(|s| (new, s))) {
        let Some(r) = place(doc, s) else { return Change::All };
        change = change.with(Some(r));
    }
    change
}

fn prompt_box(doc: &Presentation, sel: &Selection, id: ShapeId) -> Option<Rect> {
    let shape = shapes_of(doc, sel).iter().find(|s| s.id == id)?;
    let blank = shape.text.as_ref().is_none_or(|t| t.paragraphs.is_empty() || t.paragraphs.iter().any(|p| p.text().is_empty()));
    if blank { reach(doc, sel, shape) } else { None }
}

/// The box a shape can draw in, or nothing when it may draw anywhere.
fn reach(doc: &Presentation, sel: &Selection, shape: &Shape) -> Option<Rect> {
    let x = cmd::xfrm_of(doc, sel, shape);
    let place = x.affine();
    let mut around = 6.0 + shape.line.as_ref().and_then(|l| l.width).unwrap_or(3.0) * 2.0;
    if let Some(e) = &shape.effects {
        if e.reflection.is_some() || e.raw3d.is_some() || e.bevel.is_some() {
            return None;
        }
        let shadow = e.outer_shadow.as_ref().map_or(0.0, |s| s.blur * 1.5 + s.dist);
        around += shadow + e.glow.as_ref().map_or(0.0, |g| g.radius * 2.0);
    }
    let mut r = place.transform_rect_bbox(Rect::new(0.0, 0.0, x.w, x.h));
    match &shape.kind {
        ShapeKind::Group { .. } => around += 12.0,
        ShapeKind::Table(t) => {
            let h: f64 = cmd::table_drawn_heights(doc, sel, t).iter().sum();
            r = r.union(place.transform_rect_bbox(Rect::new(0.0, 0.0, x.w, h)));
        }
        _ => {}
    }
    if let Some(body) = shape.text.as_ref().filter(|b| b.paragraphs.iter().any(|p| !p.runs.is_empty())) {
        let slide = doc.slides.get(sel.slide)?;
        let ctx = deckcraft_model::resolve::Ctx::for_slide(doc, slide)?;
        let rect = deckcraft_render::shape_geometry(shape, x.w, x.h).text_rect;
        let opts = deckcraft_text::Opts { rect, fields: &deckcraft_text::NoFields, prompt_color: None, no_shrink: false };
        let layout = deckcraft_text::layout(&ctx, shape, body, &opts);
        let turned = deckcraft_render::text_transform(place, rect, layout.rotation);
        r = r.union(turned.transform_rect_bbox(layout.bounds()).inflate(8.0, 8.0));
    }
    Some(r.inflate(around, around))
}

/// A selected object's box.
#[derive(Clone, Default, PartialEq)]
struct Frame {
    corners: Vec<P>,
    handles: Vec<P>,
    adjust: Vec<P>,
    turn: Option<P>,
    /// Its text is being edited.
    editing: bool,
}

/// Everything drawn over the slide's picture.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Marks {
    frames: Vec<Frame>,
    /// Where dragged objects would go, and shapes being drawn: closed outlines and lines.
    ghosts: Vec<Vec<P>>,
    path: Vec<P>,
    guides: Vec<(P, P)>,
    sites: Vec<P>,
    text: Vec<R>,
    caret: Option<(P, P)>,
}

fn around(points: impl IntoIterator<Item = P>) -> R {
    points.into_iter().map(|p| R::new(p.0 - HANDLE, p.1 - HANDLE, 2 * HANDLE, 2 * HANDLE)).reduce(R::join).unwrap_or_default()
}

impl Marks {
    /// The marks for the selection and the tool.
    pub fn new(s: &Session, view: &View) -> Self {
        let mut m = Self::default();
        let Some(st) = s.active() else { return m };
        let at = |x: &Xfrm, p: Point| view.pixel(x.affine() * p);
        let corners = |x: &Xfrm| [(0.0, 0.0), (x.w, 0.0), (x.w, x.h), (0.0, x.h)].map(|(a, b)| at(x, Point::new(a, b))).to_vec();
        let points = s.tool.editing_points(st);
        for shape in st.selection.shapes.iter().filter_map(|id| st.shape(*id)) {
            let x = cmd::xfrm_of(&st.doc, &st.selection, shape);
            let ends = [Point::ZERO, Point::new(x.w, x.h)].map(|p| at(&x, p)).to_vec();
            let line = shape.is_line();
            if s.tool.dragging() && s.tool.marquee.is_none() && st.selection.text.is_none() {
                m.ghosts.push(if line { ends } else { corners(&x) });
                continue;
            }
            if points == Some(shape.id) {
                let all = cmd::points::slide_vertices(&st.doc, &st.selection, shape).into_iter().flatten().map(|p| view.pixel(p));
                m.frames.push(Frame { handles: all.collect(), ..Frame::default() });
                continue;
            }
            if line {
                m.frames.push(Frame { handles: ends, ..Frame::default() });
                continue;
            }
            let editing = st.selection.text.as_ref().is_some_and(|t| t.shape == shape.id && !t.notes);
            let (handles, turn) = box_handles(&x);
            let geometry = deckcraft_render::shape_geometry(shape, x.w, x.h);
            let live = !shape.locked;
            m.frames.push(Frame {
                corners: corners(&x),
                handles: if live { handles.map(|p| view.pixel(p)).to_vec() } else { Vec::new() },
                adjust: if live { geometry.handles.iter().map(|h| at(&x, h.pos)).collect() } else { Vec::new() },
                turn: (live && !editing).then(|| view.pixel(turn)),
                editing,
            });
        }
        m.tool(s, view);
        m.text(st, view);
        m
    }

    /// What is being drawn or dragged.
    fn tool(&mut self, s: &Session, view: &View) {
        let line = matches!(&s.tool.kind, ToolKind::Shape { preset } if deckcraft_geom::preset::is_line_like(preset));
        if let Some(x) = &s.tool.preview {
            let all = if line { vec![(0.0, 0.0), (x.w, x.h)] } else { vec![(0.0, 0.0), (x.w, 0.0), (x.w, x.h), (0.0, x.h)] };
            self.ghosts.push(all.into_iter().map(|(a, b)| view.pixel(x.affine() * Point::new(a, b))).collect());
        }
        if let Some(r) = &s.tool.marquee {
            self.ghosts.push([(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)].map(|(a, b)| view.pixel(Point::new(a, b))).to_vec());
        }
        self.path = s.tool.path_preview.iter().map(|p| view.pixel(*p)).collect();
        self.sites = s.tool.sites.iter().map(|p| view.pixel(*p)).collect();
        let ends = |g: &deckcraft_engine::tools::Guide| if g.vertical { [(g.pos, g.from), (g.pos, g.to)] } else { [(g.from, g.pos), (g.to, g.pos)] };
        self.guides = s.tool.guides.iter().map(|g| ends(g).map(|(x, y)| view.pixel(Point::new(x, y)))).map(|[a, b]| (a, b)).collect();
        if let Some(st) = s.active() {
            // The guides placed with View, Guides.
            let size = st.doc.slide_size;
            let line =
                |g: &deckcraft_model::DrawGuide| if g.vertical { [(g.pos, 0.0), (g.pos, size.height)] } else { [(0.0, g.pos), (size.width, g.pos)] };
            self.guides.extend(st.doc.guides.iter().map(|g| line(g).map(|(x, y)| view.pixel(Point::new(x, y)))).map(|[a, b]| (a, b)));
        }
    }

    /// Marked text or the caret, and marked table cells.
    fn text(&mut self, st: &DocState, view: &View) {
        if let Some(t) = st.selection.text.as_ref().filter(|t| !t.notes) {
            if t.is_range() {
                if let Some((layout, place)) = cmd::text::text_frame(st, t) {
                    let (a, b) = t.ordered();
                    let rects = layout.selection_rects(Pos { para: a.0, ch: a.1 }, Pos { para: b.0, ch: b.1 });
                    self.text = rects.into_iter().map(|r| view.cover(place.transform_rect_bbox(r)).inset(2)).collect();
                }
            } else {
                self.caret = cmd::text::caret_line(st, t).map(|(a, b)| (view.pixel(a), view.pixel(b)));
            }
        } else if let Some((id, a, b)) = st.selection.cells
            && let Some(frame) = st.shape(id).and_then(|s| cmd::table::table_frame(st, s))
        {
            let inside = |v: usize, a: usize, b: usize| v >= a.min(b) && v <= a.max(b);
            let cells = frame.cells.iter().filter(|(r, c, _)| inside(*r, a.0, b.0) && inside(*c, a.1, b.1));
            self.text = cells.map(|c| view.cover(frame.affine.transform_rect_bbox(c.2)).inset(2)).collect();
        }
    }

    pub fn extent(&self) -> R {
        let frames = self.frames.iter().map(|f| around(f.corners.iter().chain(&f.handles).chain(&f.adjust).chain(&f.turn).copied()));
        let ghosts = self.ghosts.iter().map(|g| around(g.iter().copied()));
        let guides = self.guides.iter().chain(&self.caret).map(|g| around([g.0, g.1]));
        let rest = [around(self.path.iter().copied()), around(self.sites.iter().copied())];
        frames.chain(ghosts).chain(guides).chain(rest).chain(self.text.iter().copied()).fold(R::default(), R::join)
    }

    fn draw(&self, c: &mut Canvas) {
        self.text.iter().for_each(|r| c.tint(*r, SELECT));
        for f in &self.frames {
            if f.editing {
                // The hatched frame of a box whose text is edited.
                c.outline(&f.corners, 0x9a9a9a, false);
                c.outline(&f.corners, INK, true);
            }
            for (points, color) in [(&f.handles, LIGHT), (&f.adjust, ADJUST)] {
                points.iter().for_each(|p| knob(c, *p, color));
            }
            if let Some(p) = f.turn {
                if let Some(top) = f.handles.get(1) {
                    c.line(*top, p, INK, false);
                }
                knob(c, p, TURN);
            }
        }
        for g in &self.ghosts {
            c.outline(g, LIGHT, false);
            c.outline(g, INK, true);
        }
        self.guides.iter().for_each(|g| c.line(g.0, g.1, 0xe04040, true));
        self.path.windows(2).for_each(|w| c.line(w[0], w[1], INK, false));
        self.sites.iter().for_each(|p| c.fill(R::new(p.0 - 2, p.1 - 2, 5, 5), 0xc03030));
        if let Some((a, b)) = self.caret {
            // Black with a white side, so it shows on every background.
            c.line((a.0 + 1, a.1), (b.0 + 1, b.1), LIGHT, false);
            c.line(a, b, INK, false);
        }
    }
}

fn knob(c: &mut Canvas, p: P, color: u32) {
    let r = R::new(p.0 - HANDLE / 2, p.1 - HANDLE / 2, HANDLE, HANDLE);
    c.fill(r, color);
    c.edge(r, INK, INK);
}

/// The view after an edit that moved the caret: scrolled to it when the slide is larger than the window.
pub(crate) fn follow_caret(view: &mut View, s: &Session) {
    if view.zoom.is_some()
        && let Some(st) = s.active()
        && let Some(t) = st.selection.text.as_ref().filter(|t| !t.notes)
        && let Some((a, b)) = cmd::text::caret_line(st, t)
    {
        let (a, b) = (view.pixel(a), view.pixel(b));
        view.reveal(a, b);
        view.fit(view.area, page_size(st));
    }
}

/// Send the pointer to the engine's tool.
pub(crate) fn pointer(s: &mut Session, view: &View, kind: PointerKind, at: P, mods: u8) -> deckcraft_engine::Result<serde_json::Value> {
    let p = view.point(at.0, at.1);
    let mods = Mods { shift: mods & crate::app::SHIFT != 0, alt: mods & crate::app::ALT != 0, cmd: mods & crate::app::CTRL != 0 };
    s.pointer(PointerEvent { kind, x: p.x, y: p.y, mods, tol: 4.0 / view.scale, pressure: None })
}

/// The pointer's shape at a place of the slide.
pub(crate) fn shape_at(s: &Session, view: &View, at: P) -> Pointer {
    if s.tool.kind != ToolKind::Select {
        return Pointer::Cross;
    }
    let Some(st) = s.active() else { return Pointer::Arrow };
    match s.hit_test(view.point(at.0, at.1), 4.0 / view.scale) {
        None => Pointer::Arrow,
        Some(Hit::Resize { id, handle }) => {
            // A turned box has turned sides.
            let turn = st.shape(id).map_or(0.0, |sh| cmd::xfrm_of(&st.doc, &st.selection, sh).rot);
            let eighth = (f64::from(handle) + turn / 45.0).round().rem_euclid(4.0) as u8;
            [Pointer::Corner, Pointer::UpDown, Pointer::Other, Pointer::LeftRight][usize::from(eighth % 4)]
        }
        Some(Hit::Rotate { .. }) => Pointer::Hand,
        Some(Hit::TableColumn { .. }) => Pointer::LeftRight,
        Some(Hit::TableRow { .. }) => Pointer::UpDown,
        Some(Hit::Shape { id, text }) => {
            let table = st.shape(id).is_some_and(|sh| matches!(sh.kind, ShapeKind::Table(_)));
            if text && (table || st.selection.text.as_ref().is_some_and(|t| t.shape == id)) { Pointer::Text } else { Pointer::Move }
        }
        Some(Hit::Frame { .. }) => Pointer::Move,
        Some(_) => Pointer::Cross,
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Marks, View, changed};
    use crate::canvas::R;
    use deckcraft_engine::{Session, page_size};
    use serde_json::json;

    const AREA: R = R { x: 100, y: 50, w: 500, h: 300 };

    fn session() -> Session {
        let mut s = Session::with_new();
        for (id, params) in [
            ("shape.insert", json!({"preset": "rect", "rect": [100, 100, 80, 60]})),
            ("insert.textBox", json!({"rect": [500, 300, 300, 40], "text": "Anggaran"})),
        ] {
            s.execute(id, &params).expect(id);
        }
        s
    }

    fn view(s: &Session) -> View {
        let mut v = View::default();
        v.fit(AREA, page_size(s.active().expect("a document")));
        v
    }

    #[test]
    fn an_edit_draws_only_its_box_and_that_equals_drawing_everything() {
        let mut s = session();
        let mut v = view(&s);
        assert_eq!(v.update(s.active().expect("open")), AREA);
        let before = v.px.clone();
        s.execute("format.color", &json!({"color": "#C00000"})).expect("coloured");
        s.type_text("Anggaran belanja 2027").expect("typed");
        let part = v.update(s.active().expect("open"));
        assert!(!part.empty() && part.h < AREA.h / 2 && part.w < AREA.w, "{part:?}");
        assert_ne!(before, v.px);
        let mut fresh = view(&s);
        fresh.update(s.active().expect("open"));
        // Rounding may put a letter's soft edge one step off, which nobody sees.
        let near = |a: u32, b: u32| [16, 8, 0].iter().all(|c| ((a >> c) & 255).abs_diff((b >> c) & 255) <= 2);
        assert!(fresh.px.iter().zip(&v.px).all(|(a, b)| near(*a, *b)), "the drawn part does not fit the rest");
        assert!(v.update(s.active().expect("open")).empty());
    }

    #[test]
    fn moving_and_deleting_cover_the_old_place() {
        let mut s = session();
        let old = s.active().expect("open").doc.clone();
        s.execute("shape.move", &json!({"dx": -300, "dy": 0})).expect("moved");
        let st = s.active().expect("open");
        let Change::Part(r) = changed(&old, &st.doc, &st.selection) else { panic!("only a part changes") };
        assert!(r.x0 < 210.0 && r.x1 > 600.0 && r.y0 > 200.0, "{r:?}");
        s.execute("edit.delete", &json!({})).expect("deleted");
        let st = s.active().expect("open");
        assert!(matches!(changed(&old, &st.doc, &st.selection), Change::Part(r) if r.x0 > 400.0));
        s.execute("design.theme", &json!({"name": "Ember"})).expect("a theme");
        let st = s.active().expect("open");
        assert_eq!(changed(&old, &st.doc, &st.selection), Change::All);
    }

    #[test]
    fn pixels_and_points_agree_and_zoom_scrolls() {
        let s = session();
        let mut v = view(&s);
        let p = v.point(300, 200);
        assert_eq!(v.pixel(p), (300, 200));
        assert_eq!(v.slack(true).0, 0);
        v.zoom = Some(200);
        v.fit(AREA, page_size(s.active().expect("open")));
        assert_eq!(v.percent(), 200);
        v.scroll_to(100_000, true);
        assert!(v.fit(AREA, page_size(s.active().expect("open"))));
        assert!(v.page.bottom() <= AREA.bottom() && v.page.y < 0);
    }

    #[test]
    fn a_selected_object_has_marks_around_it() {
        let s = session();
        let v = view(&s);
        let marks = Marks::new(&s, &v);
        let r = marks.extent();
        assert!(!r.empty() && r.cut(v.page) != R::default());
    }
}
