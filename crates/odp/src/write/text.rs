//! Paragraphs, lists and runs.

use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::text::{Action, Bullet, Hyperlink, ParaProps, RunKind, RunProps, TextBody};
use deckcraft_model::{Paragraph, Run, Shape};

use super::look::{self, hex};
use super::{Out, Props, pct, pt};

/// ODF's `style:num-format` and what follows and precedes the number, for a DrawingML scheme.
pub(crate) const NUMBERS: [(&str, &str); 5] = [("alphaLc", "a"), ("alphaUc", "A"), ("arabic", "1"), ("romanLc", "i"), ("romanUc", "I")];

/// A paragraph with its properties resolved, and its list level when it is in a list.
struct Item<'b> {
    p: &'b Paragraph,
    props: ParaProps,
    size: f64,
    level: Option<String>,
    /// The number a numbered paragraph shows.
    number: Option<u32>,
}

impl Out<'_> {
    /// The paragraphs of `body` into the element that is open.
    pub(super) fn text(&mut self, ctx: &Ctx, s: &Shape, body: &TextBody) {
        let mut items: Vec<Item> = body.paragraphs.iter().map(|p| item(ctx, s, p)).collect();
        number(&mut items);
        let mut rest = items.as_slice();
        while let Some(first) = rest.first() {
            if first.level.is_none() {
                self.paragraph(ctx, s, first);
                rest = rest.get(1..).unwrap_or_default();
                continue;
            }
            // One list goes on as long as its levels look the same.
            let mut levels: [Option<&String>; 9] = [None; 9];
            let mut n = 0;
            for it in rest {
                let (Some(def), Some(slot)) = (&it.level, levels.get_mut(usize::from(it.p.level.min(8)))) else { break };
                if slot.is_some_and(|d| d != def) {
                    break;
                }
                *slot = Some(def);
                n += 1;
            }
            let xml: String = levels.iter().flatten().map(|d| d.as_str()).collect();
            let name = self.pool().name("L", format!("list{xml}"), |n| format!("<text:list-style style:name=\"{n}\">{xml}</text:list-style>"));
            let (list, after) = rest.split_at_checked(n).unwrap_or((rest, &[]));
            self.list(ctx, s, list, &name);
            rest = after;
        }
    }

    fn list(&mut self, ctx: &Ctx, s: &Shape, items: &[Item], name: &str) {
        let mut depth = 0;
        for (i, it) in items.iter().enumerate() {
            let want = usize::from(it.p.level.min(8)) + 1;
            while depth > want {
                self.w.close();
                self.w.close();
                depth -= 1;
            }
            let opened = depth < want;
            if !opened {
                self.w.close();
            }
            while depth < want {
                let tag = self.w.tag("text:list");
                if depth == 0 {
                    tag.attr("text:style-name", name).open()
                } else {
                    tag.open()
                }
                depth += 1;
                if depth < want {
                    self.w.open("text:list-item", &[]);
                }
            }
            // A list that starts here may carry on the numbers of the one before.
            let start = it.number.filter(|n| i == 0 && !matches!(it.props.bullet, Some(Bullet::AutoNum { start_at, .. }) if start_at.max(1) == *n));
            self.w.tag("text:list-item").attr_opt("text:start-value", start).open();
            self.paragraph(ctx, s, it);
        }
        for _ in 0..depth * 2 {
            self.w.close();
        }
    }

    fn paragraph(&mut self, ctx: &Ctx, s: &Shape, it: &Item) {
        let mut body = look::para(&it.props, it.size, it.level.is_some()).element("style:paragraph-properties");
        if it.p.runs.is_empty() {
            // An empty line is as high as its text would be.
            body.push_str(&look::run(ctx, &resolve::run(ctx, s, it.p, &it.p.end_props)).element("style:text-properties"));
        }
        let name = self.style("P", "paragraph", None, "", &body);
        self.w.tag("text:p").attr("text:style-name", name).open();
        for r in &it.p.runs {
            self.run(ctx, s, it.p, r);
        }
        self.w.close();
    }

    fn run(&mut self, ctx: &Ctx, s: &Shape, p: &Paragraph, r: &Run) {
        if r.kind == RunKind::Break {
            self.w.empty("text:line-break", &[]);
            return;
        }
        let props: RunProps = resolve::run(ctx, s, p, &r.props);
        let name = self.style("T", "text", None, "", &look::run(ctx, &props).element("style:text-properties"));
        let link = props.link.as_ref().and_then(|h| self.href(h).map(|t| (t, h)));
        if let Some((href, h)) = &link {
            let own = own_action(&h.action);
            let title = Some(&h.tooltip).filter(|t| !t.is_empty());
            let tag = self.w.tag("text:a").attr("xlink:type", "simple").attr("xlink:href", href).attr_opt("office:title", title);
            tag.attr_opt("deckcraft:action", own).open();
        }
        self.w.tag("text:span").attr("text:style-name", name).open();
        match &r.kind {
            RunKind::Field { field } if field == "slidenum" => self.w.leaf("text:page-number", &[], &r.text),
            RunKind::Field { field } if field.starts_with("datetime") => {
                self.w.tag("text:date").attr("text:fixed", false).attr("deckcraft:field", field).text(&r.text);
            }
            _ => self.characters(&r.text),
        }
        self.w.close();
        if link.is_some() {
            self.w.close();
        }
    }

    /// Text, with the white space that XML would fold written as elements.
    pub(super) fn characters(&mut self, text: &str) {
        let mut plain = String::new();
        let mut spaces = 0usize;
        // A space at the start, or after another, counts only as an element.
        let mut folds = true;
        let flush = |w: &mut craft_xml::Writer, plain: &mut String, spaces: &mut usize| {
            if !plain.is_empty() {
                w.text(plain);
                plain.clear();
            }
            if *spaces > 0 {
                w.tag("text:s").attr("text:c", *spaces).empty();
                *spaces = 0;
            }
        };
        for c in text.chars() {
            if c == ' ' && folds {
                spaces += 1;
                continue;
            }
            if spaces > 0 {
                flush(&mut self.w, &mut plain, &mut spaces);
            }
            folds = c == ' ';
            match c {
                '\t' | '\n' | '\u{b}' => {
                    flush(&mut self.w, &mut plain, &mut spaces);
                    self.w.empty(if c == '\t' { "text:tab" } else { "text:line-break" }, &[]);
                }
                _ => plain.push(c),
            }
        }
        flush(&mut self.w, &mut plain, &mut spaces);
    }

    /// Where a link leads, in ODF's words; `None` for what it has no address for.
    pub(super) fn href(&self, h: &Hyperlink) -> Option<String> {
        Some(match &h.action {
            Action::Url { url } => url.clone(),
            Action::Slide { slide } => format!("#{}", self.pages.get(slide)?),
            Action::FirstSlide => format!("#{}", self.pages.get(&self.p.slides.first()?.id)?),
            Action::LastSlide => format!("#{}", self.pages.get(&self.p.slides.last()?.id)?),
            Action::NextSlide | Action::PreviousSlide | Action::EndShow | Action::LastViewed => "#".into(),
            Action::CustomShow { .. } | Action::Program { .. } | Action::PlayMedia => return None,
        })
    }
}

/// An action that an address cannot say.
fn own_action(a: &Action) -> Option<String> {
    match a {
        Action::Url { .. } | Action::Slide { .. } => None,
        _ => Out::own(a),
    }
}

fn item<'b>(ctx: &Ctx, s: &Shape, p: &'b Paragraph) -> Item<'b> {
    let props = resolve::para(ctx, s, p);
    let first = p.runs.iter().find(|r| r.kind != RunKind::Break).map_or(&p.end_props, |r| &r.props);
    let run = resolve::run(ctx, s, p, first);
    let bullet = props.bullet.clone().unwrap_or(Bullet::None);
    let level = (bullet != Bullet::None || p.level > 0).then(|| level_style(ctx, p.level.min(8), &props, &run, &bullet));
    Item { p, size: run.size.unwrap_or(18.0), props, level, number: None }
}

/// One level of a list style. The room for the bullet is the hanging indent.
pub(super) fn level_style(ctx: &Ctx, level: u8, p: &ParaProps, run: &RunProps, bullet: &Bullet) -> String {
    let (margin, indent) = (p.margin_left.unwrap_or(0.0), p.indent.unwrap_or(0.0));
    let room = Props::default()
        .put("text:space-before", pt((margin + indent).max(0.0)))
        .put("text:min-label-width", pt((-indent).max(0.0)))
        .element("style:list-level-properties");
    let mut t = Props::default();
    if let Some(f) = p.bullet_font.as_deref().filter(|_| p.bullet_font_follow_text != Some(true)) {
        t.put("fo:font-family", ctx.master.theme.font(f));
    }
    let color = p.bullet_color.as_ref().filter(|_| p.bullet_color_follow_text != Some(true)).map(|c| ctx.color(c, None));
    t.put("fo:color", hex(color.unwrap_or_else(|| resolve::text_color(ctx, run))));
    if color.is_none() {
        t.put("deckcraft:follows", "color");
    }
    let of_text = p.bullet_size_points.map(|v| v / run.size.unwrap_or(18.0).max(1.0)).or(p.bullet_size);
    t.put("fo:font-size", pct(of_text.filter(|_| p.bullet_size_follow_text != Some(true)).unwrap_or(1.0).clamp(0.25, 4.0)));
    let inner = format!("{room}{}", t.element("style:text-properties"));
    let n = level + 1;
    match bullet {
        Bullet::AutoNum { scheme, start_at } => {
            let (kind, format) = NUMBERS.iter().find(|(k, _)| scheme.starts_with(k)).copied().unwrap_or(("arabic", "1"));
            let mut a = Props::default();
            a.put("text:level", n).put("style:num-format", format);
            let (before, after) = match scheme.strip_prefix(kind).unwrap_or("Period") {
                "ParenBoth" => ("(", ")"),
                "ParenR" => ("", ")"),
                "Plain" => ("", ""),
                _ => ("", "."),
            };
            a.put("style:num-prefix", before).put("style:num-suffix", after).put("text:start-value", start_at.max(&1));
            a.child(&inner);
            a.element("text:list-level-style-number")
        }
        Bullet::None => format!("<text:list-level-style-number text:level=\"{n}\" style:num-format=\"\">{inner}</text:list-level-style-number>"),
        Bullet::Char { .. } | Bullet::Picture { .. } => {
            let c = if let Bullet::Char { char } = bullet { char.chars().next().unwrap_or('•') } else { '•' };
            let mut a = Props::default();
            a.put("text:level", n).put("text:bullet-char", c);
            a.child(&inner);
            a.element("text:list-level-style-bullet")
        }
    }
}

/// Counts the numbered paragraphs: one goes on from the last of its level with the same numbering,
/// unless something of a higher level, or not a number, is between them.
fn number(items: &mut [Item]) {
    let mut last: [Option<(String, u32)>; 9] = Default::default();
    for it in items {
        let level = usize::from(it.p.level.min(8));
        for deeper in last.iter_mut().skip(level + 1) {
            *deeper = None;
        }
        let Some(slot) = last.get_mut(level) else { continue };
        let Some(Bullet::AutoNum { scheme, start_at }) = &it.props.bullet else {
            *slot = None;
            continue;
        };
        let key = format!("{scheme} {start_at}");
        let n = match slot {
            Some((k, n)) if *k == key => n.saturating_add(1),
            _ => (*start_at).max(1),
        };
        *slot = Some((key, n));
        it.number = Some(n);
    }
}
