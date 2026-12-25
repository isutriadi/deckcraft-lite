//! What lies around the slide: the outline and the notes, which are text broken into rows, and the
//! small pictures of the slides pane and the slide sorter.
use std::collections::HashMap;
use std::sync::Arc;

use deckcraft_engine::TextSel;
use deckcraft_model::text::TextBody;
use deckcraft_model::{PhType, Presentation, Shape, ShapeId, Slide, SlideId};
use deckcraft_render::RenderOpts;

use crate::canvas::{Canvas, DARK, INK, LIGHT, R, SELECT, SHADE};
use crate::fonts::{Type, UI, UI_BOLD, fonts};
use crate::view::pixels;

pub(crate) const ROW_H: i32 = 16;
const BASE: i32 = 12;
/// Where the text of the outline starts, after the slide's number and mark.
const TEXT_X: i32 = 44;
const LEVEL: i32 = 12;
/// Small pictures kept. Those of slides out of sight are drawn again when needed.
const KEPT: usize = 48;
pub(crate) const THUMB_W: i32 = 120;

/// A paragraph to be broken into rows.
pub(crate) struct Para {
    /// The text it belongs to: an index into [`Outline::blocks`], or 0.
    pub block: usize,
    pub para: usize,
    pub text: String,
    pub x: i32,
    pub bold: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub block: usize,
    pub para: usize,
    /// Characters of the paragraph.
    pub from: usize,
    pub to: usize,
    pub x: i32,
    pub y: i32,
    bold: bool,
    text: String,
}

/// Text in rows, from the top of a pane.
#[derive(Default)]
pub(crate) struct Flow {
    pub rows: Vec<Row>,
}

/// Where the rows of a text break, by character: after a space, or inside a word wider than the room.
fn breaks(text: &str, face: Type, room: i32) -> Vec<(usize, usize)> {
    let mut fonts = fonts();
    let (mut out, mut from, mut x, mut word) = (Vec::new(), 0, 0, None);
    for (n, c) in text.chars().enumerate() {
        // A tab shows as a space here.
        let c = if c == '\t' { ' ' } else { c };
        let w = fonts.glyph(face, c).advance;
        if c == '\u{b}' {
            out.push((from, n));
            (from, x, word) = (n + 1, 0, None);
            continue;
        }
        if x + w > room && n > from && c != ' ' {
            let (at, used) = word.unwrap_or((n, x));
            out.push((from, at));
            (from, x, word) = (at, x - used, None);
        }
        x += w;
        if c == ' ' {
            word = Some((n + 1, x));
        }
    }
    out.push((from, text.chars().count().max(from)));
    out
}

impl Row {
    fn face(&self) -> Type {
        if self.bold { UI_BOLD } else { UI }
    }

    /// Where a character of the paragraph starts.
    fn x_of(&self, ch: usize) -> i32 {
        let before: String = self.text.chars().take(ch.saturating_sub(self.from)).collect();
        self.x + fonts().width(self.face(), &before)
    }

    /// The character nearest to `x`.
    fn char_at(&self, x: i32) -> usize {
        let (mut fonts, mut at) = (fonts(), self.x);
        for (i, c) in self.text.chars().enumerate() {
            let w = fonts.glyph(self.face(), c).advance;
            if x < at + w / 2 {
                return self.from + i;
            }
            at += w;
        }
        self.to
    }
}

impl Flow {
    pub fn new(paras: impl IntoIterator<Item = Para>, width: i32) -> Self {
        let mut rows = Vec::new();
        let mut y = 4;
        for p in paras {
            let face = if p.bold { UI_BOLD } else { UI };
            for (from, to) in breaks(&p.text, face, (width - p.x - 6).max(24)) {
                let text = p.text.chars().skip(from).take(to - from).map(|c| if c == '\t' { ' ' } else { c }).collect();
                rows.push(Row { block: p.block, para: p.para, from, to, x: p.x, y, bold: p.bold, text });
                y += ROW_H;
            }
        }
        Self { rows }
    }

    pub fn height(&self) -> i32 {
        self.rows.last().map_or(0, |r| r.y + ROW_H + 4)
    }

    /// The row a place in the text is on. At a break it is on the later one.
    pub fn row_of(&self, block: usize, (para, ch): (usize, usize)) -> Option<usize> {
        self.rows.iter().rposition(|r| r.block == block && r.para == para && r.from <= ch)
    }

    /// The row and the character at a place of the pane.
    pub fn at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let last = self.rows.len().checked_sub(1)?;
        let row = ((y - 4).div_euclid(ROW_H)).clamp(0, last as i32) as usize;
        Some((row, self.rows[row].char_at(x)))
    }

    /// The place one row up or down, or at an end of the row.
    pub fn step(&self, block: usize, at: (usize, usize), way: Way) -> Option<(usize, (usize, usize))> {
        let row = self.row_of(block, at)?;
        let here = &self.rows[row];
        let to = match way {
            Way::Start => return Some((row, (at.0, here.from))),
            Way::End => {
                // The end of a broken row is before the space it breaks at.
                let wrapped = self.rows.get(row + 1).is_some_and(|r| (r.block, r.para) == (block, at.0));
                return Some((row, (at.0, if wrapped { here.to.saturating_sub(1).max(here.from) } else { here.to })));
            }
            Way::Up => row.checked_sub(1)?,
            Way::Down => row + 1,
        };
        let there = self.rows.get(to)?;
        Some((to, (there.para, there.char_at(here.x_of(at.1)))))
    }

    /// The rows in `area`, scrolled down by `scroll`, with the marked text or the caret.
    pub fn draw(&self, c: &mut Canvas, area: R, scroll: i32, sel: Option<(usize, &TextSel)>) {
        for row in &self.rows {
            let y = area.y + row.y - scroll;
            if y + ROW_H <= area.y || y >= area.bottom() {
                continue;
            }
            let x = area.x + row.x;
            let mine = sel.filter(|s| s.0 == row.block).map(|s| s.1);
            if let Some(t) = mine.filter(|t| t.is_range()) {
                let (a, b) = t.ordered();
                let from = if a.0 < row.para { 0 } else { a.1 };
                let to = if b.0 > row.para { usize::MAX } else { b.1 };
                if a.0 <= row.para && b.0 >= row.para && from <= row.to && to > row.from {
                    let (l, r) = (row.x_of(from.max(row.from)), row.x_of(to.min(row.to)));
                    c.fill(R::new(area.x + l, y, r - l + if to > row.to { 4 } else { 0 }, ROW_H), 0xb8c8e8);
                }
            }
            c.write((x, y + BASE), &row.text, row.face(), INK);
        }
        if let Some((block, t)) = sel.filter(|s| !s.1.is_range())
            && let Some(row) = self.row_of(block, t.caret).and_then(|i| self.rows.get(i))
        {
            c.fill(R::new(area.x + row.x_of(t.caret.1), area.y + row.y - scroll, 1, ROW_H - 1), INK);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Way {
    Up,
    Down,
    Start,
    End,
}

/// A text of the outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Block {
    pub slide: usize,
    pub shape: Option<ShapeId>,
    pub title: bool,
}

/// The titles and body texts of all slides.
#[derive(Default)]
pub(crate) struct Outline {
    pub blocks: Vec<Block>,
    pub flow: Flow,
    of: Option<(Arc<Presentation>, i32)>,
}

fn is_title(s: &Shape) -> bool {
    s.ph.as_ref().is_some_and(|p| matches!(p.kind, PhType::Title | PhType::CtrTitle))
}

/// A text the outline shows.
fn is_body(s: &Shape) -> bool {
    s.ph.as_ref().is_some_and(|p| matches!(p.kind, PhType::Body | PhType::SubTitle | PhType::Obj)) && s.text.is_some()
}

fn paragraphs(body: Option<&TextBody>) -> Vec<(u8, String)> {
    let all: Vec<_> = body.map(|b| b.paragraphs.iter().map(|p| (p.level, p.text())).collect()).unwrap_or_default();
    if all.is_empty() { vec![(0, String::new())] } else { all }
}

impl Outline {
    /// Take the presentation. True if it has to be drawn again.
    pub fn update(&mut self, doc: &Arc<Presentation>, width: i32) -> bool {
        if self.of.as_ref().is_some_and(|(d, w)| Arc::ptr_eq(d, doc) && *w == width) {
            return false;
        }
        self.of = Some((doc.clone(), width));
        self.blocks.clear();
        let mut paras = Vec::new();
        for (slide, s) in doc.slides.iter().enumerate() {
            let title = s.shapes.iter().find(|s| is_title(s));
            let mut add = |shape: Option<&Shape>, title: bool, body: Option<&TextBody>| {
                let block = self.blocks.len();
                self.blocks.push(Block { slide, shape: shape.map(|s| s.id), title });
                for (para, (level, text)) in paragraphs(body).into_iter().enumerate() {
                    let x = TEXT_X + if title { 0 } else { LEVEL * (i32::from(level) + 1) };
                    paras.push(Para { block, para, text, x, bold: title });
                }
            };
            add(title, true, title.and_then(|t| t.text.as_ref()));
            for body in s.shapes.iter().filter(|s| is_body(s) && s.text.as_ref().is_some_and(|t| !t.text().is_empty())) {
                add(Some(body), false, body.text.as_ref());
            }
        }
        self.flow = Flow::new(paras, width);
        true
    }

    /// The text being edited, if the outline shows it.
    pub fn block_of(&self, slide: usize, t: &TextSel) -> Option<usize> {
        self.blocks.iter().position(|b| b.slide == slide && b.shape == Some(t.shape) && !t.notes && t.cell.is_none())
    }

    pub fn top_of(&self, slide: usize) -> Option<i32> {
        self.flow.rows.iter().find(|r| self.blocks[r.block].slide == slide).map(|r| r.y)
    }

    pub fn draw(&self, c: &mut Canvas, area: R, scroll: i32, current: usize, sel: Option<(usize, &TextSel)>) {
        c.fill(area, LIGHT);
        for row in &self.flow.rows {
            let y = area.y + row.y - scroll;
            if y + ROW_H <= area.y || y >= area.bottom() {
                continue;
            }
            let b = self.blocks[row.block];
            if b.title && (row.para, row.from) == (0, 0) {
                let number = (b.slide + 1).to_string();
                let w = c.width(&number, false);
                c.write((area.x + 20 - w, y + BASE), &number, UI, INK);
                let mark = R::new(area.x + 25, y + 3, 14, 10);
                c.fill(mark, if b.slide == current { SELECT } else { LIGHT });
                c.edge(mark, DARK, DARK);
            } else if !b.title && row.from == 0 {
                c.fill(R::new(area.x + row.x - 8, y + 7, 3, 3), INK);
            }
        }
        self.flow.draw(c, area, scroll, sel);
    }
}

/// The notes of a slide in rows.
pub(crate) fn notes(body: &TextBody, width: i32) -> Flow {
    let paras = paragraphs(Some(body)).into_iter().enumerate();
    Flow::new(paras.map(|(para, (level, text))| Para { block: 0, para, text, x: 6 + LEVEL * i32::from(level), bold: false }), width)
}

struct Thumb {
    slide: Arc<Slide>,
    look: u64,
    px: Vec<u32>,
    used: u64,
}

/// Small pictures of slides, drawn when nothing else is to be done.
#[derive(Default)]
pub(crate) struct Thumbs {
    kept: HashMap<SlideId, Thumb>,
    /// Counts the changes that all slides show: the design, the size.
    look: u64,
    of: Option<Arc<Presentation>>,
    clock: u64,
    pub h: i32,
}

impl Thumbs {
    pub fn update(&mut self, doc: &Arc<Presentation>) {
        if let Some(old) = &self.of {
            if Arc::ptr_eq(old, doc) {
                return;
            }
            let same = old.slide_size == doc.slide_size
                && old.masters.len() == doc.masters.len()
                && old.masters.iter().zip(&doc.masters).all(|(a, b)| Arc::ptr_eq(a, b))
                && old.first_slide_number == doc.first_slide_number;
            self.look += u64::from(!same);
        }
        let ratio = doc.slide_size.height / doc.slide_size.width;
        self.h = if ratio.is_finite() { (f64::from(THUMB_W) * ratio).round().clamp(20.0, 400.0) as i32 } else { THUMB_W };
        self.of = Some(doc.clone());
    }

    fn ready(&self, slide: &Arc<Slide>) -> bool {
        self.kept.get(&slide.id).is_some_and(|t| t.look == self.look && (Arc::ptr_eq(&t.slide, slide) || t.slide == *slide))
    }

    /// The first of these slides without a picture of how it looks now.
    pub fn missing(&self, slides: impl IntoIterator<Item = usize>) -> Option<usize> {
        let doc = self.of.as_ref()?;
        slides.into_iter().find(|i| doc.slides.get(*i).is_some_and(|s| !self.ready(s)))
    }

    pub fn draw_slide(&mut self, index: usize) {
        let Some((doc, slide)) = self.of.clone().and_then(|d| d.slides.get(index).cloned().map(|s| (d, s))) else { return };
        let scale = f64::from(THUMB_W) / doc.slide_size.width.max(1.0);
        let opts = RenderOpts { scale, size: Some((THUMB_W as u32, self.h as u32)), ..RenderOpts::default() };
        let px = pixels(&deckcraft_render::render_slide(&doc, index, &opts)).collect();
        self.clock += 1;
        if self.kept.len() >= KEPT
            && let Some(old) = self.kept.iter().min_by_key(|t| t.1.used).map(|t| *t.0)
        {
            self.kept.remove(&old);
        }
        self.kept.insert(slide.id, Thumb { slide, look: self.look, px, used: self.clock });
    }

    /// The slide's picture at `r`: the last one it had, until the new one is drawn.
    pub fn paint(&mut self, c: &mut Canvas, r: R, id: SlideId) {
        self.clock += 1;
        match self.kept.get_mut(&id).filter(|t| t.px.len() == (r.w * r.h) as usize) {
            Some(t) => {
                t.used = self.clock;
                c.paste(r, &t.px);
            }
            None => c.fill(r, LIGHT),
        }
    }
}

/// Slides in rows and columns.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Tiles {
    pub area: R,
    pub scroll: i32,
    cols: i32,
    cell: (i32, i32),
}

impl Tiles {
    /// As many columns as fit, or one for the pane beside the slide.
    pub fn new(area: R, one: bool, scroll: i32, h: i32) -> Self {
        let cell = if one { (area.w, h + 12) } else { (THUMB_W + 26, h + 34) };
        Self { area, scroll, cols: (area.w / cell.0).max(1), cell }
    }

    pub fn cols(self) -> i32 {
        self.cols
    }

    pub fn height(self, n: usize) -> i32 {
        (n as i32 + self.cols - 1) / self.cols * self.cell.1 + 8
    }

    /// The picture's place in the window.
    pub fn place(self, i: usize) -> R {
        let (col, row) = (i as i32 % self.cols, i as i32 / self.cols);
        let left = if self.cols == 1 { self.area.w - THUMB_W - 8 } else { 13 };
        R::new(self.area.x + col * self.cell.0 + left, self.area.y + row * self.cell.1 + 8 - self.scroll, THUMB_W, self.picture())
    }

    fn picture(self) -> i32 {
        self.cell.1 - if self.cell.0 == THUMB_W + 26 { 34 } else { 12 }
    }

    pub fn at(self, x: i32, y: i32, n: usize) -> Option<usize> {
        if !self.area.has(x, y) {
            return None;
        }
        self.visible(n).find(|i| self.place(*i).inset(-6).has(x, y))
    }

    /// Between which slides something dropped here goes.
    pub fn gap(self, x: i32, y: i32, n: usize) -> usize {
        let row = (y - self.area.y + self.scroll - 8).max(0);
        if self.cols == 1 {
            return ((row + self.cell.1 / 2) / self.cell.1).min(n as i32) as usize;
        }
        let col = ((x - self.area.x + self.cell.0 / 2) / self.cell.0).clamp(0, self.cols);
        (row / self.cell.1 * self.cols + col).min(n as i32) as usize
    }

    /// The line that shows a gap.
    pub fn line(self, gap: usize) -> R {
        if self.cols == 1 {
            let r = self.place(gap);
            return R::new(r.x - 4, r.y - 7, r.w + 8, 2);
        }
        // After the last slide of a row rather than before the first of the next.
        let (at, right) = if gap > 0 && gap as i32 % self.cols == 0 { (gap - 1, true) } else { (gap, false) };
        let r = self.place(at);
        R::new(if right { r.right() + 12 } else { r.x - 14 }, r.y - 4, 2, r.h + 8)
    }

    pub fn visible(self, n: usize) -> impl Iterator<Item = usize> {
        let first = (self.scroll / self.cell.1 * self.cols).max(0) as usize;
        let rows = self.area.h / self.cell.1 + 2;
        first..(first + (rows * self.cols) as usize).min(n)
    }

    /// How far to scroll so that a slide is in sight.
    pub fn reveal(self, i: usize) -> i32 {
        let top = i as i32 / self.cols * self.cell.1;
        self.scroll.clamp((top + self.cell.1 + 4 - self.area.h).max(0), top.max((top + self.cell.1 + 4 - self.area.h).max(0)))
    }
}

/// The frame and number of a slide's small picture.
pub(crate) fn frame(c: &mut Canvas, r: R, (number, hidden): (usize, bool), (chosen, current): (bool, bool), below: bool) {
    c.edge(r.inset(-1), DARK, DARK);
    if chosen {
        c.frame(r.inset(-4), 2, SELECT);
    } else if current {
        c.edge(r.inset(-3), SELECT, SELECT);
    }
    let text = number.to_string();
    let w = c.width(&text, false);
    let at = if below { (r.right() - w, r.bottom() + 5) } else { (r.x - 10 - w, r.y) };
    c.text(at.0, at.1, &text, INK);
    if hidden {
        // A struck number, as on a slide the show leaves out.
        c.edge(R::new(at.0 - 3, at.1 + 1, w + 6, 16), SHADE, SHADE);
        c.line((at.0 - 3, at.1 + 1), (at.0 + w + 2, at.1 + 16), INK, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{Flow, Outline, Para, Tiles, Way};
    use crate::canvas::R;
    use deckcraft_engine::Session;
    use serde_json::json;

    fn flow(text: &str, width: i32) -> Flow {
        Flow::new([Para { block: 0, para: 0, text: text.into(), x: 6, bold: false }], width)
    }

    #[test]
    fn rows_break_at_spaces_and_keep_every_letter() {
        let text = "Laporan tahunan pemeliharaan jembatan sangatpanjangsekalitanpaspasi";
        let f = flow(text, 130);
        assert!(f.rows.len() > 3);
        assert_eq!(f.rows.iter().map(|r| r.text.as_str()).collect::<String>(), text);
        assert!(f.rows[0].text.ends_with(' '));
        assert_eq!(f.rows.windows(2).filter(|w| w[0].to != w[1].from).count(), 0);
    }

    #[test]
    fn the_caret_goes_up_and_down_and_to_the_ends_of_a_row() {
        let f = flow("satu dua tiga empat lima enam tujuh delapan", 110);
        let (row, at) = f.step(0, (0, 2), Way::Down).expect("a second row");
        assert_eq!(row, 1);
        // Letters differ in width, so the caret may come back beside the letter it left.
        assert!((1..=3).contains(&f.step(0, at, Way::Up).expect("back").1.1));
        assert_eq!(f.step(0, (0, 2), Way::Up), None);
        let end = f.step(0, (0, 2), Way::End).expect("an end").1;
        assert_eq!(f.row_of(0, end), Some(0));
        let (row, ch) = f.at(6, f.rows[1].y + 2).expect("a place");
        assert_eq!((row, ch), (1, f.rows[1].from));
    }

    #[test]
    fn the_outline_has_a_title_for_each_slide_and_its_text() {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Rencana", "body": "Satu\nDua"})).expect("a slide");
        let mut o = Outline::default();
        let doc = s.active().expect("open").doc.clone();
        assert!(o.update(&doc, 200) && !o.update(&doc, 200));
        assert_eq!(o.blocks.iter().filter(|b| b.title).map(|b| b.slide).collect::<Vec<_>>(), [0, 1]);
        let texts: Vec<_> = o.flow.rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["", "Rencana", "Satu", "Dua"]);
        assert!(o.flow.rows[2].x > o.flow.rows[1].x);
    }

    #[test]
    fn tiles_are_found_where_they_are_drawn_and_dropped_between() {
        for one in [true, false] {
            let t = Tiles::new(R::new(10, 40, if one { 160 } else { 640 }, 400), one, 30, 68);
            for i in t.visible(20) {
                let r = t.place(i);
                let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
                if t.area.has(x, y) {
                    assert_eq!(t.at(x, y, 20), Some(i));
                }
            }
            let below = if one { (20, t.place(2).bottom() + 6) } else { (t.place(2).right() + 13, t.place(2).y + 5) };
            assert_eq!(t.gap(below.0, below.1, 20), 3);
            let far = Tiles { scroll: t.reveal(19), ..t };
            assert!(far.place(19).bottom() <= far.area.bottom() && far.place(19).y >= far.area.y);
        }
    }
}
