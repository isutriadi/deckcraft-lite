//! `styles.xml`: the common styles, the page's size and the master pages.

use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::text::Bullet;
use deckcraft_model::{Layout, LayoutId, Master, Paragraph, PhType, Placeholder, Presentation, Shape};

use super::look::{self, hex, place};
use super::{Out, Props, pt};
use crate::names::THEME_COLORS;

/// The layouts that need a master page: those in use, or else the first one.
fn used(p: &Presentation) -> Vec<(&Master, &Layout)> {
    let mut out: Vec<(&Master, &Layout)> = vec![];
    for s in &p.slides {
        if let Some((m, Some(l))) = p.master_for(s)
            && !out.iter().any(|(_, o)| o.id == l.id)
        {
            out.push((m, l));
        }
    }
    if out.is_empty() {
        out.extend(p.masters.iter().find_map(|m| m.layouts.first().map(|l| (m.as_ref(), l))));
    }
    out
}

/// A layout's name among those in use.
fn display_name(p: &Presentation, id: LayoutId) -> String {
    let used = used(p);
    let Some(at) = used.iter().position(|(_, l)| l.id == id) else { return "Default".into() };
    let name = |i: usize| used.get(i).map(|(_, l)| l.name.trim()).filter(|n| !n.is_empty()).unwrap_or("Default");
    match (0..at).filter(|i| name(*i) == name(at)).count() {
        0 => name(at).to_string(),
        n => format!("{} ({})", name(at), n + 1),
    }
}

/// A style's name for one shown to people: what an XML name cannot have is written in hexadecimal.
pub(super) fn master_name(p: &Presentation, id: LayoutId) -> String {
    let shown = display_name(p, id);
    let mut out = String::new();
    for (i, c) in shown.chars().enumerate() {
        if c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()) { out.push(c) } else { out.push_str(&format!("_{:x}_", u32::from(c))) }
    }
    out
}

impl Out<'_> {
    pub(super) fn styles(&mut self) -> String {
        self.on_master = true;
        let (size, notes) = (self.p.slide_size, self.p.notes_size);
        let mut common = String::new();
        let mut pages = String::new();
        for (m, l) in used(self.p) {
            let ctx = Ctx::for_layout(self.p, m, l);
            common.push_str(&self.presentation_styles(&ctx, l));
            self.master_page(&ctx, m, l);
            pages.push_str(&std::mem::take(&mut self.w).finish());
        }
        let layout = |name: &str, w: f64, h: f64| {
            let side = if w >= h { "landscape" } else { "portrait" };
            format!(
                "<style:page-layout style:name=\"{name}\"><style:page-layout-properties fo:margin-top=\"0pt\" fo:margin-bottom=\"0pt\" \
                 fo:margin-left=\"0pt\" fo:margin-right=\"0pt\" fo:page-width=\"{}\" fo:page-height=\"{}\" style:print-orientation=\"{side}\"/>\
                 </style:page-layout>",
                pt(w),
                pt(h)
            )
        };
        self.on_master = false;
        let [_, auto] = &self.auto;
        format!(
            "<office:styles>{}<style:default-style style:family=\"graphic\"><style:graphic-properties draw:fill=\"none\" draw:stroke=\"none\"/>\
             <style:paragraph-properties style:font-independent-line-spacing=\"false\"/><style:text-properties fo:font-size=\"18pt\"/>\
             </style:default-style>{common}</office:styles><office:automatic-styles>{}{}{}</office:automatic-styles>\
             <office:master-styles><draw:layer-set><draw:layer draw:name=\"layout\"/><draw:layer draw:name=\"background\"/>\
             <draw:layer draw:name=\"backgroundobjects\"/><draw:layer draw:name=\"controls\"/><draw:layer draw:name=\"measurelines\"/>\
             </draw:layer-set>{pages}</office:master-styles>",
            self.shared.xml,
            layout("PM0", notes.width.max(72.0), notes.height.max(72.0)),
            layout("PM1", size.width, size.height),
            auto.xml,
        )
    }

    /// The styles that text typed into this master's placeholders has in other programs.
    fn presentation_styles(&mut self, ctx: &Ctx, l: &Layout) -> String {
        let (name, shown) = (master_name(self.p, l.id), display_name(self.p, l.id));
        let title = l.shapes.iter().find(|s| s.ph_type().is_some_and(PhType::is_title)).cloned();
        let title = title.unwrap_or_else(|| stand_in(PhType::Title));
        let body = l.shapes.iter().find(|s| matches!(s.ph_type(), Some(PhType::Body | PhType::Obj | PhType::SubTitle))).cloned();
        let body = body.unwrap_or_else(|| stand_in(PhType::Body));
        let mut out = String::new();
        let mut add = |part: &str, parent: Option<String>, inner: String| {
            let parent = parent.map(|p| format!(" style:parent-style-name=\"{name}-{p}\"")).unwrap_or_default();
            out.push_str(&format!(
                "<style:style style:name=\"{name}-{part}\" style:display-name=\"{}-{part}\" style:family=\"presentation\"{parent}>{inner}</style:style>",
                craft_xml::esc_attr(&shown)
            ));
        };
        let mut back = Props::default();
        let (f, ph) = resolve::background(ctx, None);
        self.fill(ctx, Some(&f), ph, &mut back);
        add("background", None, format!("{}<style:text-properties/>", back.element("style:graphic-properties")));
        add("backgroundobjects", None, "<style:graphic-properties draw:fill=\"none\" draw:stroke=\"none\"/>".into());
        let mut graphic = |s: &Shape, lists: &str| {
            let mut g = self.graphic(ctx, s);
            look::body(&resolve::body(ctx, s), &mut g);
            g.child(lists);
            g.element("style:graphic-properties")
        };
        let text = |s: &Shape, level: u8, in_list: bool| {
            let p = Paragraph { level, ..Default::default() };
            let run = resolve::run(ctx, s, &p, &Default::default());
            let para = look::para(&resolve::para(ctx, s, &p), run.size.unwrap_or(18.0), in_list);
            format!("{}{}", para.element("style:paragraph-properties"), look::run(ctx, &run).element("style:text-properties"))
        };
        let levels: String = (0..9)
            .map(|level| {
                let p = Paragraph { level, ..Default::default() };
                let props = resolve::para(ctx, &body, &p);
                let run = resolve::run(ctx, &body, &p, &Default::default());
                super::text::level_style(ctx, level, &props, &run, props.bullet.as_ref().unwrap_or(&Bullet::None))
            })
            .collect();
        let lists = format!("<text:list-style style:name=\"{name}-outline1\">{levels}</text:list-style>");
        add("title", None, format!("{}{}", graphic(&title, ""), text(&title, 0, false)));
        add("subtitle", None, format!("{}{}", graphic(&body, ""), text(&body, 0, false)));
        add("outline1", None, format!("{}{}", graphic(&body, &lists), text(&body, 0, true)));
        for level in 1..9u8 {
            add(&format!("outline{}", level + 1), Some(format!("outline{level}")), text(&body, level, true));
        }
        add(
            "notes",
            None,
            "<style:graphic-properties draw:fill=\"none\" draw:stroke=\"none\"/><style:text-properties fo:font-size=\"12pt\"/>".into(),
        );
        out
    }

    fn master_page(&mut self, ctx: &Ctx, m: &Master, l: &Layout) {
        self.page_master = master_name(self.p, l.id);
        let mut d = Props::default();
        let (f, ph) = resolve::background(ctx, None);
        self.fill(ctx, Some(&f), ph, &mut d);
        d.put("draw:background-size", "border");
        let style = self.style("Mdp", "drawing-page", None, "", &d.element("style:drawing-page-properties"));
        self.w
            .tag("style:master-page")
            .attr("style:name", &self.page_master)
            .attr("style:display-name", display_name(self.p, l.id))
            .attr("style:page-layout-name", "PM1")
            .attr("draw:style-name", style)
            .open();
        self.w.tag("loext:theme").attr("loext:name", &m.theme.name).open();
        self.w.tag("loext:theme-colors").attr("loext:name", &m.theme.colors.name).open();
        for ((_, name), c) in THEME_COLORS.iter().zip(m.theme.colors.colors) {
            self.w.tag("loext:color").attr("loext:name", name).attr("loext:color", hex(c)).empty();
        }
        self.w.close();
        self.w.close();
        let decor = |list: &[Shape]| list.iter().filter(|s| s.ph.is_none()).cloned().collect::<Vec<_>>();
        if l.show_master_shapes {
            self.shapes(&Ctx::for_master(self.p, m), &decor(&m.shapes));
        }
        self.shapes(ctx, &decor(&l.shapes));
        self.placeholders(ctx, l);
        self.w.tag("presentation:notes").attr("style:page-layout-name", "PM0").empty();
        self.w.close();
    }

    /// The layout's title, its first body, and its footers. A master page has no more than that.
    fn placeholders(&mut self, ctx: &Ctx, l: &Layout) {
        let mut seen = vec![];
        for s in &l.shapes {
            let class = match s.ph_type() {
                Some(PhType::Title | PhType::CtrTitle) => "title",
                Some(PhType::SubTitle | PhType::Body | PhType::Obj) => "outline",
                Some(PhType::Date) => "date-time",
                Some(PhType::Footer) => "footer",
                Some(PhType::SlideNum) => "page-number",
                _ => continue,
            };
            if seen.contains(&class) {
                continue;
            }
            seen.push(class);
            let mut a = Props::default();
            a.put("draw:name", &s.name).put("draw:layer", "backgroundobjects").put("presentation:class", class);
            a.attrs.push_str(&place(&resolve::xfrm(ctx, s)).attrs);
            let field = match class {
                "title" | "outline" => {
                    let part = if class == "title" { "title" } else { "outline1" };
                    a.put("presentation:style-name", format!("{}-{part}", self.page_master)).put("presentation:placeholder", true);
                    self.w.raw(&format!("<draw:frame{}><draw:text-box/></draw:frame>", a.attrs));
                    continue;
                }
                "date-time" => "<presentation:date-time/>",
                "footer" => "<presentation:footer/>",
                _ => "<text:page-number>&lt;number&gt;</text:page-number>",
            };
            let mut g = self.graphic(ctx, s);
            look::body(&resolve::body(ctx, s), &mut g);
            let parent = format!("{}-backgroundobjects", self.page_master);
            let style = self.style("Mpr", "presentation", Some(&parent), "", &g.element("style:graphic-properties"));
            let p = Paragraph::default();
            let run = resolve::run(ctx, s, &p, &Default::default());
            let para = look::para(&resolve::para(ctx, s, &p), run.size.unwrap_or(18.0), false).element("style:paragraph-properties");
            let para = self.style("MP", "paragraph", None, "", &para);
            let span = self.style("MT", "text", None, "", &look::run(ctx, &run).element("style:text-properties"));
            a.put("presentation:style-name", style);
            self.w.raw(&format!(
                "<draw:frame{}><draw:text-box><text:p text:style-name=\"{para}\"><text:span text:style-name=\"{span}\">{field}</text:span></text:p>\
                 </draw:text-box></draw:frame>",
                a.attrs
            ));
        }
    }
}

fn stand_in(kind: PhType) -> Shape {
    Shape { ph: Some(Placeholder { kind, ..Default::default() }), text: Some(Default::default()), ..Default::default() }
}
