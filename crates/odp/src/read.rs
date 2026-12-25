//! Reading a presentation, whichever program wrote it.

mod chart;
mod look;
mod master;
mod path;
mod shape;
mod simplify;
mod styles;
mod table;
mod text;
mod timing;

use std::collections::HashMap;
use std::sync::Arc;

use craft_odf::{Limits, Package};
use craft_xml::{Canonical, El, Options};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::text::{ParaProps, RunProps, TextBody};
use deckcraft_model::{Background, Comment, Fill, LayoutId, MediaId, PhType, Presentation, Shape, ShapeId, Size, Slide, SlideId, Theme, defaults};

use crate::OdpError;
use crate::names::NAMESPACES;
use crate::theme::LAYOUT;
use look::{Colors, own_value};
use styles::{Part, Styles, len};
use text::Base;

/// Most slides that are read.
const MAX_SLIDES: usize = 10_000;

struct Reader<'a> {
    p: Presentation,
    z: Package<'a>,
    styles: Styles<'a>,
    media: HashMap<String, Option<MediaId>>,
    /// Pages by name, for the links to them.
    pages: HashMap<String, SlideId>,
    /// The shapes of the page being read, by their names in the file.
    ids: HashMap<String, ShapeId>,
    /// The colours of the master whose page is being read.
    colors: Colors,
    /// The name of its master page.
    master: String,
    /// Whether a master page's placeholders are wanted.
    footers: bool,
    /// What the slides' footers and dates say.
    declarations: Vec<&'a El>,
    count: usize,
}

fn parse(bytes: &[u8]) -> Result<El, OdpError> {
    let names = Canonical::new(NAMESPACES);
    Ok(Options::canonical(&names).parse(bytes)?)
}

/// An `.odp` or `.otp` file as a presentation.
pub fn import(bytes: &[u8]) -> Result<Presentation, OdpError> {
    let mut z = Package::open(bytes, &Limits::DEFAULT)?;
    if z.is_encrypted() {
        return Err(OdpError::Encrypted);
    }
    let content = parse(&z.read("content.xml")?.ok_or(OdpError::NoPresentation)?)?;
    let styles = match z.read("styles.xml")? {
        Some(s) => parse(&s)?,
        None => El::new("office:document-styles"),
    };
    let meta = z.read("meta.xml").ok().flatten().and_then(|m| parse(&m).ok());
    let deck = content.path(&["office:body", "office:presentation"]).ok_or(OdpError::NoPresentation)?;
    let found = Styles::new(&content, &styles);
    let master_pages: HashMap<&str, &El> = styles
        .child("office:master-styles")
        .into_iter()
        .flat_map(|m| m.children("style:master-page"))
        .filter_map(|m| Some((m.attr("style:name")?, m)))
        .collect();
    let pages: Vec<&El> = deck.children("draw:page").take(MAX_SLIDES).collect();
    let size = pages.iter().find_map(|p| master_pages.get(p.attr("draw:master-page-name")?)).and_then(|m| page_size(&found, m));

    let mut p = defaults::blank_presentation(size.unwrap_or(defaults::WIDE), Theme::default(), false);
    let Some(first) = p.masters.first() else { return Err(OdpError::NoPresentation) };
    let colors = Colors::of(first);
    p.masters.clear();
    let mut r = Reader {
        p,
        z,
        styles: found,
        media: HashMap::new(),
        pages: HashMap::new(),
        ids: HashMap::new(),
        colors,
        master: String::new(),
        footers: false,
        declarations: deck.elements().filter(|e| e.name.ends_with("-decl")).collect(),
        count: 0,
    };
    // DeckCraft's own masters, as long as every slide points into them.
    let mut own = r.own_masters();
    if !pages.iter().all(|e| own.contains_key(e.attr(LAYOUT).unwrap_or_default())) {
        own.clear();
        r.p.masters.clear();
    }
    let mut slides = vec![];
    for (i, e) in pages.iter().enumerate() {
        let Some(id) = r.p.alloc_id().map(SlideId) else { break };
        r.pages.insert(e.attr("draw:name").map_or_else(|| format!("page{}", i + 1), str::to_string), id);
        slides.push((id, *e));
    }
    let mut seen = master::Seen::default();
    for (id, e) in slides {
        let layout = own.get(e.attr(LAYOUT).unwrap_or_default()).copied();
        let master = e.attr("draw:master-page-name").and_then(|n| master_pages.get(n)).copied();
        let s = r.slide(e, id, layout, master, &mut seen);
        r.p.slides.push(Arc::new(s));
    }
    if r.p.masters.is_empty() {
        r.plain_master();
    }
    if let Some(m) = meta.as_ref().and_then(|m| m.child("office:meta")) {
        properties(m, &mut r.p.props);
    }
    r.p.fix_next_id();
    Ok(r.p)
}

/// The size of the pages of a master page.
fn page_size(styles: &Styles, m: &El) -> Option<Size> {
    let layout = styles.find(Part::Masters, "style:page-layout", m.attr("style:page-layout-name")?)?;
    let p = layout.child("style:page-layout-properties")?;
    let side = |k: &str| p.attr(k).and_then(len).filter(|v| (1.0..=4032.0).contains(v));
    Some(Size::new(side("fo:page-width")?, side("fo:page-height")?))
}

impl<'a> Reader<'a> {
    fn xml(&mut self, name: &str) -> Result<Option<El>, OdpError> {
        self.z.read(name)?.map(|b| parse(&b)).transpose()
    }

    /// A picture or clip of the package. Nothing outside it is ever fetched.
    fn media(&mut self, href: &str) -> Option<MediaId> {
        let name = href.trim_start_matches("./").replace("%20", " ");
        if let Some(m) = self.media.get(&name) {
            return *m;
        }
        let data = self.z.read(&name).ok().flatten().filter(|d| !d.is_empty());
        let id = data.and_then(|d| {
            let kind = self.z.manifest().media_type(&name).filter(|k| k.contains('/') && !k.contains("sun.star")).map(str::to_string);
            let file = name.rsplit('/').next().unwrap_or(&name).to_string();
            let kind = kind.unwrap_or_else(|| by_extension(&file).into());
            self.p.add_media(&file, &kind, d)
        });
        self.media.insert(name, id);
        id
    }

    fn slide(&mut self, e: &'a El, id: SlideId, own: Option<LayoutId>, master: Option<&'a El>, seen: &mut master::Seen) -> Slide {
        self.master = e.attr("draw:master-page-name").unwrap_or_default().to_string();
        let of = if own.is_none() { Some(self.master_page(master, seen)) } else { None };
        let index = own.and_then(|l| self.p.masters.iter().position(|m| m.layout(l).is_some())).or(of.as_ref().map(|o| o.master)).unwrap_or(0);
        if let Some(m) = self.p.masters.get(index) {
            self.colors = Colors::of(m);
        }
        self.ids.clear();
        let mut shapes = vec![];
        self.shapes(e, Part::Pages, 0, &mut shapes);
        let style = self.styles.chain(Part::Pages, "drawing-page", e.attr("draw:style-name"));
        if let Some(of) = &of {
            self.stand_in_footers(e, &style, of, &mut shapes);
        }
        let layout = match own {
            Some(l) => l,
            None => self.settle(index, master, &mut shapes),
        };
        let background = own_value(e.attr("deckcraft:background")).or_else(|| {
            let own = styles::Chain(style.0.iter().filter(|s| s.name == "style:style").copied().collect());
            let fill = self.fill(&own, Part::Pages, None).filter(|f| *f != Fill::None)?;
            Some(Background::Fill { fill })
        });
        let name = e.attr("draw:name").unwrap_or_default();
        let numbered = name.strip_prefix("page").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        let mut s = Slide {
            id,
            layout,
            name: if numbered { String::new() } else { name.into() },
            shapes,
            background,
            hidden: style.graphic("presentation:visibility") == Some("hidden"),
            show_master_shapes: style.graphic("presentation:background-objects-visible") != Some("false"),
            transition: timing::transition(e, &style),
            animations: timing::animations(e, &self.ids),
            ..Default::default()
        };
        self.reconnect(&mut s.shapes, 0);
        if let Some(n) = e.child("presentation:notes") {
            s.notes = self.notes(n);
            s.has_notes_slide = !s.notes.paragraphs.is_empty();
        }
        s.comments = e.children("office:annotation").take(1000).map(|c| self.comment(c)).collect();
        simplify::slide(&self.p, &mut s);
        s
    }

    /// Connectors name the shapes they join by the ids these had when the file was written.
    fn reconnect(&self, list: &mut [Shape], depth: usize) {
        for s in list {
            match &mut s.kind {
                deckcraft_model::ShapeKind::Connector { start, end } => {
                    for side in [start, end] {
                        *side = side.and_then(|(id, site)| Some((*self.ids.get(&format!("s{id}"))?, site)));
                    }
                }
                deckcraft_model::ShapeKind::Group { children, .. } if depth < 64 => self.reconnect(children, depth + 1),
                _ => {}
            }
        }
    }

    /// The notes' text with the emphasis in it; their size and colour are the notes page's.
    fn notes(&mut self, e: &'a El) -> TextBody {
        let Some(f) = e.children("draw:frame").find(|f| f.attr("presentation:class") == Some("notes")) else { return TextBody::default() };
        if f.attr("presentation:placeholder") == Some("true") {
            return TextBody::default();
        }
        let Some(b) = f.child("draw:text-box") else { return TextBody::default() };
        let base = Base { part: Part::Pages, shape: self.graphic(f, Part::Pages), outline: None };
        let mut t = self.text(b, &base);
        for p in &mut t.paragraphs {
            let bullet = p.props.bullet.take().filter(|b| *b != deckcraft_model::text::Bullet::None);
            p.props = ParaProps { bullet, ..Default::default() };
            p.end_props = RunProps::default();
            for r in &mut p.runs {
                let o = std::mem::take(&mut r.props);
                r.props = RunProps {
                    bold: o.bold.filter(|b| *b),
                    italic: o.italic.filter(|i| *i),
                    underline: o.underline,
                    strike: o.strike,
                    link: o.link,
                    ..Default::default()
                };
            }
            p.normalize();
        }
        if t.paragraphs.iter().all(|p| p.runs.is_empty()) { TextBody::default() } else { t }
    }

    fn comment(&self, e: &El) -> Comment {
        if let Some(c) = own_value::<Comment>(e.attr("deckcraft:comment")) {
            let shape = c.shape.and_then(|s| self.ids.get(&format!("s{s}")).copied());
            return Comment { shape, ..c };
        }
        let of = |k: &str| e.child_text(k).map(|t| t.into_owned()).unwrap_or_default();
        let author = of("dc:creator");
        let short = author.split_whitespace().filter_map(|w| w.chars().next()).take(3).collect();
        let initials = Some(of("meta:creator-initials")).filter(|i| !i.is_empty()).unwrap_or(short);
        let lines: Vec<String> = e.elements().filter(|c| matches!(c.name.as_str(), "text:p" | "text:list")).map(El::deep_text).collect();
        let at = |k: &str| e.attr(k).and_then(len).unwrap_or(0.0);
        Comment {
            author,
            initials,
            text: lines.join("\n"),
            date: of("dc:date"),
            x: at("svg:x"),
            y: at("svg:y"),
            resolved: e.attr("loext:resolved") == Some("true"),
            replies: vec![],
            shape: None,
        }
    }

    /// Takes out of a master's own shapes what the master says already.
    fn simplify_master(&mut self, at: usize) {
        let Some(mut m) = self.p.masters.get(at).map(|m| m.as_ref().clone()) else { return };
        if let Some(master) = self.p.masters.get(at) {
            simplify::shapes(&Ctx::for_master(&self.p, master), &mut m.shapes);
        }
        if let Some(slot) = self.p.masters.get_mut(at) {
            *slot = Arc::new(m);
        }
    }
}

fn by_extension(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "wmf" => "image/x-wmf",
        "emf" => "image/x-emf",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

fn properties(m: &El, to: &mut deckcraft_model::Properties) {
    let of = |k: &str| m.child_text(k).map(|t| t.trim().to_string()).unwrap_or_default();
    to.title = of("dc:title");
    to.subject = of("dc:subject");
    to.comments = of("dc:description");
    to.last_modified_by = of("dc:creator");
    to.author = Some(of("meta:initial-creator")).filter(|a| !a.is_empty()).unwrap_or_else(|| of("dc:creator"));
    to.created = of("meta:creation-date");
    to.modified = of("dc:date");
    to.revision = of("meta:editing-cycles").parse().unwrap_or(0);
    to.keywords = m.children("meta:keyword").map(|k| k.text().trim().to_string()).filter(|k| !k.is_empty()).collect::<Vec<_>>().join(", ");
    let named = |n: &str| m.children("meta:user-defined").find(|u| u.attr("meta:name") == Some(n)).map(|u| u.text().into_owned()).unwrap_or_default();
    to.company = named("Company");
    to.category = named("Category");
}

/// Whether a placeholder is one that a layout has a place for besides the title.
fn is_content(k: PhType) -> bool {
    !k.is_title() && !k.is_footer_kind()
}
