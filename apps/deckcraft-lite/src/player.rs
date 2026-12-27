//! Plays one step of a slide's animations. What moves is drawn once, over nothing, before the step
//! starts; each frame then only copies those pieces to their places and sends the boxes that changed.
use std::ops::Range;

use deckcraft_anim::{AnimState, EffectTiming, Playhead, Sequence, ShowState, StepStamp, Timeline, TriggerPlay};
use deckcraft_geom::{Affine, Point, Rect, Vec2};
use deckcraft_model::anim::{BuildRole, paragraph_build_roles, text_pieces};
use deckcraft_model::style::{Effects, Fill, Line};
use deckcraft_model::{AnimClass, Animation, Presentation, Shape, ShapeId, ShapeKind};
use deckcraft_render::{ParaState, Placed, PlacedText, RenderOpts, ShapeState, SlidePart};

use crate::canvas::R;
use crate::masks::{Mask, mask};
use crate::show::{picture, place, shape_state};

/// Pictures take at most this many screens of memory, and a step moves at most this many of them.
/// A step that wants more ends at once.
const SCREENS: usize = 3;
const PICTURES: usize = 40;
/// Points around a shape's box that its outline and shadow may cover.
const AROUND: f64 = 30.0;
/// Rows of the screen that are drawn and sent together.
const BAND: i32 = 32;
const COLOURS: [&str; 10] =
    ["darken", "lighten", "desaturate", "objectColor", "complementaryColor", "lineColor", "fillColor", "fontColor", "underline", "colorPulse"];

/// Something drawn over nothing: premultiplied `0xAARRGGBB`, and its place on the screen at rest.
struct Sprite {
    px: Vec<u32>,
    at: R,
}

/// What a part belongs to: its shape, and the word or letter of the text it is.
struct Mover {
    shape: usize,
    /// Counted through the whole text.
    piece: usize,
    /// The paragraph that is animated by itself, and the piece within it.
    para: Option<(usize, usize)>,
    /// Seconds between which the part changes.
    busy: Range<f64>,
}

/// A piece of a sprite, from the back to the front of the slide.
struct Part {
    sprite: usize,
    /// The box of the piece, as if it were at rest on the screen.
    src: R,
    mover: Option<Mover>,
    /// Where it is drawn now. Nothing when it cannot be seen.
    now: Option<Pose>,
    /// Evaluated before or after it was busy, so that it need not be again.
    settled: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    /// From rest to the screen.
    m: Affine,
    /// The box of the piece that shows.
    clip: R,
    alpha: u32,
    mask: Option<(Mask, R)>,
}

/// A shape with its box and the middle it turns around, on the screen.
struct Actor {
    id: ShapeId,
    middle: Point,
    bounds: R,
    /// Its text goes in pieces.
    pieces: bool,
}

pub(crate) struct Play {
    tl: Timeline,
    /// The effects of this step and what the file says of them.
    effects: Vec<(EffectTiming, Animation)>,
    cue: Cue,
    /// Steps of the main sequence played before.
    main: usize,
    plays: Vec<TriggerPlay>,
    stamps: Vec<StepStamp>,
    actors: Vec<Actor>,
    sprites: Vec<Sprite>,
    parts: Vec<Part>,
    /// Pixels per point.
    scale: f64,
    /// All that lies below what moves, and the picture shown now.
    base: Vec<u32>,
    screen: Vec<u32>,
    size: (i32, i32),
    /// The slide on the screen; nothing is drawn beside it.
    page: R,
    pub seconds: f64,
    /// No frame has been asked for yet.
    fresh: bool,
    /// Goes on until the next click.
    pub endless: bool,
}

/// The step that plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cue {
    pub sequence: Sequence,
    pub step: usize,
}

/// The step `state` is playing, if it is one that moves.
pub(crate) fn cue(state: &ShowState, tl: &Timeline) -> Option<Cue> {
    let main = state.playing.then_some(Cue { sequence: Sequence::Main, step: state.step });
    let started = || {
        let live = state.trigger_playing();
        let last = state.trigger_stamps().into_iter().max_by_key(|s| s.at).filter(|_| live)?;
        Some(Cue { sequence: Sequence::Trigger(last.trigger), step: last.step })
    };
    let cue = main.or_else(started)?;
    tl.effects().iter().any(|e| of_step(e, cue) && (e.start > 0.03 || e.span > 0.03)).then_some(cue)
}

fn of_step(e: &EffectTiming, cue: Cue) -> bool {
    e.sequence == cue.sequence && e.step == cue.step && e.class != AnimClass::Media
}

fn boxed(r: Rect) -> R {
    let at = |v: f64| v.clamp(-30_000.0, 30_000.0) as i32;
    let (x, y) = (at(r.x0.floor()), at(r.y0.floor()));
    R::new(x, y, at(r.x1.ceil()) - x, at(r.y1.ceil()) - y)
}

fn rect(r: R) -> Rect {
    Rect::new(f64::from(r.x), f64::from(r.y), f64::from(r.right()), f64::from(r.bottom()))
}

/// Draws the pictures of a step.
struct Studio<'a> {
    doc: &'a Presentation,
    slide: usize,
    scale: f64,
    page: R,
    left: usize,
    sprites: Vec<Sprite>,
}

impl Studio<'_> {
    /// A box in points of the slide on the screen, no larger than what can come into sight.
    fn bounds(&self, r: Rect) -> R {
        let (w, h) = (self.page.w, self.page.h);
        let page = R::new(self.page.x - w, self.page.y - h, 3 * w, 3 * h);
        let to_page = Affine::translate((f64::from(self.page.x), f64::from(self.page.y))) * Affine::scale(self.scale);
        boxed(to_page.transform_rect_bbox(r)).cut(page)
    }

    /// Draw the shapes that are not in `skip` within `at`. The index of the sprite, unless there is
    /// nothing to see; an error when the pictures get too many.
    fn draw(&mut self, doc: Option<&Presentation>, at: R, skip: &[ShapeId], state: &dyn Fn(ShapeId) -> ShapeState) -> Result<Option<usize>, ()> {
        if at.empty() {
            return Ok(None);
        }
        let opts = RenderOpts {
            scale: self.scale,
            offset: (f64::from(self.page.x - at.x), f64::from(self.page.y - at.y)),
            size: Some((at.w as u32, at.h as u32)),
            state: Some(state),
            skip,
            ..RenderOpts::default()
        };
        let image = deckcraft_render::render_slide_part(doc.unwrap_or(self.doc), self.slide, SlidePart::Content, &opts);
        let rows = || image.pixels.chunks_exact(at.w as usize * 4);
        let inked = |row: &[u8]| row.as_chunks::<4>().0.iter().any(|p| p[3] > 0);
        let Some(top) = rows().position(inked) else { return Ok(None) };
        let bottom = rows().rposition(inked).map_or(top, |y| y + 1);
        let (mut left, mut right) = (at.w as usize, 0);
        for row in rows() {
            let row = row.as_chunks::<4>().0;
            left = row.iter().take(left).position(|p| p[3] > 0).unwrap_or(left);
            right = row.iter().rposition(|p| p[3] > 0).map_or(right, |x| right.max(x + 1));
        }
        let size = (right - left) * (bottom - top);
        self.left = self.left.checked_sub(size).filter(|_| self.sprites.len() < PICTURES).ok_or(())?;
        let mut px = Vec::with_capacity(size);
        for row in rows().skip(top).take(bottom - top) {
            px.extend(row.as_chunks::<4>().0.iter().skip(left).take(right - left).map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])));
        }
        self.sprites.push(Sprite { px, at: R::new(at.x + left as i32, at.y + top as i32, (right - left) as i32, (bottom - top) as i32) });
        Ok(Some(self.sprites.len() - 1))
    }
}

/// The document with a shape that is nothing but its text.
fn text_only(doc: &Presentation, slide: usize, id: ShapeId) -> Presentation {
    let mut doc = doc.clone();
    if let Some(slide) = doc.slides.get_mut(slide) {
        let slide = std::sync::Arc::make_mut(slide);
        if let Some(s) = slide.shapes.iter_mut().find(|s| s.id == id) {
            s.fill = Some(Fill::None);
            s.line = Some(Line::none());
            s.effects = Some(Effects::default());
        }
    }
    doc
}

/// The boxes of the words or letters of a paragraph within its picture `at`, with their numbers.
/// `None` where the text does not run in straight lines across the screen.
fn cells(text: &PlacedText, para: usize, by: deckcraft_model::anim::TextPiece, to_screen: Affine, at: R) -> Option<Vec<(usize, R)>> {
    let m = to_screen * text.transform;
    let [a, b, c, d, _, _] = m.as_coeffs();
    if a <= 0.0 || d <= 0.0 || b.abs() + c.abs() > 1e-6 || text.body.body.warp.is_some() {
        return None;
    }
    let lines: Vec<_> = text.layout.lines.iter().filter(|l| l.para == para).collect();
    let rising = lines.windows(2).all(|w| matches!(w, [a, b] if a.column == b.column && a.top < b.top));
    if !rising {
        return None;
    }
    let pieces = text_pieces(&text.body.paragraphs.get(para)?.text(), by);
    let y = |v: f64| ((m * Point::new(0.0, v)).y.round() as i32).clamp(at.y, at.bottom());
    let x = |v: f64| ((m * Point::new(v, 0.0)).x.round() as i32).clamp(at.x, at.right());
    let mut out = Vec::new();
    let mut top = at.y;
    for (i, line) in lines.iter().enumerate() {
        let bottom = lines.get(i + 1).map_or(at.bottom(), |next| y((line.bottom + next.top) / 2.0)).max(top);
        // The pieces of the line from left to right, whichever way the text reads.
        let mut row: Vec<(usize, f64)> = Vec::new();
        for (piece, edges) in pieces.iter().skip(line.start).zip(&line.edges) {
            match row.iter_mut().find(|r| r.0 == *piece) {
                Some(r) => r.1 = r.1.min(edges.0),
                None => row.push((*piece, edges.0)),
            }
        }
        row.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut left = at.x;
        for (n, (piece, _)) in row.iter().enumerate() {
            let right = row.get(n + 1).map_or(at.right(), |next| x(next.1)).max(left);
            out.push((*piece, R::new(left, top, right - left, bottom - top)));
            left = right;
        }
        top = bottom;
    }
    Some(out)
}

impl Play {
    /// Draw what the step needs. `None` when it is too much, or of a kind that ends at once.
    pub fn new(doc: &Presentation, placed: &Placed, size: (i32, i32), state: &ShowState, cue: Cue) -> Option<Self> {
        let tl = ShowState::timeline(doc, state.slide);
        let slide = doc.slides.get(state.slide)?;
        let effects: Vec<_> =
            tl.effects().into_iter().filter(|e| of_step(e, cue)).filter_map(|e| Some((e.clone(), slide.animations.get(e.anim)?.clone()))).collect();
        // Colours are not mixed while the show runs: a step of nothing else ends at once.
        if effects.iter().all(|e| COLOURS.contains(&e.1.effect.as_str())) {
            return None;
        }
        let moving: Vec<ShapeId> = effects.iter().map(|e| e.0.shape).collect();
        let moves = |id: ShapeId| moving.contains(&id);
        let first = slide.shapes.iter().position(|s| moves(s.id))?;
        // A shape inside a group cannot be taken out of it.
        if effects.iter().any(|e| slide.shape(e.0.shape).is_some() && !slide.shapes.iter().any(|s| s.id == e.0.shape)) {
            return None;
        }
        let (scale, page) = place(doc, size.0, size.1);
        let mut studio = Studio { doc, slide: state.slide, scale, page, left: (size.0 * size.1) as usize * SCREENS, sprites: Vec::new() };
        let above: Vec<ShapeId> = slide.shapes.iter().skip(first).map(|s| s.id).collect();
        let base = picture(doc, state, size, &above);
        let seconds = match cue.sequence {
            Sequence::Main => tl.step_duration(cue.step),
            Sequence::Trigger(id) => tl.trigger_step_duration(id, cue.step),
        };
        let mut play = Play {
            endless: effects.iter().any(|e| e.0.until_next_click),
            effects,
            cue,
            main: state.step,
            plays: state.trigger_plays(),
            stamps: state.trigger_stamps(),
            actors: Vec::new(),
            sprites: Vec::new(),
            parts: Vec::new(),
            scale,
            screen: base.clone(),
            base,
            size,
            page,
            seconds,
            fresh: true,
            tl,
        };
        let all: Vec<ShapeId> = slide.shapes.iter().map(|s| s.id).collect();
        let mut still: Vec<ShapeId> = Vec::new();
        for s in slide.shapes.iter().skip(first) {
            if moves(s.id) {
                play.still(&mut studio, placed, state, (&all, &mut still)).ok()?;
                play.actor(&mut studio, placed, state, (&all, s)).ok()?;
            } else {
                still.push(s.id);
            }
        }
        play.still(&mut studio, placed, state, (&all, &mut still)).ok()?;
        play.sprites = studio.sprites;
        Some(play)
    }

    /// The shapes that stay where they are between two that move, as one picture.
    fn still(&mut self, studio: &mut Studio, placed: &Placed, state: &ShowState, (all, run): (&[ShapeId], &mut Vec<ShapeId>)) -> Result<(), ()> {
        let run = std::mem::take(run);
        let at = run.iter().map(|id| studio.bounds(extent(placed, *id))).fold(R::default(), R::join).cut(self.page);
        let skip: Vec<ShapeId> = all.iter().copied().filter(|id| !run.contains(id)).collect();
        let look = |id: ShapeId| shape_state(&self.tl, id, state);
        if let Some(sprite) = studio.draw(None, at, &skip, &look)? {
            let src = studio.sprites.get(sprite).ok_or(())?.at;
            self.parts.push(Part { sprite, src, mover: None, now: Some(Pose::rest(src)), settled: Some(true) });
        }
        Ok(())
    }

    fn actor(&mut self, studio: &mut Studio, placed: &Placed, state: &ShowState, (all, s): (&[ShapeId], &Shape)) -> Result<(), ()> {
        if s.hidden {
            return Ok(());
        }
        let skip: Vec<ShapeId> = all.iter().copied().filter(|id| *id != s.id).collect();
        let effects: Vec<(EffectTiming, Animation)> = self.effects.iter().filter(|e| e.0.shape == s.id).cloned().collect();
        // Shapes of the slide come after the master's.
        let text = placed.texts.iter().rfind(|t| t.shape == s.id).filter(|_| matches!(s.kind, ShapeKind::Shape));
        let owners: Vec<Option<usize>> = s.text.as_ref().map_or_else(Vec::new, |t| {
            let roles = paragraph_build_roles(t);
            let owner = |(i, role): (usize, &BuildRole)| match role {
                BuildRole::Member(o) => *o,
                _ => i,
            };
            let animated = |p: usize| effects.iter().any(|e| e.0.paragraph == Some(p));
            roles.iter().enumerate().map(owner).map(|p| Some(p).filter(|p| animated(*p))).collect()
        });
        let steps_of = |para: Option<usize>| effects.iter().find(|e| e.0.paragraph == para && e.0.pieces > 1);
        let steps = |para: Option<usize>| steps_of(para).and_then(|e| e.1.steps()).map(|s| s.by);
        let spread = steps(None).filter(|_| text.is_some());
        let apart = |p: usize| spread.is_some() || owners.get(p).copied().flatten().is_some();
        let count = s.text.as_ref().map_or(0, |t| t.paragraphs.len());
        let split = text.is_some() && (0..count).any(apart);

        // The shape as it is when it rests, with what earlier steps did to its colours and text.
        let start = shape_state(&self.tl, s.id, state);
        let rest = |shows: &dyn Fn(usize) -> bool| {
            let known = |p: usize| start.paras.iter().find(|k| k.0 == p).map(|k| k.1).unwrap_or_default();
            let para = |p: usize| match apart(p) && split {
                true => ParaState { visible: shows(p), opacity: 1.0, offset: Vec2::ZERO, ..known(p) },
                false => ParaState { visible: known(p).visible && shows(p), ..known(p) },
            };
            ShapeState {
                tint: start.tint,
                text_desaturation: start.text_desaturation,
                paras: (0..count).map(|p| (p, para(p))).collect(),
                ..ShapeState::default()
            }
        };
        let whole = extent(placed, s.id);
        let at = studio.bounds(whole);
        let actor = self.actors.len();
        let from = self.parts.len();
        let body = rest(&|p| !(split && apart(p)));
        if let Some(sprite) = studio.draw(None, at, &skip, &|_| body.clone())? {
            let src = studio.sprites.get(sprite).ok_or(())?.at;
            self.add(sprite, src, s.id, (actor, 0, None));
        }
        if let Some(text) = text.filter(|_| split) {
            let bare = text_only(studio.doc, studio.slide, s.id);
            let to_screen = Affine::translate((f64::from(self.page.x), f64::from(self.page.y))) * Affine::scale(self.scale);
            let mut before = 0;
            for p in 0..count {
                let by = spread.or_else(|| steps(owners.get(p).copied().flatten()));
                let here = by.and_then(|by| text_pieces(&s.text.as_ref()?.paragraphs.get(p)?.text(), by).last().map(|n| n + 1)).unwrap_or(0);
                if apart(p) {
                    let only = rest(&|q| q == p);
                    let lines = text.layout.lines.iter().filter(|l| l.para == p);
                    let tall = |l: &deckcraft_text::LineInfo| {
                        let room = (l.bottom - l.top) * 0.4;
                        Rect::new(text.layout.inner.x0.min(l.extent.0), l.top, text.layout.inner.x1.max(l.extent.1), l.bottom).inflate(room, room)
                    };
                    let area =
                        lines.map(tall).reduce(|a, b| a.union(b)).map_or(R::default(), |r| studio.bounds(text.transform.transform_rect_bbox(r)));
                    if let Some(sprite) = studio.draw(Some(&bare), area, &skip, &|_| only.clone())? {
                        let src = studio.sprites.get(sprite).ok_or(())?.at;
                        let owner = owners.get(p).copied().flatten();
                        let boxes = by.and_then(|by| cells(text, p, by, to_screen, src)).unwrap_or_else(|| vec![(0, src)]);
                        for (piece, src) in boxes {
                            let through = if spread.is_some() { before + piece } else { 0 };
                            self.add(sprite, src, s.id, (actor, through, owner.map(|o| (o, piece))));
                        }
                    }
                }
                before += here;
            }
        }
        let bounds = self.parts.iter().skip(from).map(|p| p.src).fold(R::default(), R::join);
        let shape = placed.shapes.iter().find(|p| p.id == s.id).map_or(rect(bounds), |p| {
            let to = |v: f64, at: i32| v * self.scale + f64::from(at);
            Rect::new(to(p.rect.x0, self.page.x), to(p.rect.y0, self.page.y), to(p.rect.x1, self.page.x), to(p.rect.y1, self.page.y))
        });
        let pieces = effects.iter().any(|e| e.0.pieces > 1);
        self.actors.push(Actor { id: s.id, middle: shape.center(), bounds, pieces });
        Ok(())
    }

    fn add(&mut self, sprite: usize, src: R, id: ShapeId, (shape, piece, para): (usize, usize, Option<(usize, usize)>)) {
        if src.empty() {
            return;
        }
        let mut busy = f64::MAX..0.0;
        for (e, _) in self.effects.iter().filter(|e| e.0.shape == id) {
            let n = match e.paragraph {
                None => piece,
                Some(p) if para.is_some_and(|q| q.0 == p) => para.map_or(0, |q| q.1),
                Some(_) => continue,
            };
            let last = e.pieces.saturating_sub(1);
            let start = e.start + e.gap * n.min(last) as f64;
            busy.start = busy.start.min(start);
            busy.end = busy.end.max(if e.until_next_click { f64::MAX } else { start + e.span - e.gap * last as f64 });
        }
        self.parts.push(Part { sprite, src, mover: Some(Mover { shape, piece, para, busy }), now: None, settled: None });
    }

    /// The picture `t` seconds into the step: what is on the screen, and the boxes that changed.
    pub fn frame(&mut self, t: f64) -> (&[u32], Vec<R>) {
        let bands = (self.size.1 + BAND - 1) / BAND;
        let mut dirty = vec![(i32::MAX, 0); bands.max(0) as usize];
        let mut parts = std::mem::take(&mut self.parts);
        for part in &mut parts {
            let Some(mover) = &part.mover else { continue };
            let side = if t < mover.busy.start { Some(false) } else { (t >= mover.busy.end).then_some(true) };
            if side.is_some() && part.settled == side {
                continue;
            }
            part.settled = side;
            let pose = self.pose(mover, part.src, t);
            if pose != part.now {
                for old in [part.now, pose].into_iter().flatten() {
                    let r = old.covers().cut(self.page);
                    if r.empty() {
                        continue;
                    }
                    for band in dirty.iter_mut().take(((r.bottom() - 1) / BAND + 1) as usize).skip((r.y / BAND) as usize) {
                        *band = (band.0.min(r.x), band.1.max(r.right()));
                    }
                }
                part.now = pose;
            }
        }
        self.parts = parts;
        let boxes = dirty.iter().enumerate().filter(|(_, d)| d.0 < d.1);
        let mut boxes: Vec<R> = boxes.map(|(i, d)| R::new(d.0, i as i32 * BAND, d.1 - d.0, BAND).cut(self.page)).collect();
        // The first frame puts together all that is not in the base.
        if std::mem::take(&mut self.fresh) {
            boxes = vec![self.page];
        }
        for r in &boxes {
            self.compose(*r);
        }
        (&self.screen, boxes)
    }

    /// Everything as it is now, after something covered the screen.
    pub fn whole(&self) -> (&[u32], R) {
        (&self.screen, R::new(0, 0, self.size.0, self.size.1))
    }

    fn pose(&self, mover: &Mover, src: R, t: f64) -> Option<Pose> {
        let actor = self.actors.get(mover.shape)?;
        let (mut plays, mut head) = (self.plays.clone(), Playhead { step: self.main, t, triggers: &[], stamps: &self.stamps });
        if let Sequence::Trigger(id) = self.cue.sequence {
            head.t = 0.0;
            plays.retain(|p| p.trigger != id);
            plays.push(TriggerPlay { trigger: id, step: self.cue.step, t });
        }
        head.triggers = &plays;
        let shape = self.tl.state_of_piece(actor.id, None, mover.piece, &head);
        let own = mover.para.map_or_else(AnimState::default, |(p, piece)| self.tl.state_of_piece(actor.id, Some(p), piece, &head));
        if !shape.visible || !own.visible {
            return None;
        }
        let (mut alpha, mut clip, mut over) = (1.0, src, None);
        let own_state = mover.para.map(|(p, piece)| (&own, Some(p), piece));
        for (state, para, piece) in std::iter::once((&shape, None, mover.piece)).chain(own_state) {
            // Pieces of a text come from their own edges, a whole shape from its own.
            let bounds = if para.is_some() || actor.pieces { src } else { actor.bounds };
            let played = self.effects.iter().filter(|e| e.0.shape == actor.id && e.0.paragraph == para);
            if let Some(found) = played.filter_map(|(e, a)| mask(a, e.progress(piece, t)?)).next_back() {
                // Drawn as it is meant instead of as the nearest fade or box.
                over = Some((found, bounds));
                continue;
            }
            alpha *= state.opacity;
            if let Some([l, t, r, b]) = state.clip {
                let x = |v: f64| bounds.x + (f64::from(bounds.w) * v).round() as i32;
                let y = |v: f64| bounds.y + (f64::from(bounds.h) * v).round() as i32;
                clip = clip.cut(R::new(x(l), y(t), x(r) - x(l), y(b) - y(t)));
            }
        }
        let alpha = (alpha * 256.0).round().clamp(0.0, 256.0) as u32;
        let m = self.turn(&shape, actor.middle) * self.turn(&own, rect(src).center());
        (alpha > 0 && !clip.empty()).then_some(Pose { m, clip, alpha, mask: over })
    }

    fn turn(&self, s: &AnimState, c: Point) -> Affine {
        let c = c.to_vec2();
        Affine::translate(Vec2::new(s.offset_x, s.offset_y) * self.scale + c)
            * Affine::rotate(s.rotate.to_radians())
            * Affine::scale_non_uniform(s.scale_x, s.scale_y)
            * Affine::translate(-c)
    }

    fn compose(&mut self, r: R) {
        let w = self.size.0;
        let row = |y: i32| (y * w + r.x) as usize..(y * w + r.right()) as usize;
        for y in r.y..r.bottom() {
            if let (Some(to), Some(from)) = (self.screen.get_mut(row(y)), self.base.get(row(y))) {
                to.copy_from_slice(from);
            }
        }
        for part in &self.parts {
            if let (Some(pose), Some(sprite)) = (&part.now, self.sprites.get(part.sprite)) {
                pose.draw(sprite, &mut self.screen, w, r);
            }
        }
    }
}

/// The box of a shape with its text, in points, and some room for its outline and shadow.
fn extent(placed: &Placed, id: ShapeId) -> Rect {
    let own = placed.shapes.iter().filter(|s| s.id == id).map(|s| s.rect);
    let lines = placed
        .texts
        .iter()
        .filter(|t| t.shape == id)
        .flat_map(|t| t.layout.lines.iter().map(|l| t.transform.transform_rect_bbox(Rect::new(l.extent.0, l.top, l.extent.1, l.bottom))));
    own.chain(lines).reduce(|a, b| a.union(b)).map_or(Rect::ZERO, |r| r.inflate(AROUND, AROUND))
}

/// `over` with `alpha` (0 to 256) on `under`. The colours of `over` are already multiplied by its own.
fn blend(under: u32, over: u32, alpha: u32) -> u32 {
    let scaled = |p: u32, by: u32| ((((p & 0x00ff_00ff) * by) >> 8) & 0x00ff_00ff, (((p >> 8) & 0x00ff_00ff) * by) & 0xff00_ff00);
    let (rb, ag) = if alpha == 256 { (over & 0x00ff_00ff, over & 0xff00_ff00) } else { scaled(over, alpha) };
    let left = 256 - ((ag >> 24) + (ag >> 31));
    let (under_rb, under_ag) = scaled(under & 0x00ff_ffff, left);
    ((rb + under_rb) | (ag + under_ag)) & 0x00ff_ffff
}

impl Pose {
    fn rest(src: R) -> Self {
        Pose { m: Affine::IDENTITY, clip: src, alpha: 256, mask: None }
    }

    /// Whole pixels to the side, when the piece only moves.
    fn shift(&self) -> Option<(i32, i32)> {
        let [a, b, c, d, x, y] = self.m.as_coeffs();
        let only = [a - 1.0, b, c, d - 1.0].iter().all(|v| v.abs() < 1e-6);
        only.then(|| (x.clamp(-1e6, 1e6).round() as i32, y.clamp(-1e6, 1e6).round() as i32))
    }

    /// The box it takes on the screen.
    fn covers(&self) -> R {
        match self.shift() {
            Some((x, y)) => R { x: self.clip.x + x, y: self.clip.y + y, ..self.clip },
            None => boxed(self.m.transform_rect_bbox(rect(self.clip)).inflate(1.0, 1.0)),
        }
    }

    /// Draw it on `screen`, which is `w` wide, within `r`.
    fn draw(&self, sprite: &Sprite, screen: &mut [u32], w: i32, r: R) {
        let r = r.cut(self.covers());
        if r.empty() {
            return;
        }
        let at = sprite.at;
        let shows = |x: i32, y: i32| self.mask.is_none_or(|(m, of)| m.shows((x - of.x, y - of.y), (of.w, of.h)));
        if let Some((dx, dy)) = self.shift() {
            for y in r.y..r.bottom() {
                let from = ((y - dy - at.y) * at.w + r.x - dx - at.x) as usize;
                let to = (y * w + r.x) as usize;
                let n = r.w as usize;
                let (Some(from), Some(to)) = (sprite.px.get(from..from + n), screen.get_mut(to..to + n)) else { continue };
                for (i, (to, p)) in to.iter_mut().zip(from).enumerate() {
                    if *p >> 24 == 0 || self.mask.is_some() && !shows(r.x + i as i32 - dx, y - dy) {
                        continue;
                    }
                    *to = if *p >> 24 == 255 && self.alpha == 256 { *p & 0x00ff_ffff } else { blend(*to, *p, self.alpha) };
                }
            }
            return;
        }
        if self.m.determinant().abs() < 1e-6 {
            return;
        }
        // Each pixel takes the nearest one of the piece at rest, in steps of 1/65536.
        let [a, b, c, d, e, f] = self.m.inverse().as_coeffs();
        let fixed = |v: f64| (v * 65536.0).clamp(-9e15, 9e15) as i64;
        for y in r.y..r.bottom() {
            let (px, py) = (f64::from(r.x) + 0.5, f64::from(y) + 0.5);
            let (mut u, mut v) = (fixed(a * px + c * py + e), fixed(b * px + d * py + f));
            let to = (y * w + r.x) as usize;
            for to in screen.get_mut(to..to + r.w as usize).into_iter().flatten() {
                let (x, y) = ((u >> 16) as i32, (v >> 16) as i32);
                u += fixed(a);
                v += fixed(b);
                if self.clip.has(x, y)
                    && let Some(p) = sprite.px.get(((y - at.y) * at.w + x - at.x) as usize)
                    && *p >> 24 > 0
                    && shows(x, y)
                {
                    *to = blend(*to, *p, self.alpha);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Play, cue};
    use crate::dialogs::EFFECTS;
    use crate::show::picture;
    use deckcraft_anim::ShowState;
    use deckcraft_engine::Session;
    use deckcraft_model::{AnimClass, Presentation};
    use serde_json::{Value, json};
    use std::sync::Arc;

    const SIZE: (i32, i32) = (360, 270);

    /// A slide with a filled box of two lines that has the effect, and a box above it.
    fn deck(effect: &str, text: &Value) -> Arc<Presentation> {
        let mut s = Session::new();
        let mut run = |id: &str, p: Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        run("file.new", json!({"size": [720, 540]}));
        run("shape.insert", json!({"preset": "rect", "rect": [200, 150, 300, 160]}));
        s.type_text("Satu dua\ntiga").expect("text");
        let mut run = |id: &str, p: Value| s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
        run("text.exit", json!({}));
        let (effect, way) = effect.split_once(':').unwrap_or((effect, ""));
        let class = deckcraft_model::anim::ANIMATIONS.iter().find(|a| a.0 == effect).expect("known").2;
        let mut set = json!({"effect": effect, "class": class.xml()});
        if !way.is_empty() {
            set["option"] = json!(way);
        }
        run("animation.set", set);
        run("animation.options", text.clone());
        run("shape.insert", json!({"preset": "ellipse", "rect": [420, 260, 100, 100]}));
        s.active().expect("open").doc.clone()
    }

    /// Pixels that differ by more than the rounding of putting pictures on each other.
    fn differing(a: &[u32], b: &[u32]) -> usize {
        let far = |a: u32, b: u32| a.to_be_bytes().iter().zip(b.to_be_bytes()).any(|(a, b)| a.abs_diff(b) > 12);
        a.iter().zip(b).filter(|(a, b)| far(**a, **b)).count()
    }

    /// The frames of the step at these parts of its time, and the pictures before and after it.
    fn play(doc: &Presentation, parts: &[f64]) -> (Vec<Vec<u32>>, Vec<u32>, Vec<u32>) {
        let mut state = ShowState::new(doc);
        let before = picture(doc, &state, SIZE, &[]);
        state.next(doc);
        let tl = ShowState::timeline(doc, state.slide);
        let found = cue(&state, &tl).expect("a step that moves");
        let mut play = Play::new(doc, &deckcraft_render::place_slide(doc, state.slide), SIZE, &state, found).expect("playable");
        let seconds = play.seconds;
        let frames = parts.iter().map(|p| play.frame(seconds * p).0.to_vec()).collect();
        state.step_done(doc);
        (frames, before, picture(doc, &state, SIZE, &[]))
    }

    #[test]
    fn every_effect_goes_from_the_picture_before_to_the_picture_after() {
        let text = [json!({"textSteps": "none"}), json!({"textSteps": "letter"}), json!({"textBuild": "byParagraph"})];
        let few = SIZE.0 as usize * SIZE.1 as usize / 100;
        let mut wrong = Vec::new();
        for (name, effect) in EFFECTS.iter().skip(1).filter(|e| e.1 != "appear" && e.1 != "disappear") {
            for text in &text {
                let doc = deck(effect, text);
                let class = doc.slides[0].animations[0].class;
                // By paragraph the first click takes the first paragraph only.
                let (frames, before, after) = play(&doc, &[0.0, 0.37, 1.0]);
                let [first, middle, last] = &frames[..] else { panic!() };
                let (start, end) = (differing(first, &before), differing(last, &after));
                // A grown or turned piece is enlarged from its picture, not drawn anew.
                let rough = if class == AnimClass::Emphasis { 3 * few } else { few };
                if end > rough || class == AnimClass::Entrance && start > few {
                    wrong.push(format!("{name} {text}: {start} at the start, {end} at the end"));
                }
                if differing(middle, &before) == 0 && differing(middle, &after) == 0 {
                    wrong.push(format!("{name} {text}: nothing moves"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn letters_come_in_one_after_another() {
        let doc = deck("appear", &json!({"textSteps": "letter", "gap": 1}));
        let (frames, before, after) = play(&doc, &[0.01, 0.3, 0.6, 1.0]);
        let missing: Vec<usize> = frames.iter().map(|f| differing(f, &after)).collect();
        assert!(differing(&frames[0], &before) > 0 && missing.windows(2).all(|w| w[0] > w[1]), "{missing:?}");
        assert!(differing(&frames[3], &after) < 50);
    }
}
