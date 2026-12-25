//! Takes out of a slide what its layout, master and theme say already.
//!
//! An ODF file says everything of every text; kept so, a slide would no longer follow its master.

use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::style::Line;
use deckcraft_model::text::{BodyProps, Bullet, LevelStyle, ParaProps, RunProps, Spacing, Strike};
use deckcraft_model::{ColorRef, Fill, Paragraph, Presentation, Shape, ShapeKind, Slide, Xfrm};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

pub(super) fn slide(p: &Presentation, s: &mut Slide) {
    let Some(ctx) = Ctx::for_slide(p, s) else { return };
    for sh in &mut s.shapes {
        shape(&ctx, sh, 0);
    }
}

/// The same for a master's or a layout's own shapes.
pub(super) fn shapes(ctx: &Ctx, list: &mut [Shape]) {
    for s in list {
        shape(ctx, s, 0);
    }
}

fn shape(ctx: &Ctx, s: &mut Shape, depth: usize) {
    if depth > 64 {
        return;
    }
    match &mut s.kind {
        ShapeKind::Group { children, .. } => {
            for c in children {
                shape(ctx, c, depth + 1);
            }
            return;
        }
        ShapeKind::Table(_) => {
            table(ctx, s);
            return;
        }
        _ => {}
    }
    // The shape as it would be if it said nothing itself.
    let bare = Shape {
        ph: s.ph.clone(),
        text_box: s.text_box,
        kind: if matches!(s.kind, ShapeKind::Shape) { ShapeKind::Shape } else { s.kind.clone() },
        text: Some(Default::default()),
        ..Default::default()
    };
    if s.ph.is_some() {
        placeholder(ctx, s, &bare);
    }
    let Some(t) = &mut s.text else { return };
    body(&mut t.body, &resolve::body(ctx, &bare));
    paragraphs(ctx, &mut t.paragraphs, &bare, None);
}

fn placeholder(ctx: &Ctx, s: &mut Shape, bare: &Shape) {
    let there = resolve::xfrm(ctx, bare);
    let same = |a: &Xfrm| {
        near(a.x, there.x) && near(a.y, there.y) && near(a.w, there.w) && near(a.h, there.h) && near(a.rot, there.rot) && !a.flip_h && !a.flip_v
    };
    if s.xfrm.as_ref().is_some_and(same) {
        s.xfrm = None;
    }
    let shown = |f: Option<Fill>, ph| match f {
        Some(Fill::Solid { color }) => Some(ctx.color(&color, ph)),
        _ => None,
    };
    let (f, ph) = resolve::fill(ctx, bare);
    match (&s.fill, f) {
        (None, None | Some(Fill::None)) => {}
        // The layout has a fill, and this has not.
        (None, Some(_)) => s.fill = Some(Fill::None),
        (Some(own), theirs) => {
            let own = shown(Some(own.clone()), None);
            if own.is_some() && own == shown(theirs, ph) {
                s.fill = None;
            }
        }
    }
    let (l, _) = resolve::line(ctx, bare);
    if s.line.is_none() && l.fill.is_some_and(|f| f != Fill::None) {
        s.line = Some(Line::none());
    }
}

fn body(b: &mut BodyProps, there: &BodyProps) {
    let inset = |own: &mut Option<f64>, there: Option<f64>| {
        if own.zip(there).is_some_and(|(a, b)| near(a, b)) {
            *own = None;
        }
    };
    inset(&mut b.inset_l, there.inset_l);
    inset(&mut b.inset_t, there.inset_t);
    inset(&mut b.inset_r, there.inset_r);
    inset(&mut b.inset_b, there.inset_b);
    if b.anchor == there.anchor {
        b.anchor = None;
    }
    if b.wrap == there.wrap {
        b.wrap = None;
    }
    if b.autofit == there.autofit {
        b.autofit = None;
    }
}

fn paragraphs(ctx: &Ctx, list: &mut [Paragraph], bare: &Shape, cell: Option<&RunProps>) {
    let mut levels: [Option<LevelStyle>; 9] = Default::default();
    for p in list {
        let Some(slot) = levels.get_mut(usize::from(p.level.min(8))) else { continue };
        let there = slot.get_or_insert_with(|| {
            let mut l = resolve::level_style(ctx, bare, p.level.min(8));
            if let Some(c) = cell {
                let own = std::mem::replace(&mut l.run, c.clone());
                l.run.inherit(&own);
            }
            l
        });
        para(ctx, &mut p.props, there);
        for r in &mut p.runs {
            run(ctx, &mut r.props, &there.run);
        }
        run(ctx, &mut p.end_props, &there.run);
        p.normalize();
    }
}

fn para(ctx: &Ctx, p: &mut ParaProps, there: &LevelStyle) {
    let size = there.run.size.unwrap_or(18.0);
    let there = &there.para;
    let number = |own: &mut Option<f64>, t: Option<f64>| {
        if own.is_none_or(|v| near(v, t.unwrap_or(0.0))) {
            *own = None;
        }
    };
    number(&mut p.margin_left, there.margin_left);
    number(&mut p.margin_right, there.margin_right);
    number(&mut p.indent, there.indent);
    if p.align == there.align {
        p.align = None;
    }
    let gap = |own: &mut Option<Spacing>, t: Option<Spacing>, usual: Spacing| {
        let same = match (*own, t.unwrap_or(usual)) {
            (Some(Spacing::Pct(a)), Spacing::Pct(b)) => (a - b).abs() < 0.002,
            (Some(Spacing::Pts(a)), Spacing::Pts(b)) => near(a, b),
            // A share of the text's size is written as the length it comes to.
            (Some(Spacing::Pts(a)), Spacing::Pct(b)) => near(a, b * size * 1.2),
            (None, _) => true,
            _ => false,
        };
        if same {
            *own = None;
        }
    };
    gap(&mut p.line_spacing, there.line_spacing, Spacing::Pct(1.0));
    gap(&mut p.space_before, there.space_before, Spacing::Pts(0.0));
    gap(&mut p.space_after, there.space_after, Spacing::Pts(0.0));
    let usual = there.bullet.clone().unwrap_or(Bullet::None);
    if p.bullet.as_ref() == Some(&usual) {
        p.bullet = None;
    }
    if p.bullet_font == there.bullet_font {
        p.bullet_font = None;
    }
    let shown = |c: &Option<ColorRef>| c.as_ref().map(|c| ctx.color(c, None));
    if shown(&p.bullet_color) == shown(&there.bullet_color) {
        p.bullet_color = None;
    }
    if p.bullet_size.unwrap_or(1.0) == there.bullet_size.unwrap_or(1.0) {
        p.bullet_size = None;
    }
}

fn run(ctx: &Ctx, r: &mut RunProps, there: &RunProps) {
    if *r == RunProps::default() {
        return;
    }
    if resolve::font_family(ctx, r) == resolve::font_family(ctx, there) {
        r.font = None;
    }
    if r.size.zip(there.size).is_some_and(|(a, b)| near(a, b)) {
        r.size = None;
    }
    let flag = |own: &mut Option<bool>, t: Option<bool>| {
        if own.unwrap_or(false) == t.unwrap_or(false) {
            *own = None;
        }
    };
    flag(&mut r.bold, there.bold);
    flag(&mut r.italic, there.italic);
    // A link has the theme's colour and a line under it by itself.
    let linked = r.link.is_some();
    let expected = if linked { ctx.color(&ColorRef::scheme(deckcraft_model::SchemeSlot::Hlink), None) } else { resolve::text_color(ctx, there) };
    if resolve::text_color(ctx, r) == expected {
        r.fill = None;
    }
    if linked && r.underline.as_deref() == Some("sng") {
        r.underline = None;
    } else if r.underline.is_none() && (linked || there.underline.as_deref().is_some_and(|u| u != "none")) {
        r.underline = Some("none".into());
    } else if r.underline == there.underline {
        r.underline = None;
    }
    if r.strike.is_none() && there.strike.is_some_and(|s| s != Strike::None) {
        r.strike = Some(Strike::None);
    }
    if r.caps.is_none() && there.caps.is_some_and(|c| c != deckcraft_model::text::Caps::None) {
        r.caps = Some(deckcraft_model::text::Caps::None);
    }
}

fn table(ctx: &Ctx, s: &mut Shape) {
    let ShapeKind::Table(t) = &mut s.kind else { return };
    let looks: Vec<Vec<_>> =
        (0..t.rows.len()).map(|r| (0..t.cols.len()).map(|c| deckcraft_render::table_cell_look(ctx, t, r, c)).collect()).collect();
    let bare = Shape::table_cell(Default::default());
    for (row, looks) in t.rows.iter_mut().zip(looks) {
        for (cell, look) in row.cells.iter_mut().zip(looks) {
            let styled = RunProps { fill: look.text.map(|c| Fill::solid(ColorRef::rgb(c))), bold: look.bold.then_some(true), ..Default::default() };
            paragraphs(ctx, &mut cell.text.paragraphs, &bare, Some(&styled));
        }
    }
}
