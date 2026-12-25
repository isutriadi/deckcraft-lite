//! The slides, with their notes and comments.

use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::text::{AutoFit, LevelStyle, ListStyle};
use deckcraft_model::{Animation, Background, Comment, RunProps, Shape, Slide, Transition, Xfrm};

use super::look::{self, place};
use super::{Out, Props, pt, timing};
use crate::theme::LAYOUT;

/// The box that notes are written with: small text, as on a notes page.
pub(crate) fn notes_shape(slide: &Slide) -> Shape {
    let mut small = ListStyle::default();
    for l in 0..9 {
        small.set(l, LevelStyle { run: RunProps { size: Some(12.0), ..Default::default() }, ..Default::default() });
    }
    let mut text = slide.notes.clone();
    text.list_style = small;
    text.body.autofit = Some(AutoFit::None);
    Shape { name: "Notes".into(), text_box: true, text: Some(text), ..Default::default() }
}

impl Out<'_> {
    pub(super) fn pages(&mut self) -> String {
        let p = self.p;
        for (i, s) in p.slides.iter().enumerate() {
            let own = Some(&s.name).filter(|n| !n.is_empty() && !self.pages.values().any(|v| v == *n));
            let name = own.cloned().unwrap_or_else(|| format!("page{}", i + 1));
            self.pages.insert(s.id, name);
        }
        for (i, s) in p.slides.iter().enumerate() {
            self.page(i + 1, s);
        }
        std::mem::take(&mut self.w).finish()
    }

    fn page(&mut self, n: usize, s: &Slide) {
        let Some(ctx) = Ctx::for_slide(self.p, s) else { return };
        let Some(layout) = ctx.layout else { return };
        self.page_master = super::styles::master_name(self.p, layout.id);
        let mut d = Props::default();
        if s.background.is_some() {
            let (f, ph) = resolve::background(&ctx, Some(s));
            self.fill(&ctx, Some(&f), ph, &mut d);
            d.put("draw:background-size", "border");
        }
        d.put("presentation:background-visible", true).put("presentation:background-objects-visible", s.show_master_shapes);
        // What stands in a slide's footer is in boxes of its own.
        for part in ["header", "footer", "page-number", "date-time"] {
            d.put(&format!("presentation:display-{part}"), false);
        }
        if s.hidden {
            d.put("presentation:visibility", "hidden");
        }
        if let Some(t) = &s.transition {
            timing::page(t, &mut d);
        }
        let style = self.style("dp", "drawing-page", None, "", &d.element("style:drawing-page-properties"));
        let id = format!("page{n}");
        let name = self.pages.get(&s.id).cloned().unwrap_or_default();
        let transition = s.transition.as_ref().and_then(|t| Self::own(&Transition { sound: None, raw: None, ..t.clone() }));
        let silent: Vec<Animation> = s.animations.iter().map(|a| Animation { sound: None, ..a.clone() }).collect();
        let background = match &s.background {
            Some(b @ Background::Ref { .. }) => Self::own(b),
            _ => None,
        };
        self.w
            .tag("draw:page")
            .attr("draw:name", name)
            .attr("draw:style-name", style)
            .attr("draw:master-page-name", &self.page_master)
            .attr("xml:id", &id)
            .attr("draw:id", &id)
            .attr(LAYOUT, layout.id)
            .attr_opt("deckcraft:transition", transition)
            .attr_opt("deckcraft:animations", if silent.is_empty() { None } else { Self::own(&silent) })
            .attr_opt("deckcraft:background", background)
            .open();
        self.shapes(&ctx, &s.shapes);
        self.timing(s, &id);
        if !s.notes.text().trim().is_empty() {
            self.notes(&ctx, s, n);
        }
        for c in &s.comments {
            self.comment(c);
        }
        self.w.close();
    }

    fn notes(&mut self, ctx: &Ctx, s: &Slide, n: usize) {
        let size = self.p.notes_size;
        let (w, h) = (size.width.max(72.0), size.height.max(72.0));
        self.w.open("presentation:notes", &[]);
        let slide = self.p.slide_size;
        let tw = w * 0.8;
        let th = (tw * slide.height / slide.width.max(1.0)).min(h * 0.4);
        let at = place(&Xfrm::new((w - tw) / 2.0, h * 0.08, tw, th));
        let mut a = Props::default();
        a.put("draw:layer", "layout").put("draw:page-number", n).put("presentation:class", "page");
        a.attrs.push_str(&at.attrs);
        self.w.raw(&a.element("draw:page-thumbnail"));
        let shape = notes_shape(s);
        let mut g = Props::default();
        g.put("draw:fill", "none").put("draw:stroke", "none");
        look::body(&resolve::body(ctx, &shape), &mut g);
        let parent = format!("{}-notes", self.page_master);
        let style = self.style("pr", "presentation", Some(&parent), "", &g.element("style:graphic-properties"));
        let mut a = Props::default();
        a.put("presentation:style-name", style).put("draw:layer", "layout").put("presentation:class", "notes");
        a.attrs.push_str(&place(&Xfrm::new(w * 0.1, h * 0.5, w * 0.8, h * 0.42)).attrs);
        self.w.raw(&format!("<draw:frame{}><draw:text-box>", a.attrs));
        if let Some(t) = &shape.text {
            self.text(ctx, &shape, t);
        }
        self.w.raw("</draw:text-box></draw:frame>");
        self.w.close();
    }

    fn comment(&mut self, c: &Comment) {
        self.w
            .tag("office:annotation")
            .attr("svg:x", pt(c.x))
            .attr("svg:y", pt(c.y))
            .attr("loext:resolved", c.resolved)
            .attr_opt("deckcraft:comment", Self::own(c))
            .open();
        self.w.leaf("dc:creator", &[], &c.author);
        if !c.date.is_empty() {
            self.w.leaf("dc:date", &[], c.date.trim_end_matches('Z'));
        }
        if !c.initials.is_empty() {
            self.w.leaf("meta:creator-initials", &[], &c.initials);
        }
        for line in c.text.split('\n') {
            self.w.open("text:p", &[]);
            self.characters(line);
            self.w.close();
        }
        for r in &c.replies {
            self.w.open("text:p", &[]);
            self.characters(&format!("{}: {}", r.author, r.text.replace('\n', " ")));
            self.w.close();
        }
        self.w.close();
    }

    pub(super) fn meta(&self) -> String {
        let m = &self.p.props;
        let mut w = craft_xml::Writer::new();
        w.open("office:meta", &[]);
        w.leaf("meta:generator", &[], &format!("DeckCraft/{}", env!("CARGO_PKG_VERSION")));
        let texts = [
            ("dc:title", &m.title),
            ("dc:subject", &m.subject),
            ("dc:description", &m.comments),
            ("meta:initial-creator", &m.author),
            ("dc:creator", &m.last_modified_by),
            ("meta:creation-date", &m.created),
            ("dc:date", &m.modified),
        ];
        for (name, text) in texts.iter().filter(|(_, t)| !t.is_empty()) {
            w.leaf(name, &[], text);
        }
        for k in m.keywords.split([',', ';']).map(str::trim).filter(|k| !k.is_empty()) {
            w.leaf("meta:keyword", &[], k);
        }
        if m.revision > 0 {
            w.leaf("meta:editing-cycles", &[], &m.revision.to_string());
        }
        for (name, text) in [("Company", &m.company), ("Category", &m.category)].iter().filter(|(_, t)| !t.is_empty()) {
            w.leaf("meta:user-defined", &[("meta:name", name)], text);
        }
        w.close();
        w.finish()
    }
}
