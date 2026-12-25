//! The masters as DeckCraft has them, in a file of the package that other programs leave alone.
//!
//! ODF knows master pages, but no layouts under a master, no theme fonts and no colour maps. A
//! presentation written by DeckCraft carries those here, so that opening it again gives the same
//! masters. A program that saves the file anew drops this part and the [`LAYOUT`] attributes that
//! point into it, and the masters are then read from the master pages like anyone else's.

use std::collections::BTreeMap;

use deckcraft_model::style::PictureFill;
use deckcraft_model::text::ListStyle;
use deckcraft_model::{Background, Fill, HeaderFooter, Master, Shape, ShapeKind, ShowSettings, Size, walk};
use serde::{Deserialize, Serialize};

/// Where the package keeps [`Masters`].
pub(crate) const PART: &str = "DeckCraft/masters.json";
/// A page's layout, by its id in [`Masters`].
pub(crate) const LAYOUT: &str = "deckcraft:layout";

#[derive(Serialize, Deserialize)]
pub(crate) struct Masters {
    pub masters: Vec<Master>,
    pub text: ListStyle,
    pub header_footer: HeaderFooter,
    pub notes_size: Size,
    pub show: ShowSettings,
    pub first_slide_number: u32,
    pub table_styles: Vec<deckcraft_model::table::TableStyleDef>,
    /// The pictures the masters use: their id here, and their file in the package.
    pub pictures: BTreeMap<u32, String>,
}

impl Masters {
    /// Runs `f` on every picture fill of the masters, to name or to renumber its media.
    pub fn pictures_mut(&mut self, f: &mut dyn FnMut(&mut PictureFill)) {
        for m in &mut self.masters {
            background(m.background.as_mut(), f);
            shapes(&mut m.shapes, 0, f);
            for l in &mut m.layouts {
                background(l.background.as_mut(), f);
                shapes(&mut l.shapes, 0, f);
            }
        }
    }

    /// The highest id in use, above which new ones may start.
    pub fn top_id(&self) -> u32 {
        let mut top = 0;
        for m in &self.masters {
            top = top.max(m.id.0);
            walk(&m.shapes, &mut |s, _| top = top.max(s.id.0));
            for l in &m.layouts {
                top = top.max(l.id.0);
                walk(&l.shapes, &mut |s, _| top = top.max(s.id.0));
            }
        }
        top
    }
}

fn background(b: Option<&mut Background>, f: &mut dyn FnMut(&mut PictureFill)) {
    if let Some(Background::Fill { fill: Fill::Picture(p) }) = b {
        f(p);
    }
}

fn shapes(list: &mut [Shape], depth: usize, f: &mut dyn FnMut(&mut PictureFill)) {
    if depth > 64 {
        return;
    }
    for s in list {
        if let Some(Fill::Picture(p)) = &mut s.fill {
            f(p);
        }
        match &mut s.kind {
            ShapeKind::Picture { fill } => f(fill),
            ShapeKind::Group { children, .. } => shapes(children, depth + 1, f),
            _ => {}
        }
    }
}
