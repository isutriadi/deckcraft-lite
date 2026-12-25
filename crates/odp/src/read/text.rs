//! Paragraphs, lists and runs.

use craft_xml::{El, Node};
use deckcraft_model::text::{Action, Bullet, Hyperlink, ParaProps, RunKind, safe_url};
use deckcraft_model::{ColorRef, Paragraph, Run, RunProps, TextBody};

use super::Reader;
use super::look::{color, own_value, para_props};
use super::styles::{Chain, Part, len, percent};
use crate::write::NUMBERS;

/// Most paragraphs a text may have.
const MAX_PARAGRAPHS: usize = 100_000;

/// What the text of a box builds on.
#[derive(Clone)]
pub(super) struct Base<'a> {
    pub part: Part,
    /// The box's own style.
    pub shape: Chain<'a>,
    /// The master page's name when this is an outline, whose levels have styles of their own.
    pub outline: Option<String>,
}

/// Where in the lists a paragraph is.
#[derive(Clone, Copy, Default)]
struct Place<'a> {
    /// How many lists it is in.
    depth: usize,
    style: Option<&'a str>,
    /// Without a bullet of its own: a list's header, or a further paragraph of an item.
    plain: bool,
}

/// The runs of a paragraph being read.
#[derive(Default)]
struct Line {
    runs: Vec<Run>,
    /// The last character was white space, so that the next is folded into it.
    folds: bool,
}

impl<'a> Reader<'a> {
    pub(super) fn text(&mut self, e: &'a El, base: &Base<'a>) -> TextBody {
        let mut out = vec![];
        self.blocks(e, base, Place::default(), &mut out, 0);
        TextBody { paragraphs: out, ..Default::default() }
    }

    fn blocks(&mut self, e: &'a El, base: &Base<'a>, at: Place<'a>, out: &mut Vec<Paragraph>, nested: usize) {
        if nested > 64 {
            return;
        }
        let mut first = true;
        for c in e.elements() {
            if out.len() >= MAX_PARAGRAPHS {
                return;
            }
            match c.name.as_str() {
                "text:p" | "text:h" => {
                    let place = Place { plain: at.plain || (at.depth > 0 && !first), ..at };
                    out.push(self.paragraph(c, base, place));
                    first = false;
                }
                "text:list" => {
                    let place = Place { depth: at.depth + 1, style: c.attr("text:style-name").or(at.style), plain: false };
                    self.blocks(c, base, place, out, nested + 1);
                }
                "text:list-item" => self.blocks(c, base, Place { plain: false, ..at }, out, nested + 1),
                "text:list-header" => self.blocks(c, base, Place { plain: true, ..at }, out, nested + 1),
                "text:section" => self.blocks(c, base, at, out, nested + 1),
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, e: &'a El, base: &Base<'a>, at: Place<'a>) -> Paragraph {
        let level = at.depth.saturating_sub(1).min(8);
        let mut chain = self.styles.chain(base.part, "paragraph", e.attr("text:style-name"));
        if let Some(m) = &base.outline {
            chain = chain.over(&self.styles.chain(base.part, "presentation", Some(&format!("{m}-outline{}", level + 1))));
        }
        let chain = chain.over(&base.shape);
        let mut props = para_props(&chain);
        props.bullet = Some(Bullet::None);
        if at.depth > 0 {
            self.list_level(&chain, base, at, level, &mut props);
        }
        let mut line = Line { folds: true, ..Default::default() };
        self.inline(e, &chain, base.part, None, &mut line, 0);
        // White space at the end is not shown.
        if line.folds
            && let Some(r) = line.runs.last_mut()
            && r.kind == RunKind::Text
            && r.text.ends_with(' ')
            && !ends_in_space(e)
        {
            r.text.pop();
        }
        let mut p = Paragraph { level: level as u8, props, runs: line.runs, ..Default::default() };
        p.normalize();
        if p.runs.is_empty() {
            p.end_props = self.run_props(&chain);
        }
        p
    }

    /// The bullet and the room it has.
    fn list_level(&self, chain: &Chain<'a>, base: &Base<'a>, at: Place<'a>, level: usize, p: &mut ParaProps) {
        let named = at.style.and_then(|n| self.styles.find(base.part, "text:list-style", n));
        // An outline's list may be in the style of its box.
        let list = named.or_else(|| base.shape.0.iter().find_map(|s| s.child("style:graphic-properties")?.child("text:list-style")));
        let n = (level + 1).to_string();
        let Some(def) = list.and_then(|l| l.elements().find(|d| d.attr("text:level") == Some(n.as_str()))) else { return };
        self.level(def, chain, p);
        if at.plain {
            p.bullet = Some(Bullet::None);
        }
    }

    pub(super) fn level(&self, def: &'a El, chain: &Chain<'a>, p: &mut ParaProps) {
        if let Some(room) = def.child("style:list-level-properties") {
            let of = |e: &El, k: &str| e.attr(k).and_then(len);
            let aligned = room.child("style:list-level-label-alignment");
            if let Some(a) = aligned.filter(|_| room.attr("text:list-level-position-and-space-mode") == Some("label-alignment")) {
                // The paragraph's own margins count before the list's.
                if chain.para("fo:margin-left").is_none() {
                    p.margin_left = of(a, "fo:margin-left").or(p.margin_left);
                }
                if chain.para("fo:text-indent").is_none() {
                    p.indent = of(a, "fo:text-indent").or(p.indent);
                }
            } else {
                let (before, label) = (of(room, "text:space-before").unwrap_or(0.0), of(room, "text:min-label-width").unwrap_or(0.0));
                p.margin_left = Some(p.margin_left.unwrap_or(0.0) + before + label);
                p.indent = Some(p.indent.unwrap_or(0.0) - label);
            }
        }
        let format = def.attr("style:num-format").unwrap_or_default();
        p.bullet = Some(match def.local() {
            "list-level-style-bullet" => {
                let c = def.attr("text:bullet-char").and_then(|c| c.chars().next()).unwrap_or('•');
                // Characters of a symbol font, which others do not have.
                let c = if ('\u{e000}'..='\u{f8ff}').contains(&c) { '•' } else { c };
                Bullet::Char { char: c.into() }
            }
            "list-level-style-number" if !format.is_empty() => {
                let kind = NUMBERS.iter().find(|(_, f)| *f == format).map_or("arabic", |(k, _)| k);
                let after = def.attr("style:num-suffix").unwrap_or_default();
                let form = match (def.attr("style:num-prefix").unwrap_or_default().ends_with('('), after.starts_with(')'), after.is_empty()) {
                    (true, true, _) => "ParenBoth",
                    (_, true, _) => "ParenR",
                    (_, _, true) => "Plain",
                    _ => "Period",
                };
                Bullet::AutoNum { scheme: format!("{kind}{form}"), start_at: def.attr_u32("text:start-value").unwrap_or(1).clamp(1, 32767) }
            }
            "list-level-style-image" => Bullet::Char { char: "•".into() },
            _ => Bullet::None,
        });
        if p.bullet == Some(Bullet::None) {
            return;
        }
        let Some(t) = def.child("style:text-properties") else { return };
        let family = t.attr("fo:font-family").map(|f| f.trim_matches(['\'', '"']).to_string());
        p.bullet_font = family.filter(|f| !f.is_empty() && !f.to_ascii_lowercase().contains("symbol"));
        // A large dot of a symbol font at less than half size is the usual bullet.
        let symbol = p.bullet_font.is_none() && t.has_attr("fo:font-family");
        let small = t.attr("fo:font-size").and_then(percent).is_some_and(|v| v < 0.6);
        if symbol && small && matches!(&p.bullet, Some(Bullet::Char { char }) if char == "●") {
            p.bullet = Some(Bullet::Char { char: "•".into() });
            return;
        }
        p.bullet_size = t.attr("fo:font-size").and_then(percent).filter(|v| (v - 1.0).abs() > 0.001).map(|v| v.clamp(0.25, 4.0));
        if t.attr("deckcraft:follows") != Some("color") && t.attr("style:use-window-font-color") != Some("true") {
            p.bullet_color = t.attr("fo:color").and_then(color).map(ColorRef::rgb);
        }
    }

    fn inline(&mut self, e: &'a El, chain: &Chain<'a>, part: Part, link: Option<&Hyperlink>, out: &mut Line, nested: usize) {
        if nested > 64 {
            return;
        }
        let mut props: Option<RunProps> = None;
        for n in &e.children {
            let props = props.get_or_insert_with(|| RunProps { link: link.cloned(), ..self.run_props(chain) });
            let c = match n {
                Node::Text(t) | Node::CData(t) => {
                    out.words(t, props);
                    continue;
                }
                Node::El(c) => c,
                _ => continue,
            };
            match c.name.as_str() {
                "text:span" => {
                    let over = self.styles.chain(part, "text", c.attr("text:style-name")).over(chain);
                    self.inline(c, &over, part, link, out, nested + 1);
                }
                "text:a" => {
                    let link = self.link(c.attr("xlink:href"), c.attr("deckcraft:action"));
                    let link = link.map(|l| Hyperlink { tooltip: c.attr("office:title").unwrap_or_default().into(), ..l });
                    self.inline(c, chain, part, link.as_ref(), out, nested + 1);
                }
                "text:s" => out.push(&" ".repeat(c.attr_u32("text:c").unwrap_or(1).clamp(1, 1000) as usize), props),
                "text:tab" => out.push("\t", props),
                "text:line-break" => {
                    out.runs.push(Run { text: String::new(), props: props.clone(), kind: RunKind::Break });
                    out.folds = true;
                }
                "text:page-number" => out.field("slidenum", "‹#›".into(), props),
                "text:date" | "text:time" | "presentation:date-time" if c.attr("text:fixed") != Some("true") => {
                    let field = c.attr("deckcraft:field").unwrap_or(if c.name == "text:time" { "datetime11" } else { "datetime1" });
                    out.field(field, c.deep_text(), props);
                }
                "office:annotation" | "office:annotation-end" | "text:note" | "text:soft-page-break" => {}
                _ => self.inline(c, chain, part, link, out, nested + 1),
            }
        }
    }

    /// A link's target. One that DeckCraft would not follow is left out.
    pub(super) fn link(&self, href: Option<&str>, own: Option<&str>) -> Option<Hyperlink> {
        let named = |href: &str| self.pages.get(href.strip_prefix('#')?).map(|s| Action::Slide { slide: *s });
        let own = own_value::<Action>(own).filter(|a| !matches!(a, Action::Program { .. } | Action::Slide { .. } | Action::Url { .. }));
        let action = own.or_else(|| named(href?)).or_else(|| href.filter(|u| safe_url(u)).map(|u| Action::Url { url: u.into() }))?;
        Some(Hyperlink { action, tooltip: String::new(), highlight_click: false, sound: None, stop_sound: false, zoom_return: None })
    }
}

fn ends_in_space(e: &El) -> bool {
    match e.children.last() {
        Some(Node::El(c)) => c.name == "text:s" || ends_in_space(c),
        _ => false,
    }
}

impl Line {
    fn push(&mut self, text: &str, props: &RunProps) {
        self.runs.push(Run::with(text, props.clone()));
        self.folds = false;
    }

    fn field(&mut self, field: &str, text: String, props: &RunProps) {
        self.runs.push(Run { text, props: props.clone(), kind: RunKind::Field { field: field.into() } });
        self.folds = false;
    }

    /// Characters as XML has them: any stretch of white space is one space.
    fn words(&mut self, t: &str, props: &RunProps) {
        let mut s = String::with_capacity(t.len());
        for c in t.chars() {
            let space = matches!(c, ' ' | '\t' | '\n' | '\r');
            if !space || !self.folds {
                s.push(if space { ' ' } else { c });
            }
            self.folds = space;
        }
        if !s.is_empty() {
            self.runs.push(Run::with(s, props.clone()));
        }
    }
}
