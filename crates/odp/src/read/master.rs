//! Masters: our own as they were, and one made from each look that other programs' master pages have.

use std::collections::HashMap;
use std::sync::Arc;

use craft_xml::El;
use deckcraft_color::SchemeSlot;
use deckcraft_model::text::{Bullet, LevelStyle, RunKind};
use deckcraft_model::{Background, Fill, LayoutId, LayoutType, MediaId, PhType, Placeholder, Shape, ShapeId, Theme, defaults};

use super::Reader;
use super::look::{Colors, para_props};
use super::styles::{Chain, Part};
use crate::names::THEME_COLORS;
use crate::theme::{Masters, PART};

/// What was made of a master page.
#[derive(Clone)]
pub(super) struct Made {
    /// The master, by its place in the presentation.
    pub master: usize,
    /// Its date, footer and number, for the slides that show them.
    footers: Vec<Shape>,
}

/// The master pages met so far.
#[derive(Default)]
pub(super) struct Seen {
    by_name: HashMap<String, Made>,
    /// Masters by all that is seen of them: programs without layouts have a master page for each.
    by_look: HashMap<String, usize>,
}

impl<'a> Reader<'a> {
    /// DeckCraft's own masters, when the file has them: their layouts, by id as written.
    pub(super) fn own_masters(&mut self) -> HashMap<String, LayoutId> {
        let read = self.z.read(PART).ok().flatten().and_then(|b| serde_json::from_slice::<Masters>(&b).ok());
        let Some(mut m) = read.filter(|m| !m.masters.is_empty()) else { return HashMap::new() };
        self.p.next_id = m.top_id().saturating_add(1);
        let files = std::mem::take(&mut m.pictures);
        let mut ids: HashMap<u32, MediaId> = HashMap::new();
        for (id, file) in files {
            if let Some(media) = self.media(&file) {
                ids.insert(id, media);
            }
        }
        m.pictures_mut(&mut |f| f.media = ids.get(&f.media.0).copied().unwrap_or_default());
        let layouts = m.masters.iter().flat_map(|m| m.layouts.iter().map(|l| (l.id.to_string(), l.id))).collect();
        self.p.default_text_style = m.text;
        self.p.header_footer = m.header_footer;
        self.p.notes_size = m.notes_size;
        self.p.table_styles = m.table_styles;
        self.p.show = m.show;
        self.p.first_slide_number = m.first_slide_number;
        self.p.masters = m.masters.into_iter().map(Arc::new).collect();
        layouts
    }

    pub(super) fn plain_master(&mut self) -> usize {
        self.add_master(Theme::default())
    }

    fn add_master(&mut self, theme: Theme) -> usize {
        let (m, next) = defaults::build_master(self.p.slide_size, theme, self.p.next_id.max(1));
        self.p.next_id = next;
        self.p.masters.push(Arc::new(m));
        self.p.masters.len() - 1
    }

    /// The master for a master page: a new one, or one that looks the same.
    pub(super) fn master_page(&mut self, e: Option<&'a El>, seen: &mut Seen) -> Made {
        let name = e.and_then(|e| e.attr("style:name")).unwrap_or_default().to_string();
        if let Some(m) = seen.by_name.get(&name) {
            return m.clone();
        }
        let made = match e {
            Some(e) => self.make(e, &name, seen),
            None => Made { master: self.plain_master(), footers: vec![] },
        };
        seen.by_name.insert(name, made.clone());
        made
    }

    fn make(&mut self, e: &'a El, name: &str, seen: &mut Seen) -> Made {
        let title = self.styles.chain(Part::Masters, "presentation", Some(&format!("{name}-title")));
        let body = self.styles.chain(Part::Masters, "presentation", Some(&format!("{name}-outline1")));
        let mut theme = Theme::default();
        colors(e, &mut theme);
        for (font, c) in [(&mut theme.fonts.major.latin, &title), (&mut theme.fonts.minor.latin, &body)] {
            if let Some(f) = self.styles.font(c, "fo:font-family", "style:font-name") {
                *font = f;
            }
        }
        // Read with the colours of the master to be.
        let next = self.p.next_id;
        let at = self.add_master(theme);
        if let Some(m) = self.p.masters.get(at) {
            self.colors = Colors::of(m);
        }
        let page = self.styles.chain(Part::Masters, "drawing-page", e.attr("draw:style-name"));
        let back = self.styles.chain(Part::Masters, "presentation", Some(&format!("{name}-background")));
        let mut fill = None;
        for c in [page, back] {
            let own = Chain(c.0.into_iter().filter(|s| s.name == "style:style").collect());
            fill = fill.or_else(|| self.fill(&own, Part::Masters, None).filter(|f| *f != Fill::None));
        }
        let mut decor = vec![];
        self.shapes(e, Part::Masters, 0, &mut decor);
        self.footers = true;
        let mut all = vec![];
        for f in e.children("draw:frame").filter(|f| f.has_attr("presentation:class")) {
            all.extend(self.shape(f, Part::Masters, 0));
        }
        self.footers = false;

        let look = self.looks(at, &fill, &decor);
        if let Some(same) = seen.by_look.get(&look).copied() {
            self.p.masters.truncate(at);
            self.p.next_id = self.p.next_id.max(next);
            return Made { master: same, footers: footers(all) };
        }
        seen.by_look.insert(look, at);
        let level = |r: &Self, c: &Chain<'a>, font: &str, list: Option<usize>| {
            let mut para = para_props(c);
            para.bullet = Some(Bullet::None);
            if let Some(n) = list {
                let n = n.to_string();
                let def = c.0.iter().find_map(|s| s.child("style:graphic-properties")?.child("text:list-style"));
                if let Some(d) = def.and_then(|l| l.elements().find(|d| d.attr("text:level") == Some(n.as_str()))) {
                    r.level(d, c, &mut para);
                }
            }
            LevelStyle { para, run: deckcraft_model::RunProps { font: Some(font.into()), lang: None, ..r.run_props(c) } }
        };
        let mut levels = vec![];
        if body.0.iter().any(|s| s.name == "style:style") {
            for n in 1..=9 {
                let c = self.styles.chain(Part::Masters, "presentation", Some(&format!("{name}-outline{n}")));
                levels.push(level(self, &c, "+mn-lt", Some(n)));
            }
        }
        let title = title.0.iter().any(|s| s.name == "style:style").then(|| level(self, &title, "+mj-lt", None));
        if let Some(slot) = self.p.masters.get_mut(at) {
            let m = Arc::make_mut(slot);
            m.name = e.attr("style:display-name").unwrap_or(name).to_string();
            if let Some(t) = title {
                m.title_style.set(0, t);
            }
            for (n, l) in (0u8..).zip(levels) {
                m.body_style.set(n, l);
            }
            m.background = fill.map(|fill| Background::Fill { fill });
            boxes(m, &all);
            decor.append(&mut m.shapes);
            m.shapes = decor;
        }
        self.simplify_master(at);
        Made { master: at, footers: footers(all) }
    }

    /// All that is seen of a master, to tell whether two are the same.
    fn looks(&self, at: usize, fill: &Option<Fill>, decor: &[Shape]) -> String {
        let theme = self.p.masters.get(at).map(|m| (&m.theme.colors.colors, &m.theme.fonts));
        let plain: Vec<Shape> = decor
            .iter()
            .map(|s| {
                let mut s = s.clone();
                clear_ids(&mut s, 0);
                s
            })
            .collect();
        serde_json::to_string(&(theme, fill, plain)).unwrap_or_default()
    }

    /// Picks the layout that has the slide's placeholders, and tells each which of the layout's it is.
    pub(super) fn settle(&self, master: usize, page: Option<&El>, shapes: &mut [Shape]) -> LayoutId {
        let Some(m) = self.p.masters.get(master) else { return LayoutId::default() };
        let count = |f: &dyn Fn(PhType) -> bool| shapes.iter().filter(|s| s.ph_type().is_some_and(f)).count();
        let title = count(&PhType::is_title) > 0;
        let sub = count(&|k| k == PhType::SubTitle) > 0;
        let bodies = count(&super::is_content);
        // A file that went through another program still has the layouts' names on its master pages.
        let shown = page.and_then(|p| p.attr("style:display-name")).unwrap_or_default();
        let fits = |l: &&deckcraft_model::Layout| l.shapes.iter().filter(|s| s.ph_type().is_some_and(super::is_content)).count() >= bodies;
        let named = m.layouts.iter().find(|l| shown.strip_prefix(&l.name).is_some_and(|rest| rest.is_empty() || rest.starts_with(" ("))).filter(fits);
        let kind = match (title, sub, bodies) {
            (_, true, _) => LayoutType::Title,
            (true, _, 0) => LayoutType::TitleOnly,
            (false, _, 0) => LayoutType::Blank,
            (_, _, 1) => LayoutType::TitleAndContent,
            (_, _, 2) => LayoutType::TwoContent,
            _ => LayoutType::Comparison,
        };
        let Some(l) = named.or_else(|| m.layouts.iter().find(|l| l.kind == kind)).or(m.layouts.first()) else { return LayoutId::default() };
        let mut places = l.shapes.iter().filter_map(|s| s.ph.as_ref()).filter(|p| super::is_content(p.kind));
        let mut titled = false;
        for s in shapes {
            let Some(ph) = &mut s.ph else { continue };
            let there = if ph.kind.is_title() {
                l.shapes.iter().filter_map(|s| s.ph.as_ref()).find(|p| p.kind.is_title()).filter(|_| !std::mem::replace(&mut titled, true))
            } else if ph.kind.is_footer_kind() {
                l.shapes.iter().filter_map(|s| s.ph.as_ref()).find(|p| p.kind == ph.kind)
            } else {
                places.next()
            };
            match there {
                Some(p) => *ph = Placeholder { kind: p.kind, idx: p.idx, ..Default::default() },
                // More than the layout has: a text box like any other.
                None => {
                    s.ph = None;
                    s.text_box = true;
                }
            }
        }
        l.id
    }

    /// The date, footer and number that a slide shows out of its master page.
    pub(super) fn stand_in_footers(&mut self, page: &El, style: &Chain<'a>, of: &Made, shapes: &mut Vec<Shape>) {
        let decls = |name: Option<&str>, kind: &str| {
            let all = self.declarations.iter().filter(|d| d.name == kind);
            let d = all.into_iter().find(|d| d.attr("presentation:name") == name)?;
            Some((d.text().trim().to_string(), d.attr("presentation:source") == Some("current-date")))
        };
        let footer = decls(page.attr("presentation:use-footer-name"), "presentation:footer-decl");
        let date = decls(page.attr("presentation:use-date-time-name"), "presentation:date-time-decl");
        for f in &of.footers {
            let (part, text) = match f.ph_type() {
                Some(PhType::Footer) => ("footer", footer.clone().map(|f| (f.0, RunKind::Text))),
                Some(PhType::Date) => {
                    let field = |now| if now { RunKind::Field { field: "datetime1".into() } } else { RunKind::Text };
                    ("date-time", date.clone().map(|(t, now)| (t, field(now))))
                }
                Some(PhType::SlideNum) => ("page-number", Some(("‹#›".to_string(), RunKind::Field { field: "slidenum".into() }))),
                _ => continue,
            };
            let on = style.graphic(&format!("presentation:display-{part}"));
            // The number is shown only where the page asks for it.
            if on == Some("false") || (part == "page-number" && on != Some("true")) {
                continue;
            }
            let Some((text, kind)) = text.filter(|(t, k)| !t.is_empty() || *k != RunKind::Text) else { continue };
            let mut s = f.clone();
            let Some(id) = self.p.alloc_id() else { return };
            s.id = ShapeId(id);
            let mut run = s.text.as_ref().and_then(|t| t.paragraphs.first()?.runs.first().cloned()).unwrap_or_else(|| deckcraft_model::Run::new(""));
            (run.text, run.kind) = (text, kind);
            if let Some(t) = &mut s.text {
                t.paragraphs.truncate(1);
                if t.paragraphs.is_empty() {
                    t.paragraphs.push(Default::default());
                }
                if let Some(p) = t.paragraphs.first_mut() {
                    p.runs = vec![run];
                }
            }
            shapes.push(s);
        }
    }
}

fn footers(all: Vec<Shape>) -> Vec<Shape> {
    all.into_iter().filter(|s| s.ph_type().is_some_and(PhType::is_footer_kind)).collect()
}

fn clear_ids(s: &mut Shape, depth: usize) {
    s.id = ShapeId(0);
    if depth < 64 {
        for c in s.children_mut().into_iter().flatten() {
            clear_ids(c, depth + 1);
        }
    }
}

/// The theme's colours, when the master page has a theme.
fn colors(e: &El, theme: &mut Theme) {
    let Some(list) = e.path(&["loext:theme", "loext:theme-colors"]) else { return };
    for c in list.children("loext:color") {
        let slot = THEME_COLORS.iter().find(|(_, n)| Some(*n) == c.attr("loext:name")).and_then(|(s, _)| SchemeSlot::from_xml(s));
        if let (Some(slot), Some(rgb)) = (slot, c.attr("loext:color").and_then(super::look::color)) {
            theme.colors.set(slot, rgb);
        }
    }
    if let Some(n) = list.attr("loext:name") {
        theme.colors.name = n.into();
        theme.name = n.into();
    }
}

/// Puts the title and text of the master, and of the layouts that have them at the usual place, where
/// the master page has them.
fn boxes(m: &mut deckcraft_model::Master, there: &[Shape]) {
    let of = |title: bool| there.iter().find(|s| s.ph_type().is_some_and(|k| k.is_title() == title && !k.is_footer_kind())).and_then(|s| s.xfrm);
    let (title, body) = (of(true), of(false));
    let put = |shapes: &mut [Shape], with_body: bool| {
        for s in shapes {
            match s.ph_type() {
                Some(PhType::Title) if title.is_some() => s.xfrm = title,
                Some(PhType::Body | PhType::Obj) if with_body && body.is_some() => s.xfrm = body,
                _ => {}
            }
        }
    };
    put(&mut m.shapes, true);
    for l in &mut m.layouts {
        match l.kind {
            LayoutType::TitleAndContent => put(&mut l.shapes, true),
            LayoutType::TwoContent | LayoutType::TitleOnly => put(&mut l.shapes, false),
            _ => {}
        }
    }
}
