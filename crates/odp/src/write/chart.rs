//! Charts: an object of its own in the package, with its data. A kind that ODF does not have is
//! written as a table of its values.

use craft_xml::Writer;
use deckcraft_model::chart::{Chart, ChartType, Series};
use deckcraft_model::resolve::Ctx;
use deckcraft_model::table::{Cell, Row, Table};
use deckcraft_model::{ColorRef, Fill, Line, Rgba, SchemeSlot, Xfrm};

use super::look::hex;
use super::{Out, Props, num, pct, pt};

pub(crate) fn class(k: ChartType) -> Option<&'static str> {
    use ChartType as T;
    Some(match k {
        T::Column | T::StackedColumn | T::PercentColumn | T::Bar | T::StackedBar | T::PercentBar | T::Combo => "chart:bar",
        T::Line | T::LineMarkers | T::StackedLine => "chart:line",
        T::Area | T::StackedArea => "chart:area",
        T::Pie => "chart:circle",
        T::Doughnut => "chart:ring",
        T::Scatter => "chart:scatter",
        T::Radar => "chart:radar",
        T::FilledRadar => "chart:filled-radar",
        _ => return None,
    })
}

pub(crate) fn is_native(c: &Chart) -> bool {
    class(c.kind).is_some() && c.series.iter().all(|s| s.kind.is_none_or(|k| class(k).is_some()))
}

/// Most rows of a chart's data that are written.
const MAX_ROWS: usize = 100_000;

/// A chart's own document being put together.
struct Doc<'c, 'a> {
    ctx: &'c Ctx<'a>,
    c: &'c Chart,
    styles: String,
    count: usize,
    w: Writer,
}

impl Out<'_> {
    /// The chart into the frame that is open.
    pub(super) fn chart(&mut self, ctx: &Ctx, c: &Chart, x: &Xfrm) {
        if !is_native(c) {
            self.table(ctx, &values(c, x));
            return;
        }
        let mut d = Doc { ctx, c, styles: String::new(), count: 0, w: Writer::new() };
        d.chart(self, x);
        let body = std::mem::take(&mut d.w).finish();
        let content =
            format!("<office:automatic-styles>{}</office:automatic-styles><office:body><office:chart>{body}</office:chart></office:body>", d.styles);
        self.objects += 1;
        let name = format!("Object {}", self.objects);
        self.files.push((format!("{name}/content.xml"), "text/xml".into(), super::document("office:document-content", &content)));
        self.w
            .tag("draw:object")
            .attr("xlink:href", format!("./{name}"))
            .attr("xlink:type", "simple")
            .attr("xlink:show", "embed")
            .attr("xlink:actuate", "onLoad")
            .empty();
    }
}

/// A chart's values as a table, its series across.
fn values(c: &Chart, x: &Xfrm) -> Table {
    let rows = c.series.iter().map(|s| s.values.len()).max().unwrap_or(0).max(c.categories.len()).min(200);
    let show = |v: Option<f64>| v.map(|v| num(v).to_string()).unwrap_or_default();
    let mut t = Table::new(rows + 1, c.series.len() + 1, x.w, x.h / (rows + 1) as f64);
    if let Some(head) = t.rows.first_mut() {
        *head = Row { height: head.height, cells: std::iter::once("").chain(c.series.iter().map(|s| s.name.as_str())).map(Cell::new).collect() };
    }
    for (i, row) in t.rows.iter_mut().skip(1).enumerate() {
        let first = c.categories.get(i).cloned().unwrap_or_default();
        row.cells = std::iter::once(first).chain(c.series.iter().map(|s| show(s.values.get(i).copied().flatten()))).map(|v| Cell::new(&v)).collect();
    }
    t
}

fn column(i: usize) -> String {
    let mut n = i + 1;
    let mut out = String::new();
    while n > 0 {
        out.insert(0, char::from(b'A' + ((n - 1) % 26) as u8));
        n = (n - 1) / 26;
    }
    out
}

fn range(col: usize, from: usize, to: usize) -> String {
    let c = column(col);
    if from == to { format!("local-table.${c}${from}") } else { format!("local-table.${c}${from}:.${c}${to}") }
}

impl Doc<'_, '_> {
    fn style(&mut self, chart: &Props, graphic: &Props, text: &str) -> String {
        self.count += 1;
        let name = format!("ch{}", self.count);
        self.styles.push_str(&format!(
            "<style:style style:name=\"{name}\" style:family=\"chart\">{}{}{text}</style:style>",
            chart.element("style:chart-properties"),
            graphic.element("style:graphic-properties")
        ));
        name
    }

    fn text(&self, size: f64, bold: bool) -> String {
        let color = self.c.text_color.clone().unwrap_or_else(|| ColorRef::scheme(SchemeSlot::Tx1));
        let mut t = Props::default();
        t.put("fo:color", hex(self.ctx.color(&color, None))).put("fo:font-size", pt(size));
        t.put("fo:font-family", &self.ctx.master.theme.fonts.minor.latin).put("fo:font-weight", if bold { "bold" } else { "normal" });
        t.element("style:text-properties")
    }

    fn scatter(&self) -> bool {
        self.c.kind == ChartType::Scatter
    }

    fn rows(&self) -> usize {
        let long = self.c.series.iter().map(|s| s.values.len().max(s.x_values.len())).max().unwrap_or(0);
        long.max(self.c.categories.len()).clamp(1, MAX_ROWS)
    }

    /// The column of a series' values; a scatter chart has one of `x` before each.
    fn column_of(&self, i: usize) -> usize {
        if self.scatter() { i * 2 + 2 } else { i + 1 }
    }

    fn chart(&mut self, out: &mut Out, x: &Xfrm) {
        let c = self.c;
        let size = c.text_size.unwrap_or(12.0);
        let mut g = Props::default();
        out.fill(self.ctx, c.chart_fill.as_ref(), None, &mut g);
        g.put("draw:stroke", "none");
        let own = self.style(&Props::default(), &g, "");
        self.w
            .tag("chart:chart")
            .attr("svg:width", pt(x.w))
            .attr("svg:height", pt(x.h))
            .attr("xlink:href", ".")
            .attr("xlink:type", "simple")
            .attr("chart:class", class(c.kind).unwrap_or("chart:bar"))
            .attr("chart:style-name", own)
            .open();
        if let Some(t) = c.title.as_deref().filter(|t| !t.is_empty()) {
            let text = self.text(c.title_size.unwrap_or(size * 1.4), true);
            let style = self.style(&Props::default(), &Props::default(), &text);
            self.w.open("chart:title", &[("chart:style-name", &style)]);
            self.w.leaf("text:p", &[], t);
            self.w.close();
        }
        if let Some(l) = c.legend.as_deref().filter(|l| *l != "none") {
            let text = self.text(size, false);
            let mut plain = Props::default();
            plain.put("draw:fill", "none").put("draw:stroke", "none");
            let style = self.style(&Props::default(), &plain, &text);
            let at = match l {
                "b" => "bottom",
                "t" => "top",
                "l" => "start",
                _ => "end",
            };
            self.w.empty("chart:legend", &[("chart:legend-position", at), ("chart:style-name", &style)]);
        }
        self.plot(out, size);
        self.data();
        self.w.close();
    }

    fn plot(&mut self, out: &mut Out, size: f64) {
        let c = self.c;
        let mut p = Props::default();
        if c.kind.horizontal() {
            p.put("chart:vertical", true);
        }
        if c.kind.percent() {
            p.put("chart:percentage", true);
        } else if c.kind.stacked() {
            p.put("chart:stacked", true);
        }
        p.put("chart:treat-empty-cells", "leave-gap").put("chart:symbol-type", "none");
        let style = self.style(&p, &Props::default(), "");
        self.w.open("chart:plot-area", &[("chart:style-name", &style), ("chart:data-source-has-labels", "both")]);
        self.axes(size);
        let rows = self.rows();
        for (i, s) in c.series.iter().enumerate() {
            self.series(out, i, s, rows, size);
        }
        let mut wall = Props::default();
        out.fill(self.ctx, c.plot_fill.as_ref(), None, &mut wall);
        wall.put("draw:stroke", "none");
        let style = self.style(&Props::default(), &wall, "");
        self.w.empty("chart:wall", &[("chart:style-name", &style)]);
        self.w.close();
    }

    fn axes(&mut self, size: f64) {
        let c = self.c;
        let round = matches!(c.kind, ChartType::Pie | ChartType::Doughnut);
        let text = self.text(size, false);
        let gray = Rgba::rgb(0x8B, 0x8B, 0x8B);
        let mut line = Props::default();
        line.put("svg:stroke-color", hex(gray)).put("svg:stroke-width", "0.75pt");
        let second = c.series.iter().any(|s| c.on_secondary(s));
        for (dimension, name) in [("x", "primary-x"), ("y", "primary-y"), ("y", "secondary-y")] {
            if name == "secondary-y" && !second {
                continue;
            }
            let of_values = dimension == "y";
            let (hidden, min, max, major) = match name {
                "primary-y" => (c.y_hidden, c.y_min, c.y_max, c.y_major),
                "secondary-y" => (c.y2_hidden, c.y2_min, c.y2_max, c.y2_major),
                _ => (false, None, None, None),
            };
            let mut p = Props::default();
            p.put("chart:display-label", !(hidden || round)).put("chart:visible", !(hidden || round));
            for (k, v) in [("chart:minimum", min), ("chart:maximum", max), ("chart:interval-major", major)] {
                if let Some(v) = v {
                    p.put(k, v);
                }
            }
            if of_values {
                p.put("chart:logarithmic", c.y_log_base.is_some());
                p.put("chart:gap-width", num(c.gap_width)).put("chart:overlap", num(if c.kind.stacked() { 100.0 } else { c.overlap }));
                // A pie goes against the clock unless its axis is reversed.
                p.put("chart:reverse-direction", matches!(c.kind, ChartType::Pie | ChartType::Doughnut));
            } else {
                p.put("chart:reverse-direction", c.cat_reversed);
            }
            let style = self.style(&p, &line, &text);
            self.w.open("chart:axis", &[("chart:dimension", dimension), ("chart:name", name), ("chart:style-name", &style)]);
            let title = match name {
                "primary-x" => c.axis_titles.0.as_deref(),
                "primary-y" => c.axis_titles.1.as_deref(),
                _ => None,
            };
            if let Some(t) = title.filter(|t| !t.is_empty()) {
                let mut turned = Props::default();
                if of_values != c.kind.horizontal() {
                    turned.put("style:rotation-angle", 90);
                }
                let style = self.style(&turned, &Props::default(), &text);
                self.w.open("chart:title", &[("chart:style-name", &style)]);
                self.w.leaf("text:p", &[], t);
                self.w.close();
            }
            if !of_values && !self.scatter() {
                let cells = range(0, 2, self.rows() + 1);
                self.w.empty("chart:categories", &[("table:cell-range-address", &cells)]);
            }
            if name == "primary-y" && c.gridlines && !round {
                let mut g = Props::default();
                g.put("svg:stroke-color", "#d9d9d9").put("svg:stroke-width", "0.75pt");
                let style = self.style(&Props::default(), &g, "");
                self.w.empty("chart:grid", &[("chart:class", "major"), ("chart:style-name", &style)]);
            }
            self.w.close();
        }
    }

    fn series(&mut self, out: &mut Out, i: usize, s: &Series, rows: usize, size: f64) {
        let c = self.c;
        let kind = c.series_kind(s);
        let lines = matches!(kind, ChartType::Line | ChartType::LineMarkers | ChartType::StackedLine | ChartType::Scatter | ChartType::Radar);
        let color = deckcraft_render::chart_series_color(self.ctx, c, i);
        let mut p = Props::default();
        let marks = kind == ChartType::LineMarkers || kind == ChartType::Scatter || s.marker.as_deref().is_some_and(|m| m != "none");
        if lines && marks && s.marker.as_deref() != Some("none") {
            p.put("chart:symbol-type", "named-symbol")
                .put("chart:symbol-name", "circle")
                .put("chart:symbol-width", "6pt")
                .put("chart:symbol-height", "6pt");
        } else {
            p.put("chart:symbol-type", "none");
        }
        if s.smooth {
            p.put("chart:interpolation", "cubic-spline");
        }
        if c.series_data_labels(s) {
            p.put("chart:data-label-number", if c.kind.percent() { "percentage" } else { "value" });
        }
        if kind == ChartType::Doughnut {
            p.put("chart:hole-size", pct(c.hole_size));
        }
        let mut g = Props::default();
        let fill = s.fill.clone().unwrap_or_else(|| Fill::solid(ColorRef::rgb(color)));
        out.fill(self.ctx, Some(&fill), None, &mut g);
        let line = match &s.line {
            Some(l) => Line { width: l.width.or(Some(if lines { 2.25 } else { 0.75 })), fill: l.fill.clone().or(Some(fill)), ..l.clone() },
            None if lines && kind != ChartType::Scatter => Line { fill: Some(fill), width: Some(2.25), ..Default::default() },
            None => Line::none(),
        };
        out.line(self.ctx, &line, None, &mut g);
        let text = self.text(size, false);
        let style = self.style(&p, &g, &text);
        let col = self.column_of(i);
        let (values, label) = (range(col, 2, rows + 1), range(col, 1, 1));
        let class = class(kind).unwrap_or("chart:bar");
        let mut tag = self.w.tag("chart:series").attr("chart:style-name", style).attr("chart:values-cell-range-address", values);
        tag = tag.attr("chart:label-cell-address", label).attr("chart:class", class);
        if c.on_secondary(s) {
            tag = tag.attr("chart:attached-axis", "secondary-y");
        }
        tag.open();
        if self.scatter() {
            let cells = range(col - 1, 2, rows + 1);
            self.w.empty("chart:domain", &[("table:cell-range-address", &cells)]);
        }
        let each = matches!(c.kind, ChartType::Pie | ChartType::Doughnut) || (c.vary_colors && c.series.len() == 1 && !lines);
        for n in 0..s.values.len().min(rows).min(1000) {
            let own = s.point_fills.iter().find(|(at, _)| *at == n).map(|(_, f)| f.clone());
            let Some(f) = own.or_else(|| each.then(|| Fill::solid(ColorRef::rgb(deckcraft_render::chart_series_color(self.ctx, c, n))))) else {
                self.w.empty("chart:data-point", &[]);
                continue;
            };
            let mut g = Props::default();
            out.fill(self.ctx, Some(&f), None, &mut g);
            let style = self.style(&Props::default(), &g, "");
            self.w.empty("chart:data-point", &[("chart:style-name", &style)]);
        }
        self.w.close();
    }

    fn data(&mut self) {
        let c = self.c;
        let columns = self.column_of(c.series.len().saturating_sub(1));
        self.w.open("table:table", &[("table:name", "local-table")]);
        self.w.open("table:table-header-columns", &[]);
        self.w.empty("table:table-column", &[]);
        self.w.close();
        self.w.open("table:table-columns", &[]);
        self.w.tag("table:table-column").attr("table:number-columns-repeated", columns).empty();
        self.w.close();
        self.w.open("table:table-header-rows", &[]);
        self.w.open("table:table-row", &[]);
        self.words("");
        for s in &c.series {
            if self.c.kind == ChartType::Scatter {
                self.words("");
            }
            self.words(&s.name);
        }
        self.w.close();
        self.w.close();
        self.w.open("table:table-rows", &[]);
        for r in 0..self.rows() {
            self.w.open("table:table-row", &[]);
            self.words(c.categories.get(r).map_or("", String::as_str));
            for s in &c.series {
                if self.scatter() {
                    self.number(s.x_values.get(r).copied().flatten().or(Some((r + 1) as f64)));
                }
                self.number(s.values.get(r).copied().flatten());
            }
            self.w.close();
        }
        self.w.close();
        self.w.close();
    }

    fn words(&mut self, text: &str) {
        self.w.open("table:table-cell", &[("office:value-type", "string")]);
        self.w.leaf("text:p", &[], text);
        self.w.close();
    }

    fn number(&mut self, v: Option<f64>) {
        // An empty cell of a chart is one that is not a number.
        let text = v.map_or_else(|| "NaN".into(), |v| v.to_string());
        self.w.open("table:table-cell", &[("office:value-type", "float"), ("office:value", &text)]);
        self.w.leaf("text:p", &[], &text);
        self.w.close();
    }
}
