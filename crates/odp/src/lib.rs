//! OpenDocument Presentation (`.odp`, ODF 1.3 Part 3), read and written.
//!
//! ODP has no layouts and no theme: a slide names a master page, and says itself how its text and
//! shapes look. [`export`] writes a master page for every layout in use and gives each slide its
//! formatting as resolved through the layout, the master and the theme, so that any program draws it
//! alike. [`import`] puts master pages with the same look back together as one master with the
//! standard layouts.
//!
//! What ODF has no words for and only DeckCraft reads (the name of a transition no other program
//! has, for example) is written in a namespace of its own, which other programs skip, as ODF 1.3
//! Part 3 section 22.3.3 allows. What is not kept at all is told by [`not_kept`].
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod kept;
mod names;
mod read;
#[cfg(test)]
mod tests;
mod theme;
mod write;

pub use kept::{NotKept, not_kept};
pub use read::import;
pub use write::export;

use craft_odf::{Limits, Package, mime};

#[derive(Debug, thiserror::Error)]
pub enum OdpError {
    #[error("the file is protected with a password")]
    Encrypted,
    #[error("this OpenDocument file holds no presentation")]
    NoPresentation,
    #[error("{0}")]
    Package(#[from] craft_odf::Error),
    #[error("{0}")]
    Xml(#[from] craft_xml::Error),
}

/// Is this an OpenDocument presentation (or a template of one)? By the package's own `mimetype`,
/// whatever the file is called.
pub fn sniff(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"PK") {
        return false;
    }
    let Ok(mut p) = Package::open(bytes, &Limits::DEFAULT) else { return false };
    p.mimetype().is_some_and(|m| m == mime::PRESENTATION || m == mime::PRESENTATION_TEMPLATE)
}
