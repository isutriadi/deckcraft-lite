//! Dialogs for what the menus added after the first ones: comments, custom shows, guides and the like.
use deckcraft_engine::{Session, Target};
use deckcraft_model::ShapeKind;
use serde_json::{Value as Json, json};

use crate::answers::{Answer, Steps};
use crate::dialogs::{DIAGRAMS, PT_PER_CM, Table, chosen, names, value_of};
use crate::form::{Field, Form, number};
use crate::lang::{fill, tr};

const CASES: [(&str, &str); 5] =
    [("Sentence case.", "sentence"), ("lowercase", "lower"), ("UPPERCASE", "upper"), ("Capitalize Each Word", "title"), ("tOGGLE cASE", "toggle")];
const CORRECTIONS: [(&str, &str); 8] = [
    ("Replace text as you type", "on"),
    ("Correct TWo INitial capitals", "twoInitials"),
    ("Capitalize first letter of sentences", "sentenceCaps"),
    ("Capitalize names of days", "days"),
    ("Correct cAPS LOCK", "capsLock"),
    ("Fractions", "fractions"),
    ("Ordinals", "ordinals"),
    ("Automatic lists", "lists"),
];
const WAYS: [(&str, &str); 2] = [("Vertical", "v"), ("Horizontal", "h")];
const PLACEHOLDERS: [(&str, &str); 6] =
    [("Content", "content"), ("Text", "text"), ("Picture", "picture"), ("Chart", "chart"), ("Table", "table"), ("Media", "media")];
const LAYOUTS: [(&str, &str); 8] = [
    ("List", "list"),
    ("Process", "process"),
    ("Cycle", "cycle"),
    ("Organization", "hierarchy"),
    ("Pyramid", "pyramid"),
    ("Matrix", "matrix"),
    ("Venn", "venn"),
    ("Timeline", "timeline"),
];
const COLOURS: [(&str, &str); 7] = [
    ("Colorful", "colorful"),
    ("Accent 1", "accent1"),
    ("Accent 2", "accent2"),
    ("Accent 3", "accent3"),
    ("Accent 4", "accent4"),
    ("Accent 5", "accent5"),
    ("Accent 6", "accent6"),
];

/// Every dialog here, for the tests.
#[cfg(test)]
pub(crate) const DIALOGS: [&str; 12] = [
    "case",
    "autocorrect",
    "comment",
    "comments",
    "customShows",
    "guides",
    "pictureStyle",
    "icons",
    "themeFonts",
    "diagramChange",
    "placeholder",
    "pattern",
];

const OK: [&str; 2] = ["OK", "Cancel"];

fn choice(id: &'static str, label: &'static str, table: &Table, now: &str) -> Field {
    let now = table.iter().find(|t| t.1 == now).map_or("", |t| t.0);
    Field::choice(id, label, names(table), now)
}

fn query(s: &mut Session, id: &str) -> Vec<Json> {
    s.execute(id, &json!({})).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

fn text_of(v: &Json) -> &str {
    v.as_str().unwrap_or_default()
}

/// Labels of a gallery of the engine.
fn labels(all: &[Json]) -> Vec<String> {
    all.iter().map(|v| text_of(&v["label"]).to_owned()).collect()
}

pub(crate) fn build(s: &mut Session, name: &str) -> Option<Form> {
    Some(match name {
        "case" => Form::new("case", "Change Case", vec![choice("mode", "Case", &CASES, "sentence")], &OK),
        "autocorrect" => autocorrect(s)?,
        "comment" => {
            s.active()?.current_slide()?;
            Form::new("comment", "New Comment", vec![Field::text("text", "Comment", "")], &OK)
        }
        "comments" => comments(s)?,
        "customShows" => {
            let d = s.active()?;
            let list: Vec<String> = d.doc.custom_shows.iter().map(|c| c.name.clone()).collect();
            let fields = vec![
                Field::list("list", list, None, 5),
                Field::text("name", "Name", ""),
                Field::text("slides", "Slides", ""),
                Field::note(tr("Write the slides as 1-3, 5.")),
            ];
            Form::new("customShows", "Custom Shows", fields, &["Save", "Delete", "Show", "Close"])
        }
        "guides" => {
            let d = s.active()?;
            let line = |g: &deckcraft_model::DrawGuide| {
                let way = if g.vertical { tr("Vertical") } else { tr("Horizontal") };
                format!("{way} {} cm", number(g.pos / PT_PER_CM))
            };
            let fields = vec![
                Field::list("list", d.doc.guides.iter().map(line).collect(), None, 5),
                choice("way", "Direction", &WAYS, "v"),
                Field::number("pos", "Position (cm)", (d.doc.slide_size.width / 2.0 / PT_PER_CM * 100.0).round() / 100.0),
            ];
            Form::new("guides", "Guides", fields, &["Add", "Delete", "Close"])
        }
        "pictureStyle" => {
            chosen(s).filter(|x| matches!(x.kind, ShapeKind::Picture { .. }))?;
            let (styles, recolors) = (query(s, "picture.styles"), query(s, "picture.recolors"));
            let fields = vec![
                Field::note(tr("Picture style:")),
                Field::list("style", labels(&styles), None, 6),
                Field::note(tr("Recolor:")),
                Field::list("recolor", labels(&recolors), None, 6),
            ];
            Form::new("pictureStyle", "Picture Styles", fields, &OK)
        }
        "icons" => {
            s.active()?.current_slide()?;
            let all = query(s, "insert.icons");
            Form::new("icons", "Icons", vec![Field::list("list", labels(&all), Some(0), 12)], &OK)
        }
        "themeFonts" => theme_fonts(s)?,
        "diagramChange" => {
            let shape = chosen(s)?;
            let kind = shape.diagram.as_ref().map(|d| d.kind.as_str());
            if kind.is_none() && shape.text.is_none() {
                return None;
            }
            let colours = shape.diagram.as_ref().map_or("", |d| d.colors.as_str());
            let fields = vec![choice("kind", "Kind", &LAYOUTS, kind.unwrap_or("list")), choice("colors", "Color", &COLOURS, colours)];
            Form::new("diagramChange", "Diagram", fields, &["OK", "To Text", "Cancel"])
        }
        "placeholder" => {
            // Only a layout of the slide master takes one.
            s.active().filter(|d| matches!(d.selection.target, Target::Layout { .. }))?;
            Form::new("placeholder", "Insert Placeholder", vec![choice("kind", "Kind", &PLACEHOLDERS, "content")], &OK)
        }
        "pattern" => {
            s.active()?.current_slide()?;
            let list = deckcraft_render::pattern_presets().map(str::to_owned).collect();
            let fields = vec![
                Field::list("list", list, Some(0), 8),
                Field::color("fg", "Color", "", "#1F4E79"),
                Field::color("bg", "Second color", "", "#FFFFFF"),
                Field::check("all", "All slides", false),
            ];
            Form::new("pattern", "Background Pattern", fields, &OK)
        }
        _ => return None,
    })
}

fn autocorrect(s: &mut Session) -> Option<Form> {
    let now = s.execute("text.autocorrect", &json!({})).ok()?;
    let entry = |e: &Json| format!("{} → {}", text_of(&e[0]), text_of(&e[1]));
    let entries: Vec<String> = now["entries"].as_array().into_iter().flatten().map(entry).collect();
    let mut fields: Vec<Field> = CORRECTIONS.iter().map(|(label, id)| Field::check(id, label, now[*id].as_bool().unwrap_or(false))).collect();
    fields.extend([Field::list("list", entries, None, 5), Field::text("from", "Replace", ""), Field::text("to", "With", "")]);
    Some(Form::new("autocorrect", "AutoCorrect", fields, &["OK", "Remove", "Cancel"]))
}

fn comments(s: &mut Session) -> Option<Form> {
    s.active()?.current_slide()?;
    let line = |c: &Json| {
        let replies = c["replies"].as_array().map_or(0, Vec::len);
        let mut line = format!("{}: {}", text_of(&c["author"]), text_of(&c["text"]));
        if replies > 0 {
            line.push_str(&format!(" (+{replies})"));
        }
        if c["resolved"].as_bool() == Some(true) {
            line.push_str(" ✓");
        }
        line
    };
    let list: Vec<String> = query(s, "comment.list").iter().map(line).collect();
    let sel = (!list.is_empty()).then_some(0);
    let fields = vec![Field::list("list", list, sel, 8), Field::text("text", "Reply", "")];
    Some(Form::new("comments", "Comments", fields, &["Reply", "Resolve", "Delete", "Close"]))
}

fn theme_fonts(s: &mut Session) -> Option<Form> {
    let themes = s.execute("design.themes", &json!({})).ok()?;
    let all = |key: &str, field: &str| -> Vec<String> {
        let of = |v: &Json| v.as_str().or_else(|| v[field].as_str()).map(str::to_owned);
        themes[key].as_array().into_iter().flatten().filter_map(of).collect()
    };
    let fields = vec![
        Field::note(tr("Fonts:")),
        Field::list("fonts", all("fontSchemes", "name"), None, 6),
        Field::note(tr("Effects:")),
        Field::list("effects", all("effectSchemes", "name"), None, 5),
    ];
    Some(Form::new("themeFonts", "Theme Fonts and Effects", fields, &OK))
}

/// `1-3, 5` as positions counted from 0.
pub(crate) fn slide_list(text: &str, count: usize) -> Result<Vec<usize>, String> {
    let wrong = || fill(tr("Enter {0} to {1}"), &["1", &count.to_string()]);
    let at = |t: &str| t.trim().parse::<usize>().ok().filter(|n| (1..=count).contains(n)).ok_or_else(wrong);
    let mut out = Vec::new();
    for part in text.split([',', ';']).filter(|p| !p.trim().is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let (a, b) = (at(a)?, at(b)?);
        if out.len() + a.abs_diff(b) > 10_000 {
            return Err(wrong());
        }
        out.extend((a.min(b)..=a.max(b)).map(|n| n - 1));
    }
    if out.is_empty() { Err(wrong()) } else { Ok(out) }
}

/// The engine's id of the line marked in a list of one of its galleries. The galleries are the same
/// for every presentation.
fn id_at(f: &Form, field: &str, gallery: &str) -> Option<String> {
    let at = f.field_sel(field)?;
    let all = query(&mut Session::new(), gallery);
    let found = all.get(at)?;
    found["id"].as_str().or_else(|| found["name"].as_str()).map(str::to_owned)
}

pub(crate) fn submit(s: &Session, f: &Form, button: usize) -> Option<Answer> {
    let steps: Steps = match f.name {
        "case" => vec![("format.case", json!({"mode": value_of(&CASES, &f.get("mode"))}))],
        "autocorrect" => return Some(Ok(autocorrect_steps(f, button))),
        "comment" => {
            let text = f.get("text");
            if text.is_empty() {
                return Some(Err(tr("Type the text").to_owned()));
            }
            let mut p = json!({"text": text});
            if let Some(shape) = chosen(s) {
                p["id"] = json!(shape.id.0);
            }
            vec![("comment.add", p)]
        }
        "comments" => {
            let Some(index) = f.field_sel("list") else { return Some(Ok(Steps::new())) };
            match button {
                0 if f.get("text").is_empty() => return Some(Err(tr("Type the text").to_owned())),
                0 => vec![("comment.reply", json!({"index": index, "text": f.get("text")}))],
                1 => vec![("comment.resolve", json!({"index": index}))],
                _ => vec![("comment.delete", json!({"index": index}))],
            }
        }
        "customShows" => return Some(custom_show(s, f, button)),
        "guides" => return Some(guide(f, button)),
        "themeFonts" => {
            let mut steps = Steps::new();
            for (field, command) in [("fonts", "design.fonts"), ("effects", "design.effects")] {
                if f.field_sel(field).is_some() {
                    steps.push((command, json!({"name": f.get(field)})));
                }
            }
            steps
        }
        "diagramChange" => diagram(s, f, button),
        "placeholder" => vec![("master.insertPlaceholder", json!({"kind": value_of(&PLACEHOLDERS, &f.get("kind"))}))],
        "pattern" => {
            vec![("design.background", json!({"pattern": {"preset": f.get("list"), "fg": f.get("fg"), "bg": f.get("bg")}, "all": f.on("all")}))]
        }
        "pictureStyle" => {
            let mut steps = Steps::new();
            if let Some(id) = id_at(f, "style", "picture.styles") {
                steps.push(("picture.style", json!({"style": id})));
            }
            if let Some(id) = id_at(f, "recolor", "picture.recolors") {
                steps.push(("picture.recolor", json!({"preset": id})));
            }
            steps
        }
        "icons" => id_at(f, "list", "insert.icons").map(|name| ("insert.icon", json!({"name": name}))).into_iter().collect(),
        _ => return None,
    };
    Some(Ok(steps))
}

fn autocorrect_steps(f: &Form, button: usize) -> Steps {
    if button == 1 {
        let entry = f.get("list");
        let from = entry.split_once(" → ").map(|e| e.0.to_owned());
        return from.map(|from| ("text.autocorrect", json!({"remove": from}))).into_iter().collect();
    }
    let changed = CORRECTIONS.iter().filter(|c| f.changed(c.1)).map(|c| (c.1.to_owned(), json!(f.on(c.1))));
    let mut p: serde_json::Map<String, Json> = changed.collect();
    let (from, to) = (f.get("from"), f.get("to"));
    if !from.is_empty() && !to.is_empty() {
        p.insert("add".into(), json!([from, to]));
    }
    if p.is_empty() { Steps::new() } else { vec![("text.autocorrect", Json::Object(p))] }
}

fn custom_show(s: &Session, f: &Form, button: usize) -> Answer {
    let typed = f.get("name");
    let name = if typed.is_empty() { f.get("list") } else { typed };
    if name.is_empty() {
        return Err(tr("Type a name").to_owned());
    }
    if button == 1 {
        return Ok(vec![("show.customShow", json!({"name": name, "delete": true}))]);
    }
    let count = s.active().map_or(0, |d| d.doc.slides.len());
    Ok(vec![("show.customShow", json!({"name": name, "slides": slide_list(&f.get("slides"), count)?}))])
}

fn guide(f: &Form, button: usize) -> Answer {
    if button == 1 {
        return Ok(f.field_sel("list").map(|index| ("guide.delete", json!({"index": index}))).into_iter().collect());
    }
    let pos = f.num("pos")? * PT_PER_CM;
    Ok(vec![("guide.add", json!({"vertical": value_of(&WAYS, &f.get("way")) == Some("v"), "pos": pos}))])
}

fn diagram(s: &Session, f: &Form, button: usize) -> Steps {
    let Some(shape) = chosen(s) else { return Steps::new() };
    let is_diagram = shape.diagram.is_some();
    if button == 1 {
        return is_diagram.then(|| ("smartArt.toText", json!({}))).into_iter().collect();
    }
    let kind = value_of(&LAYOUTS, &f.get("kind"));
    let mut steps = Steps::new();
    if !is_diagram {
        // Only the plain kinds can be made from a list.
        let made = kind.filter(|k| DIAGRAMS.iter().any(|d| d.1 == *k));
        steps.push(("smartArt.fromText", json!({"kind": made.unwrap_or("list")})));
    }
    if is_diagram && f.changed("kind") || !is_diagram && kind.is_some_and(|k| !DIAGRAMS.iter().any(|d| d.1 == k)) {
        steps.push(("smartArt.layout", json!({"kind": kind})));
    }
    if let Some(colors) = value_of(&COLOURS, &f.get("colors")).filter(|_| f.changed("colors")) {
        steps.push(("smartArt.colors", json!({"colors": colors})));
    }
    steps
}

/// Standard base64, as the engine takes pictures.
pub(crate) fn base64(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            let six = ((n >> (18 - 6 * i)) & 63) as usize;
            out.push(if i <= chunk.len() { SET.get(six).map_or('=', |c| *c as char) } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{base64, slide_list};

    #[test]
    fn slides_are_listed_by_number_and_range() {
        assert_eq!(slide_list("3, 1-2", 3), Ok(vec![2, 0, 1]));
        for wrong in ["", "0", "4", "1-9", "a"] {
            assert!(slide_list(wrong, 3).is_err(), "{wrong}");
        }
    }

    #[test]
    fn bytes_are_written_in_fours() {
        assert_eq!([base64(b""), base64(b"f"), base64(b"fo"), base64(b"foo"), base64(b"foob")], ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
    }
}
