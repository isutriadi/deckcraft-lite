//! Charts written by other programs: their kind, looks and local data.

use craft_xml::El;
use deckcraft_model::chart::{Chart, ChartType, Series};
use deckcraft_model::{ColorRef, Fill, Line};

use super::Reader;
use super::look::color;
use super::styles::{Chain, Part, Styles};

const MAX_ROWS: usize = 20_000;
const MAX_COLUMNS: usize = 1000;
const MAX_CELLS: usize = 1_000_000;

/// A cell's text and number.
type Value = (String, Option<f64>);

impl Reader<'_> {
    /// The chart in the package's folder `href`, or `None` when the object is something else.
    pub(super) fn chart(&mut self, href: &str) -> Option<Chart> {
        let folder = href.trim_start_matches("./").trim_end_matches('/');
        let content = self.xml(&format!("{folder}/content.xml")).ok()??;
        let empty = El::new("office:document-styles");
        let styles = self.xml(&format!("{folder}/styles.xml")).ok().flatten().unwrap_or(empty);
        let e = content.path(&["office:body", "office:chart", "chart:chart"])?;
        Some(read(e, &Styles::new(&content, &styles)))
    }
}

fn style<'a>(s: &Styles<'a>, e: &El) -> Chain<'a> {
    s.chain(Part::Pages, "chart", e.attr("chart:style-name"))
}

fn read(e: &El, styles: &Styles) -> Chart {
    let plot = e.child("chart:plot-area");
    let look = plot.map(|p| style(styles, p)).unwrap_or_default();
    let on = |k: &str| look.get("style:chart-properties", k) == Some("true");
    let class = e.attr("chart:class").unwrap_or("chart:bar");
    let data = e.child("table:table").map(cells).unwrap_or_default();
    let list: Vec<&El> = plot.into_iter().flat_map(|p| p.children("chart:series")).take(256).collect();
    let marks = list.iter().any(|s| {
        let k = style(styles, s).over(&look).get("style:chart-properties", "chart:symbol-type");
        k.is_some_and(|k| k != "none")
    });
    let kind = kind(class, on("chart:vertical"), on("chart:stacked"), on("chart:percentage"), marks);
    let mut c = Chart { kind, ..Default::default() };
    c.series = list.iter().map(|s| series(s, class, &data, styles)).collect();
    let categories = plot.and_then(|p| p.find("chart:categories")).and_then(|k| k.attr("table:cell-range-address"));
    let longest = c.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    c.categories = match categories {
        Some(r) => range(r, &data).into_iter().map(|v| v.0).collect(),
        None => (1..=longest).map(|n| n.to_string()).collect(),
    };
    let words = |e: Option<&El>| e.map(|t| t.deep_text().trim().to_string()).filter(|t| !t.is_empty());
    c.title = words(e.child("chart:title"));
    c.legend = e.child("chart:legend").map(|l| {
        match l.attr("chart:legend-position") {
            Some("bottom") => "b",
            Some("top") => "t",
            Some("start") => "l",
            _ => "r",
        }
        .into()
    });
    for a in plot.into_iter().flat_map(|p| p.children("chart:axis")) {
        let s = style(styles, a);
        let num = |k: &str| s.get("style:chart-properties", k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let title = words(a.child("chart:title"));
        let hidden = s.get("style:chart-properties", "chart:display-label") == Some("false");
        match a.attr("chart:name").unwrap_or_default() {
            "secondary-y" => {
                (c.y2_min, c.y2_max, c.y2_major, c.y2_hidden) = (num("chart:minimum"), num("chart:maximum"), num("chart:interval-major"), hidden)
            }
            _ if a.attr("chart:dimension") == Some("y") => {
                (c.y_min, c.y_max, c.y_major, c.y_hidden) = (num("chart:minimum"), num("chart:maximum"), num("chart:interval-major"), hidden);
                c.gridlines = a.children("chart:grid").any(|g| g.attr("chart:class") != Some("minor"));
                c.gap_width = num("chart:gap-width").unwrap_or(c.gap_width).clamp(0.0, 500.0);
                c.overlap = num("chart:overlap").unwrap_or(c.overlap).clamp(-100.0, 100.0);
                c.axis_titles.1 = title;
            }
            _ => c.axis_titles.0 = title,
        }
    }
    c.data_labels = false;
    c
}

fn kind(class: &str, across: bool, stacked: bool, percent: bool, marks: bool) -> ChartType {
    use ChartType as T;
    match class.trim_start_matches("chart:") {
        "line" if stacked => T::StackedLine,
        "line" if marks => T::LineMarkers,
        "line" => T::Line,
        "area" if stacked || percent => T::StackedArea,
        "area" => T::Area,
        "circle" => T::Pie,
        "ring" => T::Doughnut,
        "scatter" => T::Scatter,
        "bubble" => T::Bubble,
        "radar" => T::Radar,
        "filled-radar" => T::FilledRadar,
        _ => match (across, percent, stacked) {
            (true, true, _) => T::PercentBar,
            (true, _, true) => T::StackedBar,
            (true, ..) => T::Bar,
            (_, true, _) => T::PercentColumn,
            (_, _, true) => T::StackedColumn,
            _ => T::Column,
        },
    }
}

fn series(e: &El, class: &str, data: &[Vec<Value>], styles: &Styles) -> Series {
    let look = style(styles, e);
    let values = |a: Option<&str>| a.map(|a| range(a, data).into_iter().map(|v| v.1).collect::<Vec<_>>()).unwrap_or_default();
    let own = e.attr("chart:class").filter(|c| *c != class);
    let lines = matches!(own.unwrap_or(class), "chart:line" | "chart:scatter" | "chart:radar");
    let rgb = if lines { look.graphic("svg:stroke-color").or_else(|| look.graphic("draw:fill-color")) } else { look.graphic("draw:fill-color") };
    let fill = rgb.and_then(color).map(|c| Fill::solid(ColorRef::rgb(c)));
    let mut domains = e.children("chart:domain").map(|d| values(d.attr("table:cell-range-address")));
    let point = |p: &El| style(styles, p).0.iter().find_map(|s| s.child("style:graphic-properties")?.attr("draw:fill-color")).and_then(color);
    let mut at = 0usize;
    let mut point_fills = vec![];
    for p in e.children("chart:data-point") {
        if let Some(c) = point(p).filter(|_| at < MAX_ROWS) {
            point_fills.push((at, Fill::solid(ColorRef::rgb(c))));
        }
        at = at.saturating_add(p.attr_u32("chart:repeated").unwrap_or(1).max(1) as usize);
    }
    let labels = look.get("style:chart-properties", "chart:data-label-number").is_some_and(|v| v != "none");
    Series {
        name: e.attr("chart:label-cell-address").and_then(|a| range(a, data).into_iter().next()).map(|v| v.0).unwrap_or_default(),
        values: values(e.attr("chart:values-cell-range-address")),
        x_values: domains.next().unwrap_or_default(),
        line: fill.clone().filter(|_| lines).map(|f| Line { fill: Some(f), width: look.graphic_len("svg:stroke-width"), ..Default::default() }),
        fill,
        point_fills,
        data_labels: labels.then_some(true),
        smooth: look.get("style:chart-properties", "chart:interpolation").is_some_and(|i| i != "none"),
        kind: own.map(|c| kind(c, false, false, false, false)),
        secondary_axis: e.attr("chart:attached-axis") == Some("secondary-y"),
        ..Default::default()
    }
}

/// The local table, repeated cells and rows written out.
fn cells(t: &El) -> Vec<Vec<Value>> {
    let mut out: Vec<Vec<Value>> = vec![];
    let mut total = 0;
    for r in t.find_all("table:table-row") {
        let mut row = vec![];
        for c in r.children("table:table-cell") {
            let v = c.attr("office:value").and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
            let n = (c.attr_u32("table:number-columns-repeated").unwrap_or(1).max(1) as usize).min(MAX_COLUMNS.saturating_sub(row.len()));
            let text: String = c.child_text("text:p").unwrap_or_default().chars().take(10_000).collect();
            row.extend(std::iter::repeat_n((text, v), n));
        }
        total += row.len().max(1);
        if out.len() >= MAX_ROWS || total > MAX_CELLS {
            break;
        }
        out.push(row);
    }
    out
}

/// `local-table.$B$2:.$B$5`, down a column or along a row.
fn range(a: &str, data: &[Vec<Value>]) -> Vec<Value> {
    let mut ends = a.split_whitespace().next().unwrap_or_default().split(':').filter_map(address);
    let Some((c0, r0)) = ends.next() else { return vec![] };
    let (c1, r1) = ends.next().unwrap_or((c0, r0));
    let (c1, r1) = (c1.min(MAX_COLUMNS), r1.min(data.len()));
    let cell = |r: usize, c: usize| data.get(r).and_then(|row| row.get(c)).cloned().unwrap_or_default();
    (r0..=r1.max(r0)).flat_map(|r| (c0..=c1.max(c0)).map(move |c| (r, c))).take(MAX_ROWS).map(|(r, c)| cell(r, c)).collect()
}

/// The column and row of `.$B$2`, counted from 0.
fn address(a: &str) -> Option<(usize, usize)> {
    let cell: String = a.rsplit('.').next()?.chars().filter(|c| *c != '$').collect();
    let split = cell.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = cell.split_at_checked(split)?;
    if letters.is_empty() || letters.len() > 3 || !letters.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let column = letters.bytes().fold(0usize, |n, b| n * 26 + usize::from(b - b'A') + 1);
    Some((column - 1, digits.parse::<usize>().ok()?.checked_sub(1)?.min(1_000_000)))
}
