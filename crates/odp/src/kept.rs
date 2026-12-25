//! What an ODP file does not keep.

use std::collections::BTreeSet;

use deckcraft_model::anim::TextBuild;
use deckcraft_model::style::{Effects, Fill, GradientShape, Line};
use deckcraft_model::{Geom, Presentation, Shape, ShapeKind, walk};

use crate::write::chart::is_native;

/// Something [`crate::export`] writes as less than it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotKept {
    /// A chart of a kind ODF has not: written as a table of its values.
    ChartKinds,
    /// A diagram stays as its shapes, without the outline that makes them.
    Diagrams,
    /// Glow, reflection, soft edges, inner shadow and 3-D.
    Effects,
    /// Patterns become a plain colour.
    Patterns,
    /// Emphasis and motion paths, and effects that become a fade in other programs.
    Animations,
    /// The outline a picture is cropped to.
    PictureShapes,
    /// Text along a curve.
    WordArt,
    /// Sections and custom shows.
    Sections,
    /// Objects of other programs and 3-D models stay as their picture.
    Objects,
    /// Sounds of transitions, animations and links.
    Sounds,
}

impl NotKept {
    /// In English, the key of the translations.
    pub fn text(self) -> &'static str {
        match self {
            NotKept::ChartKinds => "some kinds of chart, which become a table",
            NotKept::Diagrams => "diagrams, which become plain shapes",
            NotKept::Effects => "glow, reflection, soft edges and 3-D",
            NotKept::Patterns => "pattern fills",
            NotKept::Animations => "emphasis and motion animations",
            NotKept::PictureShapes => "pictures cropped to a shape",
            NotKept::WordArt => "curved text",
            NotKept::Sections => "sections and custom shows",
            NotKept::Objects => "embedded objects, which become pictures",
            NotKept::Sounds => "transition and animation sounds",
        }
    }
}

/// What of `p` an ODP file does not keep, to tell the user after saving one.
pub fn not_kept(p: &Presentation) -> Vec<NotKept> {
    let mut out = BTreeSet::new();
    if !p.sections.is_empty() || !p.custom_shows.is_empty() {
        out.insert(NotKept::Sections);
    }
    for slide in &p.slides {
        walk(&slide.shapes, &mut |s, _| shape(s, &mut out));
        if slide.transition.as_ref().is_some_and(|t| t.sound.is_some()) || slide.animations.iter().any(|a| a.sound.is_some()) {
            out.insert(NotKept::Sounds);
        }
        let plain =
            |a: &deckcraft_model::Animation| crate::write::timing::is_kept(a) && matches!(a.text_build, TextBuild::AsOne | TextBuild::ByParagraph);
        if !slide.animations.iter().all(plain) {
            out.insert(NotKept::Animations);
        }
    }
    out.into_iter().collect()
}

fn shape(s: &Shape, out: &mut BTreeSet<NotKept>) {
    if s.diagram.is_some() {
        out.insert(NotKept::Diagrams);
    }
    match &s.kind {
        ShapeKind::Chart(c) if !is_native(c) => {
            out.insert(NotKept::ChartKinds);
        }
        ShapeKind::Model3d { .. } | ShapeKind::Opaque { .. } => {
            out.insert(NotKept::Objects);
        }
        ShapeKind::Picture { .. } if !matches!(&s.geom, Geom::Preset { name, .. } if name == "rect") => {
            out.insert(NotKept::PictureShapes);
        }
        _ => {}
    }
    if s.effects.as_ref().is_some_and(special) {
        out.insert(NotKept::Effects);
    }
    if patterned(s.fill.as_ref()) || s.line.as_ref().is_some_and(|l: &Line| patterned(l.fill.as_ref())) {
        out.insert(NotKept::Patterns);
    }
    if s.text.as_ref().is_some_and(|t| t.body.warp.as_deref().is_some_and(|w| w != "textNoShape" && w != "none")) {
        out.insert(NotKept::WordArt);
    }
}

fn special(e: &Effects) -> bool {
    e.glow.is_some() || e.reflection.is_some() || e.soft_edge.is_some() || e.inner_shadow.is_some() || e.bevel.is_some() || e.raw3d.is_some()
}

fn patterned(f: Option<&Fill>) -> bool {
    match f {
        Some(Fill::Pattern(_)) => true,
        Some(Fill::Gradient(g)) => matches!(g.shape, GradientShape::Path { .. }) && g.stops.is_empty(),
        _ => false,
    }
}
