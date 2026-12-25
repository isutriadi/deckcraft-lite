//! Tables.

use craft_xml::El;
use deckcraft_model::table::{Cell, Row, Table};
use deckcraft_model::text::Anchor;
use deckcraft_model::{ColorRef, Fill, Line, Xfrm};

use super::Reader;
use super::look::{anchor, color, own_value};
use super::styles::{Chain, Part, len};
use super::text::Base;

const MAX_ROWS: usize = 1000;
const MAX_COLUMNS: usize = 1000;

/// The style's name and which of its parts are on, as DeckCraft wrote them.
type Flags = (String, bool, bool, bool, bool, bool, bool);
/// What a cell sets by itself: its fill, each border, and its margins.
type Own = (bool, [bool; 4], bool);

impl<'a> Reader<'a> {
    pub(super) fn table(&mut self, e: &'a El, part: Part, x: &Xfrm) -> Option<Table> {
        let mut t = Table { cols: vec![], rows: vec![], first_row: false, band_row: false, style: "none-tx1".into(), ..Default::default() };
        if let Some(f) = own_value::<Flags>(e.attr("deckcraft:table")) {
            (t.style, t.first_row, t.first_col, t.last_row, t.last_col, t.band_row, t.band_col) = f;
        }
        let mut columns = vec![];
        let mut rows = vec![];
        parts(e, &mut columns, &mut rows, 0);
        for c in columns {
            let w = self.styles.chain(part, "table-column", c.attr("table:style-name")).get("style:table-column-properties", "style:column-width");
            let n = c.attr_u32("table:number-columns-repeated").unwrap_or(1).max(1) as usize;
            t.cols.extend(std::iter::repeat_n(w.and_then(len).unwrap_or(0.0).max(0.0), n.min(MAX_COLUMNS.saturating_sub(t.cols.len()))));
        }
        if t.cols.is_empty() {
            return None;
        }
        // Columns without a width share the frame's.
        if t.width() < 1.0 {
            let w = (x.w / t.cols.len() as f64).max(1.0);
            t.cols.fill(w);
        }
        for r in rows.into_iter().take(MAX_ROWS) {
            if (t.rows.len() + 1) * t.cols.len() > deckcraft_model::table::MAX_CELLS {
                break;
            }
            let row = self.row(r, part, t.cols.len());
            t.rows.push(row);
        }
        if t.rows.is_empty() {
            return None;
        }
        cover(&mut t);
        Some(t)
    }

    fn row(&mut self, r: &'a El, part: Part, columns: usize) -> Row {
        let style = self.styles.chain(part, "table-row", r.attr("table:style-name"));
        let of = |k: &str| style.get("style:table-row-properties", k).and_then(len);
        let height = of("style:row-height").or_else(|| of("style:min-row-height")).unwrap_or(20.0).max(0.0);
        let usual = r.attr("table:default-cell-style-name");
        let mut cells = vec![];
        for c in r.elements() {
            if cells.len() >= columns {
                break;
            }
            let n = (c.attr_u32("table:number-columns-repeated").unwrap_or(1).max(1) as usize).min(columns - cells.len());
            let cell = match c.name.as_str() {
                "table:table-cell" => self.cell(c, part, c.attr("table:style-name").or(usual)),
                "table:covered-table-cell" => Cell::new(""),
                _ => continue,
            };
            cells.extend(std::iter::repeat_n(cell, n));
        }
        cells.resize_with(columns, || Cell::new(""));
        Row { height, cells }
    }

    fn cell(&mut self, e: &'a El, part: Part, style: Option<&str>) -> Cell {
        let c = self.styles.chain(part, "table-cell", style);
        let text = self.text(e, &Base { part, shape: c.clone(), outline: None });
        let own: Own = own_value(e.attr("deckcraft:cell")).unwrap_or((true, [true; 4], true));
        let side = |i: usize, name: &str| own.1.get(i).copied().unwrap_or(true).then(|| border(&c, name)).flatten();
        let pad = |side: &str, d: f64| c.graphic_len(&format!("fo:padding-{side}")).or_else(|| c.graphic_len("fo:padding")).unwrap_or(d).max(0.0);
        let span = |k: &str| e.attr_u32(k).unwrap_or(1).clamp(1, 1000);
        let fill = if own.0 { self.fill(&c, part, None).filter(|f| *f != Fill::None) } else { None };
        Cell {
            text,
            fill,
            borders: [side(0, "left"), side(1, "right"), side(2, "top"), side(3, "bottom")],
            margins: own.2.then(|| [pad("left", 7.2), pad("right", 7.2), pad("top", 3.6), pad("bottom", 3.6)]),
            anchor: Some(anchor(c.graphic("draw:textarea-vertical-align"))).filter(|a| *a != Anchor::Top),
            grid_span: span("table:number-columns-spanned"),
            row_span: span("table:number-rows-spanned"),
            ..Default::default()
        }
    }
}

/// The columns and rows of a table, out of the groups they may be in.
fn parts<'a>(e: &'a El, columns: &mut Vec<&'a El>, rows: &mut Vec<&'a El>, depth: usize) {
    for c in e.elements() {
        match c.local() {
            "table-column" => columns.push(c),
            "table-row" => rows.push(c),
            "table-columns" | "table-header-columns" | "table-column-group" | "table-rows" | "table-header-rows" | "table-row-group" if depth < 8 => {
                parts(c, columns, rows, depth + 1);
            }
            _ => {}
        }
    }
}

/// Marks the cells that others spread over.
fn cover(t: &mut Table) {
    let (rows, columns) = (t.rows.len(), t.cols.len());
    let mut taken = vec![false; rows * columns];
    for r in 0..rows {
        for c in 0..columns {
            if taken.get(r * columns + c) == Some(&true) {
                continue;
            }
            let Some(cell) = t.cell_mut(r, c) else { continue };
            let (mut rs, mut cs) = ((cell.row_span as usize).min(rows - r), (cell.grid_span as usize).min(columns - c));
            // A cell cannot spread over one that is spread over already.
            while (0..rs).any(|i| (0..cs).any(|j| taken.get((r + i) * columns + c + j) == Some(&true))) {
                if cs > 1 {
                    cs -= 1
                } else {
                    rs = 1
                }
                if (rs, cs) == (1, 1) {
                    break;
                }
            }
            (cell.row_span, cell.grid_span) = (rs as u32, cs as u32);
            for i in 0..rs {
                for j in 0..cs {
                    if let Some(x) = taken.get_mut((r + i) * columns + c + j) {
                        *x = true;
                    }
                    if (i, j) != (0, 0)
                        && let Some(over) = t.cell_mut(r + i, c + j)
                    {
                        *over = Cell { h_merge: j > 0, v_merge: i > 0, ..Cell::new("") };
                    }
                }
            }
        }
    }
}

/// `0.5pt solid #ffffff`, which may be on the cell's properties or the paragraph's.
fn border(c: &Chain, side: &str) -> Option<Line> {
    let of = |g: &str, k: &str| c.get(g, k);
    let name = format!("fo:border-{side}");
    let v = ["style:paragraph-properties", "style:table-cell-properties"].iter().find_map(|g| of(g, &name).or_else(|| of(g, "fo:border")))?;
    if v == "none" {
        return Some(Line::none());
    }
    let mut parts = v.split_whitespace();
    let width = len(parts.next()?)?;
    let color = v.split_whitespace().find_map(color)?;
    Some(Line::solid(ColorRef::rgb(color), width.clamp(0.0, 100.0)))
}
