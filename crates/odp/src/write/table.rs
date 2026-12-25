//! Tables. A cell carries the look that the table's style gives it.

use deckcraft_model::resolve::Ctx;
use deckcraft_model::table::Table;
use deckcraft_model::{Fill, Line, Shape};

use super::look::{anchor, hex};
use super::{Out, Props, pt};

impl Out<'_> {
    /// `<table:table>` into the frame that is open.
    pub(super) fn table(&mut self, ctx: &Ctx, t: &Table) {
        let flags = (&t.style, t.first_row, t.first_col, t.last_row, t.last_col, t.band_row, t.band_col);
        self.w
            .tag("table:table")
            .attr("table:use-first-row-styles", t.first_row)
            .attr("table:use-banding-rows-styles", t.band_row)
            .attr_opt("deckcraft:table", Self::own(&flags))
            .open();
        for w in &t.cols {
            let body = format!("<style:table-column-properties style:column-width=\"{}\"/>", pt(*w));
            let name = self.style("co", "table-column", None, "", &body);
            self.w.tag("table:table-column").attr("table:style-name", name).empty();
        }
        let heights = deckcraft_render::table_row_heights(ctx, t, &deckcraft_text::NoFields);
        for (r, row) in t.rows.iter().enumerate() {
            let height = heights.get(r).copied().unwrap_or(row.height).max(row.height);
            let body = format!("<style:table-row-properties style:row-height=\"{}\"/>", pt(height));
            let name = self.style("ro", "table-row", None, "", &body);
            self.w.tag("table:table-row").attr("table:style-name", name).open();
            for c in 0..row.cells.len().min(t.cols.len()) {
                self.cell(ctx, t, r, c);
            }
            self.w.close();
        }
        self.w.close();
    }

    fn cell(&mut self, ctx: &Ctx, t: &Table, r: usize, c: usize) {
        let Some(cell) = t.cell(r, c) else { return };
        if cell.is_covered() {
            self.w.empty("table:covered-table-cell", &[]);
            return;
        }
        let look = deckcraft_render::table_cell_look(ctx, t, r, c);
        let mut g = Props::default();
        match (&cell.fill, &look.paint, look.fill) {
            (Some(f), ..) => self.fill(ctx, Some(f), None, &mut g),
            (None, Some((f, ph)), _) => self.fill(ctx, Some(f), *ph, &mut g),
            (None, None, Some(rgb)) => self.fill(ctx, Some(&Fill::solid(deckcraft_model::ColorRef::rgb(rgb))), None, &mut g),
            _ => self.fill(ctx, None, None, &mut g),
        }
        let [l, rt, tp, b] = cell.margins.unwrap_or([7.2, 7.2, 3.6, 3.6]);
        for (side, v) in [("left", l), ("right", rt), ("top", tp), ("bottom", b)] {
            g.put(&format!("fo:padding-{side}"), pt(v.max(0.0)));
        }
        g.put("draw:textarea-vertical-align", anchor(cell.anchor));
        let mut p = Props::default();
        for ((side, own), styled) in ["left", "right", "top", "bottom"].iter().zip(&cell.borders).zip(look.sides) {
            let line = match own {
                Some(line) => border(ctx, line),
                None => styled.or(look.border).filter(|(c, w)| c.a > 0 && *w > 0.0).map(|(c, w)| (w, hex(c))),
            };
            p.put(&format!("fo:border-{side}"), line.map_or_else(|| "none".into(), |(w, c)| format!("{} solid {c}", pt(w))));
        }
        let body = format!("{}{}", g.element("loext:graphic-properties"), p.element("style:paragraph-properties"));
        let name = self.style("ce", "table-cell", None, "", &body);
        // What the cell itself sets, apart from what the table's style does.
        let own = (cell.fill.is_some(), cell.borders.each_ref().map(Option::is_some), cell.margins.is_some());
        let mut tag = self.w.tag("table:table-cell").attr("table:style-name", name).attr_opt("deckcraft:cell", Self::own(&own));
        if cell.grid_span > 1 || cell.row_span > 1 {
            tag = tag.attr("table:number-columns-spanned", cell.grid_span.max(1)).attr("table:number-rows-spanned", cell.row_span.max(1));
        }
        tag.open();
        let body = deckcraft_render::table_cell_body(ctx, t, r, c, cell);
        self.text(ctx, &Shape::table_cell(body.clone()), &body);
        self.w.close();
    }
}

fn border(ctx: &Ctx, line: &Line) -> Option<(f64, String)> {
    match &line.fill {
        Some(Fill::None) => None,
        Some(Fill::Solid { color }) => Some((line.width.unwrap_or(1.0), hex(ctx.color(color, None)))),
        _ => Some((line.width.unwrap_or(1.0), "#000000".into())),
    }
}
