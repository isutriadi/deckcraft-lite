//! The engine commands that the answers of a dialog become.
use deckcraft_engine::Session;
use deckcraft_model::text::TextBody;
use deckcraft_model::{PhType, Shape, ShapeKind};
use serde_json::{Value as Json, json};

use crate::colors::rgb;
use crate::dialogs::{
    ACTIONS, ALIGNS, ANCHORS, BORDERS, BUILDS, CHARTS, DASHES, DIAGRAMS, DIRECTED, DIRECTIONS, EDGES, EFFECTS, FITS, HEADS, LEGENDS, LETTERS,
    NUMBERINGS, PACES, PAGES, PT_PER_CM, REPEATS, SHAPES, SLOTS, SPEEDS, STARTS, TRANSITIONS, dates, series, value_of,
};
use crate::form::Form;
use crate::lang::{fill, tr};

pub(crate) type Steps = Vec<(&'static str, Json)>;
pub(crate) type Answer = Result<Steps, String>;

fn wrong(text: &str) -> String {
    tr(text).to_owned()
}

fn within(f: &Form, id: &str, range: std::ops::RangeInclusive<f64>) -> Result<f64, String> {
    let v = f.num(id)?;
    let ends = [range.start(), range.end()].map(|v| crate::form::number(*v));
    if range.contains(&v) { Ok(v) } else { Err(fill(tr("Enter {0} to {1}"), &[&ends[0], &ends[1]])) }
}

/// A position in the presentation from the number of a slide.
pub(crate) fn slide_index(s: &Session, f: &Form, id: &str) -> Result<usize, String> {
    let n = s.active().map_or(0, |d| d.doc.slides.len());
    within(f, id, 1.0..=n as f64).map(|v| v as usize - 1)
}

fn points(f: &Form, id: &str) -> Result<f64, String> {
    Ok(within(f, id, -200.0..=200.0)? * PT_PER_CM)
}

/// The changed numbers among `ids`, in per cent of 1.
fn parts(f: &Form, ids: &[&'static str], least: f64) -> Result<Json, String> {
    let mut out = json!({});
    for id in ids.iter().filter(|id| f.changed(id)) {
        out[*id] = json!(within(f, id, least..=100.0)? / 100.0);
    }
    Ok(out)
}

/// Paint parameters: a colour or none.
pub(crate) fn paint(value: &str) -> Json {
    if rgb(value).is_some() { json!({"color": value}) } else { json!({"none": true}) }
}

pub(crate) fn shape_named(group: &str, name: &str) -> Option<&'static str> {
    SHAPES.iter().find(|g| g.0 == group).and_then(|g| value_of(g.1, name))
}

fn given(p: &Json) -> bool {
    p.as_object().is_some_and(|o| !o.is_empty())
}

pub(crate) fn submit(s: &Session, f: &Form, button: usize) -> Answer {
    if let Some(answer) = crate::tools::submit(s, f, button) {
        return answer;
    }
    match f.name {
        "newSlide" => Ok(vec![("slide.new", json!({"layout": f.get("layout")}))]),
        "layout" => Ok(vec![("slide.layout", json!({"layout": f.get("layout")}))]),
        "goto" => Ok(vec![("slide.go", json!({"index": f.at("slide")}))]),
        "pageSetup" => page(f),
        "scheme" => Ok(scheme(f)),
        "background" => Ok(background(f, button == 1)),
        "design" => Ok(design(s, f)),
        "headerFooter" => {
            let p = json!({"date": f.on("date"), "dateText": f.get("dateText"), "slideNumber": f.on("number"), "footer": f.on("footer"), "footerText": f.get("text"), "hideOnTitle": f.on("title"), "all": button == 1});
            Ok(vec![("design.headerFooter", p)])
        }
        "properties" => {
            let keys = ["title", "subject", "author", "company", "category", "keywords", "comments"];
            let changed = keys.iter().filter(|k| f.changed(k)).map(|k| ((*k).to_owned(), json!(f.get(k))));
            let p = Json::Object(changed.collect());
            Ok(if given(&p) { vec![("file.properties", p)] } else { Vec::new() })
        }
        "font" => font(f),
        "bullets" => bullets(f),
        "paragraph" => paragraph(f),
        "replaceFont" => Ok(vec![("font.replace", json!({"from": f.get("font"), "to": f.get("font2")}))]),
        "transition" => transition(f, button == 1),
        "setup" => setup(s, f),
        "chart" => {
            let kind = value_of(&CHARTS, &f.get("kind"));
            // The slide has a title already.
            Ok(placed(s, "insert.chart", json!({"type": kind}), None).into_iter().chain([("chart.options", json!({"title": null}))]).collect())
        }
        "chartType" | "chartData" | "chartOptions" => chart(f),
        "shape" | "size" | "align" | "changeShape" | "pictureFormat" => object(f, button),
        "tableFormat" => table(f),
        "animation" => animation(s, f, button),
        "action" => action(s, f),
        _ => insert(s, f, button),
    }
}

fn page(f: &Form) -> Answer {
    let (mut w, mut h) = (f.num("w")? * PT_PER_CM, f.num("h")? * PT_PER_CM);
    if f.changed("page")
        && let Some((pw, ph)) = value_of(&PAGES, &f.get("page")).and_then(|v| v.split_once('x'))
    {
        (w, h) = (pw.parse().unwrap_or(720.0), ph.parse().unwrap_or(540.0));
    } else if !f.changed("w") && !f.changed("h") && !f.changed("portrait") {
        return Ok(Vec::new());
    }
    if !(72.0..=4032.0).contains(&w) || !(72.0..=4032.0).contains(&h) {
        return Err(fill(tr("Enter {0} to {1}"), &["2.54", "142"]));
    }
    let way = if f.on("portrait") { "portrait" } else { "landscape" };
    // Typed measures say themselves which way the page lies.
    let mut p = json!({"w": w, "h": h, "scale": if f.on("scale") { "ensureFit" } else { "none" }});
    if f.changed("portrait") || f.changed("page") {
        p["orientation"] = json!(way);
    }
    Ok(vec![("design.slideSize", p)])
}

fn scheme(f: &Form) -> Steps {
    let mut steps = Steps::new();
    let name = f.get("scheme");
    if !name.is_empty() {
        steps.push(("design.colors", json!({"name": name})));
    }
    let own = SLOTS.iter().filter(|s| f.changed(s.1)).map(|s| (s.1.to_owned(), json!(f.get(s.1))));
    let own = Json::Object(own.collect());
    if given(&own) {
        steps.push(("design.colors", json!({"colors": own})));
    }
    steps
}

fn background(f: &Form, all: bool) -> Steps {
    let mut steps = Steps::new();
    let (color, second) = (f.get("color"), f.get("second"));
    if rgb(&color).is_some() && (all || f.changed("color") || f.changed("second")) {
        let mut p = json!({"all": all});
        if rgb(&second).is_some() {
            p["gradient"] = json!({"stops": [[0, color], [1, second]], "kind": "linear", "angle": 90});
        } else {
            p["color"] = json!(color);
        }
        steps.push(("design.background", p));
    }
    if f.changed("hide") {
        steps.push(("design.hideBackgroundGraphics", json!({"hide": f.on("hide")})));
    }
    steps
}

/// A design, without the fonts that go with it: they are not on the Pi, so what is there stays.
fn design(s: &Session, f: &Form) -> Steps {
    let mut steps = vec![("design.theme", json!({"name": f.get("design")}))];
    if let Some(m) = s.active().and_then(|d| d.doc.masters.first()) {
        steps.push(("design.fonts", json!({"major": m.theme.fonts.major.latin, "minor": m.theme.fonts.minor.latin})));
    }
    steps
}

fn font(f: &Form) -> Answer {
    let mut p = json!({});
    if f.changed("font") {
        p["family"] = json!(f.get("font"));
    }
    if f.changed("size") {
        p["size"] = json!(within(f, "size", 1.0..=4000.0)?);
    }
    for id in ["bold", "italic"].iter().filter(|id| f.changed(id)) {
        p[*id] = json!(f.on(id));
    }
    if f.changed("underline") {
        p["underline"] = json!(if f.on("underline") { "sng" } else { "none" });
    }
    if f.changed("strike") {
        p["strike"] = json!(if f.on("strike") { "sng" } else { "none" });
    }
    if f.changed("color") {
        p["color"] = json!(f.get("color"));
    }
    if f.changed("super") || f.changed("sub") {
        p["baseline"] = json!(if f.on("super") {
            "super"
        } else if f.on("sub") {
            "sub"
        } else {
            "none"
        });
    }
    Ok(if given(&p) { vec![("format.fontDialog", p)] } else { Vec::new() })
}

fn bullets(f: &Form) -> Answer {
    let mut look = json!({"on": true});
    let color = f.get("color");
    if rgb(&color).is_some() {
        look["color"] = json!(color);
    }
    if f.changed("size") {
        look["size"] = json!(within(f, "size", 25.0..=400.0)?);
    }
    Ok(match f.get("kind").as_str() {
        "Bullets" => {
            look["char"] = json!(f.get("char"));
            vec![("format.bullets", look)]
        }
        "Numbers" => {
            look["scheme"] = json!(value_of(&NUMBERINGS, &f.get("scheme")));
            look["start"] = json!(within(f, "start", 1.0..=32767.0)? as u32);
            vec![("format.numbering", look)]
        }
        _ => vec![("format.bullets", json!({"on": false})), ("format.numbering", json!({"on": false}))],
    })
}

fn paragraph(f: &Form) -> Answer {
    let mut p = json!({});
    if f.changed("align") {
        p["align"] = json!(value_of(&ALIGNS, &f.get("align")));
    }
    for (id, key, most) in [("lines", "lineSpacing", 10.0), ("before", "spaceBefore", 1584.0), ("after", "spaceAfter", 1584.0)] {
        if f.changed(id) && !f.get(id).is_empty() {
            p[key] = json!(within(f, id, 0.0..=most)?);
        }
    }
    Ok(if given(&p) { vec![("format.paragraph", p)] } else { Vec::new() })
}

fn transition(f: &Form, all: bool) -> Answer {
    let mut steps = Steps::new();
    if (f.changed("kind") || f.changed("speed"))
        && let Some((kind, option)) = value_of(&TRANSITIONS, &f.get("kind")).and_then(|v| v.split_once(' '))
    {
        let time = value_of(&SPEEDS, &f.get("speed")).and_then(|v| v.parse::<u32>().ok());
        let mut p = json!({"kind": kind, "duration": time});
        if !option.is_empty() {
            p["option"] = json!(option);
        }
        steps.push(("transition.set", p));
    }
    if ["click", "timed", "after"].iter().any(|id| f.changed(id)) {
        let after = if f.on("timed") { json!((within(f, "after", 0.0..=3600.0)? * 1000.0) as u32) } else { Json::Null };
        steps.push(("transition.timing", json!({"onClick": f.on("click"), "after": after})));
    }
    if all {
        steps.push(("transition.applyAll", json!({})));
    }
    Ok(steps)
}

fn setup(s: &Session, f: &Form) -> Answer {
    let mut p = json!({"loop": f.on("loop"), "noAnimation": f.on("still"), "useTimings": f.on("timings")});
    if f.get("from").is_empty() && f.get("to").is_empty() {
        p["all"] = json!(true);
    } else {
        let (from, to) = (slide_index(s, f, "from")? + 1, slide_index(s, f, "to")? + 1);
        if from > to {
            return Err(wrong("The first slide comes after the last"));
        }
        (p["from"], p["to"]) = (json!(from), json!(to));
    }
    Ok(vec![("show.setup", p)])
}

/// Insert something where the slide has room for it: in the place of an empty text box of the layout,
/// or else under the title. `height` is for what has a height of its own.
fn placed(s: &Session, id: &'static str, mut params: Json, height: Option<f64>) -> Steps {
    let Some((d, slide)) = s.active().and_then(|d| d.current_slide().map(|slide| (d, slide))) else { return vec![(id, params)] };
    let place = |shape| deckcraft_engine::cmd::xfrm_of(&d.doc, &d.selection, shape);
    let is = |shape: &Shape, kinds: &[PhType]| shape.ph.as_ref().is_some_and(|p| kinds.contains(&p.kind));
    let empty = |shape: &Shape| matches!(shape.kind, ShapeKind::Shape) && shape.text.as_ref().is_none_or(TextBody::is_empty);
    let mut steps = Steps::new();
    let mut room = None;
    if let Some(body) = slide.shapes.iter().find(|x| is(x, &[PhType::Body, PhType::Obj]) && empty(x)) {
        let x = place(body);
        room = Some([x.x, x.y, x.w, x.h]);
        steps.push(("edit.delete", json!({"ids": [body.id]})));
    } else if let Some(title) = slide.shapes.iter().find(|x| is(x, &[PhType::Title])) {
        let (page, x) = (d.doc.slide_size, place(title));
        let top = x.y + x.h + page.height * 0.03;
        // A title at the foot of the slide leaves no room under it.
        room = (top < page.height * 0.6).then_some([x.x, top, x.w, page.height * 0.92 - top]);
    }
    if let Some([x, y, w, h]) = room {
        params["rect"] = json!([x, y, w, height.unwrap_or(h).min(h)]);
    }
    steps.push((id, params));
    steps
}

fn chart(f: &Form) -> Answer {
    let kind = json!({"type": value_of(&CHARTS, &f.get("kind"))});
    Ok(match f.name {
        "chartType" => vec![("chart.type", kind)],
        "chartOptions" => {
            let (title, legend) = (f.get("title"), value_of(&LEGENDS, &f.get("legend")).filter(|l| *l != "none"));
            let title = if title.is_empty() { Json::Null } else { json!(title) };
            vec![("chart.options", json!({"title": title, "legend": legend, "dataLabels": f.on("labels"), "gridlines": f.on("grid")}))]
        }
        _ => {
            let rows: Vec<Json> = series(f)?.into_iter().map(|(name, values)| json!({"name": name, "values": values})).collect();
            let categories: Vec<String> = f.get("categories").split(';').map(|c| c.trim().to_owned()).collect();
            vec![("chart.data", json!({"categories": categories, "series": rows}))]
        }
    })
}

fn object(f: &Form, button: usize) -> Answer {
    match f.name {
        "shape" => shape(f),
        "size" => {
            let mut p = json!({});
            for id in ["w", "h", "x", "y"].iter().filter(|id| f.changed(id)) {
                let v = points(f, id)?;
                if matches!(*id, "w" | "h") && v < 0.0 {
                    return Err(wrong("A size cannot be negative"));
                }
                p[*id] = json!(v);
            }
            if f.changed("rot") {
                p["rot"] = json!(within(f, "rot", -3600.0..=3600.0)?);
            }
            if f.on("ratio") && given(&p) {
                p["lockAspect"] = json!(true);
            }
            Ok(if given(&p) { vec![("shape.sizePosition", p)] } else { Vec::new() })
        }
        "align" => {
            let edge = value_of(&EDGES, &f.get("edge")).ok_or_else(|| wrong("Choose one of the list"))?;
            let to = if f.on("slide") { "slide" } else { "selection" };
            Ok(match edge {
                "horizontal" | "vertical" => vec![("arrange.distribute", json!({"dir": edge, "to": to}))],
                _ => vec![("arrange.align", json!({"edge": edge, "to": to}))],
            })
        }
        "changeShape" => {
            let preset =
                shape_named(&f.get("group"), &f.get("list")).filter(|p| !p.starts_with("button ")).ok_or_else(|| wrong("Choose one of the list"))?;
            Ok(vec![("shape.change", json!({"preset": preset}))])
        }
        _ if button == 1 => Ok(vec![("picture.reset", json!({}))]),
        _ => {
            let mut steps = Steps::new();
            let mut p = parts(f, &["brightness", "contrast"], -100.0)?;
            if f.changed("gray") {
                p["grayscale"] = json!(f.on("gray"));
            }
            if given(&p) {
                steps.push(("picture.adjust", p));
            }
            let crop = parts(f, &["left", "top", "right", "bottom"], 0.0)?;
            if given(&crop) {
                steps.push(("picture.crop", crop));
            }
            Ok(steps)
        }
    }
}

fn shape(f: &Form) -> Answer {
    let mut steps = Steps::new();
    if f.changed("fill") || f.changed("clear") {
        let mut p = paint(&f.get("fill"));
        if f.changed("clear") {
            p["transparency"] = json!(within(f, "clear", 0.0..=100.0)? / 100.0);
        }
        steps.push(("shape.fill", p));
    }
    let mut line = if f.changed("line") { paint(&f.get("line")) } else { json!({}) };
    if line["none"] != true {
        if f.changed("weight") {
            line["width"] = json!(within(f, "weight", 0.0..=1584.0)?);
        }
        if f.changed("dash") {
            line["dash"] = json!(value_of(&DASHES, &f.get("dash")));
        }
        for id in ["head", "tail"].iter().filter(|id| f.changed(id)) {
            line[*id] = json!(value_of(&HEADS, &f.get(id)));
        }
    }
    // A key that was only looked at is there as null.
    if let Some(o) = line.as_object_mut() {
        o.retain(|_, v| !v.is_null());
    }
    if given(&line) {
        steps.push(("shape.line", line));
    }
    if f.changed("anchor") {
        steps.push(("format.anchor", json!({"anchor": value_of(&ANCHORS, &f.get("anchor"))})));
    }
    if f.changed("fit") {
        steps.push(("format.autofit", json!({"mode": value_of(&FITS, &f.get("fit"))})));
    }
    if f.changed("wrap") {
        steps.push(("format.wrap", json!({"on": f.on("wrap")})));
    }
    let mut margins = json!({});
    for id in ["left", "right", "top", "bottom"].iter().filter(|id| f.changed(id)) {
        margins[*id] = json!(within(f, id, 0.0..=50.0)? * PT_PER_CM);
    }
    if given(&margins) {
        steps.push(("format.margins", margins));
    }
    Ok(steps)
}

fn table(f: &Form) -> Answer {
    let mut steps = Steps::new();
    if f.changed("style") {
        let style = deckcraft_model::table::table_styles().into_iter().find(|s| s.1 == f.get("style")).map(|s| s.0);
        steps.push(("table.style", json!({"style": style})));
    }
    let options = [("header", "headerRow"), ("total", "totalRow"), ("bands", "bandedRows"), ("first", "firstColumn")];
    let p = Json::Object(options.iter().filter(|o| f.changed(o.0)).map(|o| (o.1.to_owned(), json!(f.on(o.0)))).collect());
    if given(&p) {
        steps.push(("table.options", p));
    }
    if f.changed("fill") {
        steps.push(("table.cellFill", paint(&f.get("fill"))));
    }
    if let Some(which) = value_of(&BORDERS, &f.get("which")).filter(|w| !w.is_empty()) {
        steps.push(("table.borders", json!({"which": which, "color": f.get("line"), "width": within(f, "weight", 0.0..=100.0)?})));
    }
    if f.changed("anchor") {
        steps.push(("table.cellAlign", json!({"anchor": value_of(&ANCHORS, &f.get("anchor"))})));
    }
    Ok(steps)
}

fn animation(s: &Session, f: &Form, button: usize) -> Result<Steps, String> {
    let count = s.active().and_then(|d| d.current_slide()).map_or(0, |s| s.animations.len());
    if button > 0 {
        let from = f.at("order");
        let to = if button == 1 { from.checked_sub(1) } else { Some(from + 1).filter(|t| *t < count) };
        return Ok(to.map(|to| ("animation.move", json!({"index": from, "to": to}))).into_iter().collect());
    }
    let effect = value_of(&EFFECTS, &f.get("effect")).unwrap_or("none");
    let old = f.get("index").parse::<usize>().ok();
    let adding = old.is_some() && f.on("add");
    if effect == "none" {
        let removed = old.filter(|_| !adding && f.changed("effect"));
        return Ok(removed.map(|index| ("animation.remove", json!({"index": index}))).into_iter().collect());
    }
    let mut steps = Steps::new();
    // A new effect starts out plain, so what the dialog shows is set again.
    let new = old.is_none() || adding || f.changed("effect");
    // The line of the order that is edited. Without one, the commands take the marked objects.
    let index = if adding { Some(count) } else { old };
    let at = |mut p: Json| {
        if let Some(index) = index {
            p["index"] = json!(index);
        }
        p
    };
    let (effect, way) = effect.split_once(':').unwrap_or((effect, ""));
    if new {
        let class = deckcraft_model::anim::ANIMATIONS.iter().find(|a| a.0 == effect).map_or("entrance", |a| a.2.xml());
        let mut p = json!({"effect": effect, "class": class});
        if !way.is_empty() {
            p["option"] = json!(way);
        }
        if old.is_some() {
            p["ids"] = json!([f.get("shape").parse::<u32>().unwrap_or_default()]);
        }
        steps.push(("animation.add", p));
        if let Some(old) = old.filter(|_| !adding) {
            // The new effect takes the place of the one it replaces.
            steps.push(("animation.remove", json!({"index": old})));
            steps.push(("animation.move", json!({"index": count - 1, "to": old})));
        }
    }
    if new || f.changed("start") {
        steps.push(("animation.timing", at(json!({"start": value_of(&STARTS, &f.get("start"))}))));
    }
    if new || f.changed("speed") {
        // An effect that takes no time keeps taking none.
        let time = value_of(&PACES, &f.get("speed")).and_then(|v| v.parse::<u32>().ok());
        if let Some(time) = time.filter(|_| f.changed("speed") || !matches!(effect, "appear" | "disappear")) {
            steps.push(("animation.timing", at(json!({"duration": time}))));
        }
    }
    if new || f.changed("delay") || f.changed("repeat") {
        let delay = f.num("delay")?;
        if !(0.0..=600.0).contains(&delay) {
            return Err(fill(tr("Enter {0} to {1}"), &["0", "600"]));
        }
        let repeat = value_of(&REPEATS, &f.get("repeat")).and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
        steps.push(("animation.timing", at(json!({"delay": (delay * 1000.0).round() as u64, "repeat": repeat}))));
    }
    if DIRECTED.contains(&effect) && (new || f.changed("direction")) {
        steps.push(("animation.options", at(json!({"option": value_of(&DIRECTIONS, &f.get("direction"))}))));
    }
    if new || f.changed("build") {
        steps.push(("animation.options", at(json!({"textBuild": value_of(&BUILDS, &f.get("build"))}))));
    }
    if new || f.changed("letters") {
        steps.push(("animation.options", at(json!({"textSteps": value_of(&LETTERS, &f.get("letters"))}))));
    }
    Ok(steps)
}

fn action(s: &Session, f: &Form) -> Answer {
    let action = value_of(&ACTIONS, &f.get("action")).unwrap_or("none");
    let mut p = json!({"action": action});
    match action {
        "slide" => p["slide"] = json!(slide_index(s, f, "slide")?),
        "url" => p["url"] = json!(address(&f.get("url"))?),
        _ => {}
    }
    Ok(vec![("shape.action", p)])
}

/// An address the show may open. A bare name is a web page, one with @ a mail address.
fn address(text: &str) -> Result<String, String> {
    let url = match text {
        t if t.contains(':') => t.to_owned(),
        t if t.contains('@') => format!("mailto:{t}"),
        t => format!("https://{t}"),
    };
    if text.is_empty() || !deckcraft_anim::safe_url(&url) { Err(wrong("Type a web or mail address")) } else { Ok(url) }
}

fn insert(s: &Session, f: &Form, button: usize) -> Answer {
    let editing = s.active().is_some_and(|d| d.selection.text.is_some());
    Ok(match f.name {
        "dateTime" => {
            let at = f.at("date");
            if f.on("update") {
                let format = ["datetime1", "datetime10"].get(at).ok_or_else(|| wrong("Only the first two can update by themselves"))?;
                vec![("insert.dateTime", json!({"format": format, "update": true, "language": "en-GB"}))]
            } else {
                let text = dates().get(at).cloned().unwrap_or_default();
                vec![if editing { ("text.insert", json!({"text": text})) } else { ("insert.textBox", json!({"text": text})) }]
            }
        }
        "symbol" => vec![("insert.symbol", json!({"text": f.get("char")}))],
        "decorText" => {
            let text = f.get("text");
            if text.is_empty() {
                return Err(wrong("Type the text"));
            }
            vec![("insert.wordArt", json!({"text": text, "style": f.at("style")}))]
        }
        "table" => {
            let (rows, cols) = (within(f, "rows", 1.0..=75.0)? as u32, within(f, "cols", 1.0..=30.0)? as u32);
            placed(s, "insert.table", json!({"rows": rows, "cols": cols}), Some(f64::from(rows) * 30.0))
        }
        "diagram" => {
            // A leading tab puts an item under the one before it.
            let item = |t: &str| t.trim().trim_start_matches('>').trim_start().to_owned();
            let depth = |t: &str| "\t".repeat(t.trim().chars().take_while(|c| *c == '>').count());
            let items: Vec<String> = f.get("items").split(';').filter(|t| !t.trim().is_empty()).map(|t| depth(t) + &item(t)).collect();
            let mut p = json!({"kind": value_of(&DIAGRAMS, &f.get("kind"))});
            if !items.is_empty() {
                p["items"] = json!(items);
            }
            vec![("insert.smartArt", p)]
        }
        "link" => link(f, button, editing)?,
        _ => Vec::new(),
    })
}

fn link(f: &Form, button: usize, editing: bool) -> Answer {
    if button == 1 {
        return if editing { Err(wrong("Select the object to remove its link")) } else { Ok(vec![("shape.action", json!({"action": "none"}))]) };
    }
    let mut p = match f.get("slide").split_once('.').and_then(|(n, _)| n.parse::<usize>().ok()) {
        Some(n) => json!({"slide": n - 1}),
        None => json!({"url": address(&f.get("url"))?}),
    };
    let text = f.get("text");
    if !text.is_empty() {
        p["text"] = json!(text);
    }
    Ok(vec![("insert.hyperlink", p)])
}
