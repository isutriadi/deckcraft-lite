//! The styles of a file: finding them by name, and a property through the styles they build on.

use std::collections::HashMap;

use craft_xml::El;

/// A length in points.
pub(super) fn len(s: &str) -> Option<f64> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let (n, unit) = s.split_at_checked(split)?;
    let v: f64 = n.trim().parse().ok()?;
    let per = match unit {
        "pt" => 1.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "in" | "inch" => 72.0,
        "pc" => 12.0,
        "px" => 0.75,
        _ => return None,
    };
    let v = v * per;
    // No page is larger than this; a number beyond it is damage.
    (v.is_finite() && v.abs() < 1.0e6).then_some(v)
}

/// `25%` as 0.25.
pub(super) fn percent(s: &str) -> Option<f64> {
    let v: f64 = s.trim().strip_suffix('%')?.trim().parse().ok()?;
    (v.is_finite() && v.abs() < 1.0e6).then_some(v / 100.0)
}

/// Which file's automatic styles an element sees.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Pages,
    Masters,
}

type Named<'a> = HashMap<(&'a str, &'a str), &'a El>;

#[derive(Default)]
pub(super) struct Styles<'a> {
    pages: Named<'a>,
    masters: Named<'a>,
    common: Named<'a>,
    defaults: HashMap<&'a str, &'a El>,
    fonts: HashMap<&'a str, &'a str>,
}

/// A style and those it builds on, the nearest first.
#[derive(Clone, Default)]
pub(super) struct Chain<'a>(pub Vec<&'a El>);

impl<'a> Chain<'a> {
    /// An attribute of one of the style's property elements.
    pub fn get(&self, group: &str, attr: &str) -> Option<&'a str> {
        self.0.iter().find_map(|s| s.elements().filter(|p| p.name == group).find_map(|p| p.attr(attr)))
    }
    pub fn graphic(&self, attr: &str) -> Option<&'a str> {
        self.0.iter().find_map(|s| {
            let of = |g: &str| s.child(g).and_then(|p| p.attr(attr));
            of("style:graphic-properties").or_else(|| of("loext:graphic-properties")).or_else(|| of("style:drawing-page-properties"))
        })
    }
    pub fn graphic_len(&self, attr: &str) -> Option<f64> {
        self.graphic(attr).and_then(len)
    }
    pub fn text(&self, attr: &str) -> Option<&'a str> {
        self.get("style:text-properties", attr)
    }
    pub fn para(&self, attr: &str) -> Option<&'a str> {
        self.get("style:paragraph-properties", attr)
    }
    /// This chain, and after it another.
    pub fn over(&self, other: &Chain<'a>) -> Chain<'a> {
        Chain(self.0.iter().chain(&other.0).copied().collect())
    }
}

impl<'a> Styles<'a> {
    pub fn new(content: &'a El, styles: &'a El) -> Styles<'a> {
        let mut out = Styles::default();
        for (file, part) in [(content, Part::Pages), (styles, Part::Masters)] {
            for s in file.child("office:automatic-styles").into_iter().flat_map(El::elements) {
                let to = if part == Part::Pages { &mut out.pages } else { &mut out.masters };
                put(to, s);
            }
            for f in file.child("office:font-face-decls").into_iter().flat_map(El::elements) {
                if let (Some(n), Some(family)) = (f.attr("style:name"), f.attr("svg:font-family")) {
                    out.fonts.insert(n, family);
                }
            }
        }
        for s in styles.child("office:styles").into_iter().flat_map(El::elements) {
            if s.name == "style:default-style" {
                out.defaults.insert(s.attr("style:family").unwrap_or_default(), s);
            } else {
                put(&mut out.common, s);
            }
        }
        out
    }

    /// The element `kind` (a style's family, or the element's own name) called `name`.
    pub fn find(&self, part: Part, kind: &str, name: &str) -> Option<&'a El> {
        let own = if part == Part::Pages { &self.pages } else { &self.masters };
        own.get(&(kind, name)).or_else(|| self.common.get(&(kind, name))).copied()
    }

    pub fn chain(&self, part: Part, family: &str, name: Option<&str>) -> Chain<'a> {
        let mut out = vec![];
        let mut next = name;
        while let Some(s) = next.and_then(|n| self.find(part, family, n)) {
            // A style that builds on itself would never end.
            if out.len() > 32 {
                break;
            }
            out.push(s);
            next = s.attr("style:parent-style-name");
        }
        // Presentation styles share the defaults of graphic ones.
        let family = if family == "presentation" { "graphic" } else { family };
        out.extend(self.defaults.get(family));
        Chain(out)
    }

    /// A font by the family's name, or by the name the file gives it.
    pub fn font(&self, c: &Chain<'a>, family: &str, name: &str) -> Option<String> {
        let one = |s: &El| {
            let p = s.child("style:text-properties")?;
            p.attr(family).or_else(|| p.attr(name).and_then(|n| self.fonts.get(n).copied())).map(str::to_string)
        };
        let f = c.0.iter().find_map(|s| one(s))?;
        let first = f.split(',').next().unwrap_or_default().trim().trim_matches(['\'', '"']).to_string();
        (!first.is_empty()).then_some(first)
    }
}

fn put<'a>(to: &mut Named<'a>, s: &'a El) {
    let name = s.attr("style:name").or_else(|| s.attr("draw:name"));
    let kind = s.attr("style:family").unwrap_or(&s.name);
    if let Some(name) = name {
        to.insert((kind, name), s);
    }
}
