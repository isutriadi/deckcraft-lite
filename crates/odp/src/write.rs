//! Writing a presentation: the package, its styles and its pages.

pub(crate) mod chart;
mod look;
pub(crate) mod page;
mod shape;
mod styles;
mod table;
pub(crate) mod text;
pub(crate) mod timing;

pub(crate) use text::NUMBERS;

use std::collections::{BTreeMap, HashMap};

use craft_odf::{PackageWriter, mime};
use craft_xml::{Writer, push_esc_attr};
use deckcraft_model::{MediaId, Presentation, ShowSettings, SlideId};

use crate::OdpError;
use crate::names::NAMESPACES;
use crate::theme::{Masters, PART};

/// Attributes and child elements being put together for an element of the styles.
#[derive(Default, Clone)]
pub(crate) struct Props {
    attrs: String,
    inner: String,
}

impl Props {
    pub fn put(&mut self, name: &str, value: impl std::fmt::Display) -> &mut Self {
        self.attrs.push(' ');
        self.attrs.push_str(name);
        self.attrs.push_str("=\"");
        push_esc_attr(&mut self.attrs, &value.to_string());
        self.attrs.push('"');
        self
    }
    pub fn child(&mut self, xml: &str) {
        self.inner.push_str(xml);
    }
    /// The element, or nothing when it would say nothing.
    pub fn element(&self, name: &str) -> String {
        match (self.attrs.is_empty(), self.inner.is_empty()) {
            (true, true) => String::new(),
            (_, true) => format!("<{name}{}/>", self.attrs),
            _ => format!("<{name}{}>{}</{name}>", self.attrs, self.inner),
        }
    }
}

/// Styles by what they say, so that each look is written once.
#[derive(Default)]
struct Pool {
    names: HashMap<String, String>,
    count: HashMap<&'static str, usize>,
    xml: String,
}

impl Pool {
    /// The name of the element that `write` makes for a name, reusing an equal one.
    fn name(&mut self, prefix: &'static str, key: String, write: impl FnOnce(&str) -> String) -> String {
        if let Some(n) = self.names.get(&key) {
            return n.clone();
        }
        let n = self.count.entry(prefix).or_default();
        *n += 1;
        let name = format!("{prefix}{n}");
        self.xml.push_str(&write(&name));
        self.names.insert(key, name.clone());
        name
    }
}

/// The package being written.
pub(crate) struct Out<'a> {
    p: &'a Presentation,
    w: Writer,
    /// Automatic styles of the pages and of the master pages, which are in different files.
    auto: [Pool; 2],
    on_master: bool,
    /// Gradients, dashes, arrowheads and fill pictures, which are common styles.
    shared: Pool,
    files: Vec<(String, String, Vec<u8>)>,
    media: HashMap<MediaId, String>,
    pages: HashMap<SlideId, String>,
    objects: usize,
    /// The end tags of the elements that were opened with attributes already escaped.
    opened: Vec<String>,
    /// The master page of the page being written, whose presentation styles its shapes follow.
    page_master: String,
}

/// A length. ODF takes points as they are.
pub(crate) fn pt(v: f64) -> String {
    format!("{}pt", num(v))
}

pub(crate) fn num(v: f64) -> f64 {
    let v = (v * 1000.0).round() / 1000.0;
    if v.is_finite() && v != 0.0 { v } else { 0.0 }
}

pub(crate) fn pct(v: f64) -> String {
    format!("{}%", num(v * 100.0))
}

impl<'a> Out<'a> {
    fn style(&mut self, prefix: &'static str, family: &str, parent: Option<&str>, attrs: &str, body: &str) -> String {
        let parent = parent.map(|p| format!(" style:parent-style-name=\"{p}\"")).unwrap_or_default();
        let head = format!("style:family=\"{family}\"{parent}{attrs}");
        self.pool().name(prefix, format!("{head}>{body}"), |n| format!("<style:style style:name=\"{n}\" {head}>{body}</style:style>"))
    }

    fn pool(&mut self) -> &mut Pool {
        let [pages, masters] = &mut self.auto;
        if self.on_master { masters } else { pages }
    }

    /// The package's file for a picture or a clip.
    fn media(&mut self, id: MediaId) -> Option<String> {
        if let Some(n) = self.media.get(&id) {
            return Some(n.clone());
        }
        let m = self.p.media(id)?;
        if m.data.is_empty() {
            return None;
        }
        let folder = if m.content_type.starts_with("image/") { "Pictures" } else { "Media" };
        let ext = m.name.rsplit_once('.').map(|(_, e)| e).filter(|e| !e.is_empty() && e.len() < 6 && e.chars().all(|c| c.is_ascii_alphanumeric()));
        let ext = ext.map_or_else(|| m.content_type.rsplit(['/', '+']).next().unwrap_or("bin").to_string(), str::to_ascii_lowercase);
        let name = format!("{folder}/{}.{ext}", id.0);
        self.files.push((name.clone(), m.content_type.clone(), m.data.to_vec()));
        self.media.insert(id, name.clone());
        Some(name)
    }

    /// An attribute's value for data that only DeckCraft reads.
    fn own(value: &impl serde::Serialize) -> Option<String> {
        serde_json::to_string(value).ok()
    }

    fn masters(&mut self) -> Option<Vec<u8>> {
        let mut kept = Masters {
            masters: self.p.masters.iter().map(|m| m.as_ref().clone()).collect(),
            text: self.p.default_text_style.clone(),
            header_footer: self.p.header_footer.clone(),
            notes_size: self.p.notes_size,
            show: ShowSettings { custom_show: None, ..self.p.show.clone() },
            first_slide_number: self.p.first_slide_number,
            table_styles: self.p.table_styles.clone(),
            pictures: BTreeMap::new(),
        };
        let mut used = vec![];
        kept.pictures_mut(&mut |f| used.push(f.media));
        for id in used {
            if let Some(name) = self.media(id) {
                kept.pictures.insert(id.0, name);
            }
        }
        serde_json::to_vec(&kept).ok()
    }
}

/// `<office:document-…>` with every namespace, around `body`.
fn document(root: &str, body: &str) -> Vec<u8> {
    let mut o = String::from(craft_xml::DECL);
    o.push('<');
    o.push_str(root);
    for (p, uri) in NAMESPACES {
        o.push_str(&format!(" xmlns:{p}=\"{uri}\""));
    }
    o.push_str(" office:version=\"1.3\">");
    o.push_str(body);
    o.push_str(&format!("</{root}>"));
    o.into_bytes()
}

/// A presentation as an `.odp` file.
pub fn export(p: &Presentation) -> Result<Vec<u8>, OdpError> {
    let mut o = Out {
        p,
        w: Writer::new(),
        auto: Default::default(),
        on_master: false,
        shared: Pool::default(),
        files: vec![],
        media: HashMap::new(),
        pages: HashMap::new(),
        objects: 0,
        opened: vec![],
        page_master: String::new(),
    };
    let pages = o.pages();
    let styles = o.styles();
    let kept = o.masters();
    let [auto, _] = &o.auto;
    let content = format!(
        "<office:automatic-styles>{}</office:automatic-styles><office:body><office:presentation>{pages}</office:presentation></office:body>",
        auto.xml
    );
    let mut z = PackageWriter::new(mime::PRESENTATION);
    z.file("content.xml", "text/xml", &document("office:document-content", &content));
    z.file("styles.xml", "text/xml", &document("office:document-styles", &styles));
    z.file("meta.xml", "text/xml", &document("office:document-meta", &o.meta()));
    if let Some(k) = kept {
        z.file(PART, "application/json", &k);
    }
    for (name, kind, data) in &o.files {
        // Pictures and clips are compressed already.
        if kind == "text/xml" { z.file(name, kind, data) } else { z.stored(name, kind, data) }
    }
    for i in 1..=o.objects {
        z.folder(&format!("Object {i}/"), mime::CHART);
    }
    Ok(z.finish()?)
}
