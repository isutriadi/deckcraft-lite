//! What each dialog asks. What its answers do is in `answers`.
use deckcraft_engine::{Session, page_size};
use deckcraft_model::anim::TextPiece;
use deckcraft_model::resolve::{self, Ctx};
use deckcraft_model::text::{Anchor, AutoFit};
use deckcraft_model::{Fill, Presentation, Shape, ShapeKind};
use serde_json::{Value as Json, json};

use crate::form::{Field, Form, number};
use crate::lang::{fill, tr};

pub(crate) const DOCUMENTS: [&str; 7] = ["pptx", "odp", "ppt", "ppsx", "potx", "otp", "deckcraft"];
/// What can be saved: the older `.ppt` is only opened.
pub(crate) const SAVES: [&str; 3] = ["pptx", "odp", "deckcraft"];
pub(crate) const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "bmp"];
const FONTS: [&str; 6] = ["Arial", "Calibri", "Courier New", "DejaVu Sans", "Tahoma", "Times New Roman"];
pub(crate) const SIZES: [&str; 17] = ["8", "10", "12", "14", "16", "18", "20", "24", "28", "32", "36", "40", "44", "48", "54", "60", "72"];
pub(crate) const PT_PER_CM: f64 = 72.0 / 2.54;
pub(crate) type Table = [(&'static str, &'static str)];

pub(crate) const PAGES: [(&str, &str); 7] = [
    ("On-screen Show (4:3)", "720x540"),
    ("Widescreen (16:9)", "960x540"),
    ("On-screen Show (16:10)", "720x450"),
    ("A4 Paper", "780x540"),
    ("Letter Paper", "720.1x540"),
    ("Banner", "576x72"),
    ("Custom", ""),
];
pub(crate) const ZOOMS: [&str; 8] = ["Fit", "33%", "50%", "66%", "75%", "100%", "150%", "200%"];
pub(crate) const CHARTS: [(&str, &str); 12] = [
    ("Column", "column"),
    ("Stacked Column", "stackedColumn"),
    ("Bar", "bar"),
    ("Stacked Bar", "stackedBar"),
    ("Line", "line"),
    ("Line with Markers", "lineMarkers"),
    ("Pie", "pie"),
    ("Doughnut", "doughnut"),
    ("Area", "area"),
    ("Stacked Area", "stackedArea"),
    ("Scatter", "scatter"),
    ("Radar", "radar"),
];
pub(crate) const LEGENDS: [(&str, &str); 5] = [("Right", "r"), ("Bottom", "b"), ("Top", "t"), ("Left", "l"), ("None", "none")];
pub(crate) const DIAGRAMS: [(&str, &str); 6] =
    [("List", "list"), ("Process", "process"), ("Cycle", "cycle"), ("Organization", "hierarchy"), ("Pyramid", "pyramid"), ("Matrix", "matrix")];
pub(crate) const BULLETS: [&str; 9] = ["•", "○", "■", "□", "◆", "➢", "✓", "–", "»"];
pub(crate) const NUMBERINGS: [(&str, &str); 7] = [
    ("1. 2. 3.", "arabicPeriod"),
    ("1) 2) 3)", "arabicParenR"),
    ("I. II. III.", "romanUcPeriod"),
    ("i. ii. iii.", "romanLcPeriod"),
    ("A. B. C.", "alphaUcPeriod"),
    ("a. b. c.", "alphaLcPeriod"),
    ("a) b) c)", "alphaLcParenR"),
];
pub(crate) const ALIGNS: [(&str, &str); 4] = [("Left", "left"), ("Center", "center"), ("Right", "right"), ("Justify", "justify")];
pub(crate) const ANCHORS: [(&str, &str); 3] = [("Top", "top"), ("Middle", "middle"), ("Bottom", "bottom")];
pub(crate) const FITS: [(&str, &str); 3] = [("Do Not Fit", "none"), ("Shrink Text", "shrink"), ("Resize Shape", "resize")];
pub(crate) const DASHES: [(&str, &str); 6] = [
    ("Solid", "solid"),
    ("Round Dots", "sysDot"),
    ("Square Dots", "sysDash"),
    ("Dash", "dash"),
    ("Dash and Dot", "dashDot"),
    ("Long Dash", "lgDash"),
];
pub(crate) const WEIGHTS: [&str; 9] = ["0.25", "0.5", "0.75", "1", "1.5", "2.25", "3", "4.5", "6"];
pub(crate) const HEADS: [(&str, &str); 6] =
    [("None", "none"), ("Arrow", "triangle"), ("Open Arrow", "arrow"), ("Sharp Arrow", "stealth"), ("Diamond", "diamond"), ("Oval", "oval")];
/// Both ends of a line at once, for the toolbar.
pub(crate) const ENDS: [(&str, &str); 6] = [
    ("No Arrows", "none none"),
    ("Arrow at End", "none triangle"),
    ("Arrow at Start", "triangle none"),
    ("Arrows at Both Ends", "triangle triangle"),
    ("Open Arrow at End", "none arrow"),
    ("Oval at Start, Arrow at End", "oval triangle"),
];
pub(crate) const EDGES: [(&str, &str); 8] = [
    ("Left", "left"),
    ("Center", "center"),
    ("Right", "right"),
    ("Top", "top"),
    ("Middle", "middle"),
    ("Bottom", "bottom"),
    ("Distribute Horizontally", "horizontal"),
    ("Distribute Vertically", "vertical"),
];
pub(crate) const BORDERS: [(&str, &str); 6] =
    [("No Change", ""), ("All", "all"), ("Outside", "outside"), ("Inside", "inside"), ("Bottom", "bottom"), ("None", "none")];
/// The transitions this window can play as they are, with their options.
pub(crate) const TRANSITIONS: [(&str, &str); 25] = [
    ("No Transition", "none "),
    ("Cut", "cut "),
    ("Blinds Horizontal", "blinds horz"),
    ("Blinds Vertical", "blinds vert"),
    ("Box In", "shape in"),
    ("Box Out", "shape out"),
    ("Checkerboard", "checker horz"),
    ("Comb Horizontal", "comb horz"),
    ("Comb Vertical", "comb vert"),
    ("Cover Left", "cover l"),
    ("Cover Up", "cover u"),
    ("Dissolve", "dissolve "),
    ("Push Left", "push l"),
    ("Push Up", "push u"),
    ("Random Bars Horizontal", "randomBar horz"),
    ("Random Bars Vertical", "randomBar vert"),
    ("Split Horizontal Out", "split horzOut"),
    ("Split Vertical In", "split vertIn"),
    ("Split Vertical Out", "split vertOut"),
    ("Uncover Left", "uncover l"),
    ("Uncover Down", "uncover d"),
    ("Wipe Right", "wipe r"),
    ("Wipe Left", "wipe l"),
    ("Wipe Down", "wipe d"),
    ("Random Transition", "random "),
];
pub(crate) const SPEEDS: [(&str, &str); 3] = [("Slow", "500"), ("Medium", "400"), ("Fast", "250")];
/// Effects that really play, by the engine's id, with a motion path's direction after a colon.
pub(crate) const EFFECTS: [(&str, &str); 51] = [
    ("No Effect", "none"),
    ("Appear", "appear"),
    ("Fade In", "fade"),
    ("Fly In", "fly"),
    ("Float In", "float"),
    ("Wipe In", "wipe"),
    ("Split In", "split"),
    ("Blinds In", "blinds"),
    ("Box In", "box"),
    ("Checkerboard In", "checkerboard"),
    ("Circle In", "circle"),
    ("Diamond In", "diamond"),
    ("Dissolve In", "dissolve"),
    ("Peek In", "peek"),
    ("Random Bars In", "randomBars"),
    ("Strips In", "strips"),
    ("Wheel In", "wheel"),
    ("Zoom In", "zoom"),
    ("Grow and Turn", "grow"),
    ("Swivel In", "swivel"),
    ("Bounce In", "bounce"),
    ("Pulse", "pulse"),
    ("Spin", "spin"),
    ("Grow or Shrink", "growShrink"),
    ("Teeter", "teeter"),
    ("Transparency", "transparency"),
    ("Disappear", "disappear"),
    ("Fade Out", "fadeOut"),
    ("Fly Out", "flyOut"),
    ("Float Out", "floatOut"),
    ("Wipe Out", "wipeOut"),
    ("Split Out", "splitOut"),
    ("Blinds Out", "blindsOut"),
    ("Box Out", "boxOut"),
    ("Checkerboard Out", "checkerboardOut"),
    ("Diamond Out", "diamondOut"),
    ("Dissolve Out", "dissolveOut"),
    ("Peek Out", "peekOut"),
    ("Random Bars Out", "randomBarsOut"),
    ("Strips Out", "stripsOut"),
    ("Wheel Out", "wheelOut"),
    ("Zoom Out", "zoomOut"),
    ("Shrink and Turn", "shrinkTurn"),
    ("Swivel Out", "swivelOut"),
    ("Bounce Out", "bounceOut"),
    ("Move Down", "lines:down"),
    ("Move Up", "lines:up"),
    ("Move Right", "lines:right"),
    ("Move Left", "lines:left"),
    ("Move in a Circle", "shapes:circle"),
    ("Loops", "loops"),
];
/// Seconds an effect takes, in milliseconds.
pub(crate) const PACES: [(&str, &str); 5] = [("Very Slow", "5000"), ("Slow", "3000"), ("Medium", "2000"), ("Fast", "1000"), ("Very Fast", "500")];
/// Where an effect comes from or goes to, for the effects in [`DIRECTED`].
pub(crate) const DIRECTIONS: [(&str, &str); 4] = [("From Bottom", "b"), ("From Left", "l"), ("From Top", "t"), ("From Right", "r")];
pub(crate) const DIRECTED: [&str; 6] = ["fly", "flyOut", "wipe", "wipeOut", "peek", "peekOut"];
pub(crate) const REPEATS: [(&str, &str); 6] =
    [("Once", "1"), ("Twice", "2"), ("3 times", "3"), ("5 times", "5"), ("10 times", "10"), ("Until next click", "4294967295")];
/// What of a text takes the effect one after another.
pub(crate) const LETTERS: [(&str, &str); 3] = [("All at Once", "none"), ("Word by Word", "word"), ("Letter by Letter", "letter")];
pub(crate) const STARTS: [(&str, &str); 3] = [("On Click", "onClick"), ("With Previous", "withPrevious"), ("After Previous", "afterPrevious")];
pub(crate) const BUILDS: [(&str, &str); 2] = [("All at Once", "asOne"), ("By Paragraph", "byParagraph")];
pub(crate) const ACTIONS: [(&str, &str); 9] = [
    ("None", "none"),
    ("Next Slide", "next"),
    ("Previous Slide", "previous"),
    ("First Slide", "first"),
    ("Last Slide", "last"),
    ("Last Slide Viewed", "lastViewed"),
    ("End Show", "endShow"),
    ("Slide Number...", "slide"),
    ("Address...", "url"),
];
pub(crate) const PRINTS: [(&str, &str); 7] = [
    ("Slides", "slides 1"),
    ("Handouts (2 slides per page)", "handouts 2"),
    ("Handouts (3 slides per page)", "handouts 3"),
    ("Handouts (4 slides per page)", "handouts 4"),
    ("Handouts (6 slides per page)", "handouts 6"),
    ("Handouts (9 slides per page)", "handouts 9"),
    ("Notes Pages", "notes 1"),
];
pub(crate) const PAPERS: [(&str, &str); 4] = [("A4", "a4"), ("Letter", "letter"), ("Legal", "legal"), ("A3", "a3")];
/// Colours of a scheme that a dialog offers, by the engine's names for them.
pub(crate) const SLOTS: [(&str, &str); 8] = [
    ("Background", "lt1"),
    ("Text and Lines", "dk1"),
    ("Title Text", "dk2"),
    ("Fills", "accent1"),
    ("Accent", "accent2"),
    ("Accent 2", "accent3"),
    ("Accent 3", "accent4"),
    ("Hyperlinks", "hlink"),
];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/// Kinds of shapes and the shapes of each, by the engine's names.
pub(crate) const SHAPES: [(&str, &Table); 7] = [
    ("Lines", &[("Line", "line"), ("Arrow", "straightConnector1"), ("Elbow Connector", "bentConnector3"), ("Curved Connector", "curvedConnector3")]),
    (
        "Basic Shapes",
        &[
            ("Rectangle", "rect"),
            ("Rounded Rectangle", "roundRect"),
            ("Oval", "ellipse"),
            ("Triangle", "triangle"),
            ("Right Triangle", "rtTriangle"),
            ("Parallelogram", "parallelogram"),
            ("Trapezoid", "trapezoid"),
            ("Diamond", "diamond"),
            ("Pentagon", "pentagon"),
            ("Hexagon", "hexagon"),
            ("Octagon", "octagon"),
            ("Cross", "plus"),
            ("Cylinder", "can"),
            ("Cube", "cube"),
            ("Bevel", "bevel"),
            ("Donut", "donut"),
            ("Folded Corner", "foldedCorner"),
            ("Smiley Face", "smileyFace"),
            ("Heart", "heart"),
            ("Lightning Bolt", "lightningBolt"),
            ("Sun", "sun"),
            ("Moon", "moon"),
            ("Cloud", "cloud"),
            ("Gear", "gear6"),
            ("Double Bracket", "bracketPair"),
            ("Left Brace", "leftBrace"),
            ("Right Brace", "rightBrace"),
        ],
    ),
    (
        "Block Arrows",
        &[
            ("Right Arrow", "rightArrow"),
            ("Left Arrow", "leftArrow"),
            ("Up Arrow", "upArrow"),
            ("Down Arrow", "downArrow"),
            ("Left-Right Arrow", "leftRightArrow"),
            ("Up-Down Arrow", "upDownArrow"),
            ("Four-Way Arrow", "quadArrow"),
            ("Bent Arrow", "bentArrow"),
            ("U-Turn Arrow", "uturnArrow"),
            ("Curved Arrow", "curvedRightArrow"),
            ("Striped Arrow", "stripedRightArrow"),
            ("Notched Arrow", "notchedRightArrow"),
            ("Pentagon Arrow", "homePlate"),
            ("Chevron", "chevron"),
        ],
    ),
    (
        "Flowchart",
        &[
            ("Process", "flowChartProcess"),
            ("Decision", "flowChartDecision"),
            ("Data", "flowChartInputOutput"),
            ("Predefined Process", "flowChartPredefinedProcess"),
            ("Document", "flowChartDocument"),
            ("Several Documents", "flowChartMultidocument"),
            ("Start or End", "flowChartTerminator"),
            ("Preparation", "flowChartPreparation"),
            ("Manual Input", "flowChartManualInput"),
            ("Connector", "flowChartConnector"),
            ("Stored Data", "flowChartOnlineStorage"),
            ("Disk", "flowChartMagneticDisk"),
            ("Display", "flowChartDisplay"),
        ],
    ),
    (
        "Stars and Banners",
        &[
            ("Explosion", "irregularSeal1"),
            ("4-Point Star", "star4"),
            ("5-Point Star", "star5"),
            ("8-Point Star", "star8"),
            ("16-Point Star", "star16"),
            ("Ribbon Up", "ribbon2"),
            ("Ribbon Down", "ribbon"),
            ("Vertical Scroll", "verticalScroll"),
            ("Horizontal Scroll", "horizontalScroll"),
            ("Wave", "wave"),
        ],
    ),
    (
        "Callouts",
        &[
            ("Rectangular Callout", "wedgeRectCallout"),
            ("Rounded Callout", "wedgeRoundRectCallout"),
            ("Oval Callout", "wedgeEllipseCallout"),
            ("Cloud Callout", "cloudCallout"),
            ("Line Callout", "borderCallout1"),
        ],
    ),
    (
        "Action Buttons",
        &[
            ("Back", "button back"),
            ("Forward", "button forward"),
            ("Beginning", "button beginning"),
            ("End", "button end"),
            ("Home", "button home"),
            ("Information", "button information"),
            ("Return", "button return"),
            ("Help", "button help"),
        ],
    ),
];
const CHARACTERS: &str = "©®™§¶†‡•…–—‘’“”«»°±×÷≈≠≤≥∞√∑∫∂∆πµΩαβγδθλσφω←↑→↓↔½¼¾¹²³€£¥¢ƒ♠♣♥♦■□▲▼●○";
const OK: [&str; 2] = ["OK", "Cancel"];
const APPLY: [&str; 3] = ["Apply", "Apply to All", "Cancel"];
/// Series of a chart that fit the dialog, with a row or two for new ones.
pub(crate) const SERIES: usize = 9;
const ROWS: [&str; SERIES] = ["row1", "row2", "row3", "row4", "row5", "row6", "row7", "row8", "row9"];

pub(crate) fn names(table: &Table) -> Vec<String> {
    table.iter().map(|t| t.0.to_owned()).collect()
}

/// The engine's word for a choice.
pub(crate) fn value_of(table: &Table, name: &str) -> Option<&'static str> {
    table.iter().find(|t| t.0 == name).map(|t| t.1)
}

fn name_of(table: &Table, value: &str) -> &'static str {
    table.iter().find(|t| t.1 == value).map_or("", |t| t.0)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| (*i).to_owned()).collect()
}

fn pick(id: &'static str, label: &'static str, table: &Table, now: &str) -> Field {
    Field::choice(id, label, names(table), name_of(table, now))
}

/// A list with the program's own words in it.
fn words(id: &'static str, items: Vec<String>, sel: Option<usize>, lines: i32) -> Field {
    let mut f = Field::list(id, items, sel, lines);
    f.list.words = true;
    f
}

fn cm(points: f64) -> f64 {
    points / PT_PER_CM
}

/// The fonts of the presentation, the usual ones and the current one.
pub(crate) fn font_list(s: &mut Session, now: &str) -> Vec<String> {
    let mut all = strings(&FONTS);
    let used = s.execute("font.used", &json!({})).unwrap_or_default();
    all.extend(used.as_array().into_iter().flatten().filter_map(Json::as_str).map(str::to_owned));
    all.push(now.to_owned());
    all.retain(|f| !f.is_empty());
    all.sort();
    all.dedup();
    all
}

/// The selected object.
pub(crate) fn chosen(s: &Session) -> Option<&Shape> {
    let d = s.active()?;
    let id = d.selection.shapes.first().copied().or_else(|| d.selection.text.as_ref().filter(|t| !t.notes).map(|t| t.shape));
    d.shape(id?)
}

/// The number and title of each slide.
pub(crate) fn slide_titles(doc: &Presentation) -> Vec<String> {
    let title = |i: usize, t: String| format!("{}. {}", i + 1, if t.is_empty() { fill(tr("Slide {0}"), &[&(i + 1).to_string()]) } else { t });
    doc.slides.iter().enumerate().map(|(i, s)| title(i, s.title())).collect()
}

/// What to say when a dialog has nothing to work on.
pub(crate) fn needs(name: &str) -> &'static str {
    match name {
        "tableFormat" | "merge" => "Select a table first",
        "chartType" | "chartData" | "chartOptions" => "Select a chart first",
        "pictureFormat" | "pictureStyle" => "Select a picture first",
        "diagramChange" => "Select a diagram or a list first",
        "placeholder" => "Select a layout in Slide Master view first",
        "shape" | "size" | "animation" | "action" | "align" | "changeShape" => "Select an object first",
        _ => "This needs the desktop version of DeckCraft",
    }
}

pub(crate) fn build(s: &mut Session, name: &str) -> Option<Form> {
    slide_form(s, name)
        .or_else(|| insert_form(s, name))
        .or_else(|| text_form(s, name))
        .or_else(|| object_form(s, name))
        .or_else(|| show_form(s, name))
        .or_else(|| crate::tools::build(s, name))
}

fn slide_form(s: &mut Session, name: &str) -> Option<Form> {
    Some(match name {
        "newSlide" | "layout" => {
            let d = s.active()?;
            let slide = d.current_slide();
            let master =
                d.doc.masters.iter().find(|m| slide.is_some_and(|s| m.layouts.iter().any(|l| l.id == s.layout))).or(d.doc.masters.first())?;
            let now = master.layouts.iter().position(|l| slide.is_some_and(|s| l.id == s.layout));
            // A new slide mostly has a title and a list.
            let sel = if name == "layout" { now } else { Some(1.min(master.layouts.len().saturating_sub(1))) };
            let list = words("layout", master.layouts.iter().map(|l| l.name.clone()).collect(), sel, 11);
            if name == "layout" { Form::new("layout", "Slide Layout", vec![list], &OK) } else { Form::new("newSlide", "New Slide", vec![list], &OK) }
        }
        "pageSetup" => {
            let size = page_size(s.active()?);
            let now = format!("{}x{}", size.width, size.height);
            let now = if name_of(&PAGES, &now).is_empty() { "" } else { &now };
            let fields = vec![
                pick("page", "Slides sized for", &PAGES, now),
                Field::number("w", "Width (cm)", cm(size.width)).half(),
                Field::number("h", "Height (cm)", cm(size.height)).half(),
                Field::check("portrait", "Portrait", size.height > size.width),
                Field::check("scale", "Scale the contents", true),
            ];
            Form::new("pageSetup", "Page Setup", fields, &OK)
        }
        "scheme" => {
            let themes = s.execute("design.themes", &json!({})).ok()?;
            let list = themes["colorSchemes"].as_array()?.iter().filter_map(Json::as_str).map(str::to_owned).collect();
            let d = s.active()?;
            let colors = serde_json::to_value(&d.doc.masters.first()?.theme.colors).unwrap_or_default();
            let mut fields = vec![Field::list("scheme", list, None, 9)];
            fields.extend(SLOTS.iter().map(|(label, slot)| Field::color(slot, label, "", &hex(&colors[*slot])).tab(1)));
            Form::new("scheme", "Slide Color Scheme", fields, &OK).tabbed(&["Standard", "Custom"])
        }
        "background" => {
            let d = s.active()?;
            let slide = d.current_slide()?;
            let ctx = Ctx::for_slide(&d.doc, slide)?;
            let (fill, color) = resolve::background(&ctx, Some(slide));
            let now = paint_text(&ctx, &fill, color, "");
            let fields = vec![
                Field::color("color", "Color", "", &now),
                Field::color("second", "Second color", "None", "None"),
                Field::note(tr("With a second color the background runs from one to the other.")),
                Field::check("hide", "Hide master graphics", !slide.show_master_shapes),
            ];
            Form::new("background", "Background", fields, &APPLY)
        }
        "design" => {
            let themes = s.execute("design.themes", &json!({})).ok()?;
            let list = themes["themes"].as_array()?.iter().filter_map(|t| t["name"].as_str()).map(str::to_owned).collect();
            Form::new("design", "Apply Design", vec![Field::list("design", list, Some(0), 9)], &["Apply", "Browse...", "Cancel"])
        }
        "headerFooter" => {
            let h = &s.active()?.doc.header_footer;
            let fields = vec![
                Field::check("date", "Date and time", h.date),
                Field::check("number", "Slide number", h.slide_number),
                Field::text("dateText", "Fixed date", h.date_text.clone()),
                Field::note(tr("Without a fixed date the slides show today's.")),
                Field::check("footer", "Footer", h.footer),
                Field::check("title", "Not on title slide", h.hide_on_title),
                Field::text("text", "Footer text", h.footer_text.clone()),
            ];
            Form::new("headerFooter", "Header and Footer", fields, &APPLY)
        }
        "properties" => {
            let p = &s.active()?.doc.props;
            let field = |id, label, text: &str| Field::text(id, label, text);
            let fields = vec![
                field("title", "Title", &p.title),
                field("subject", "Subject", &p.subject),
                field("author", "Author", &p.author),
                field("company", "Company", &p.company),
                field("category", "Category", &p.category),
                field("keywords", "Keywords", &p.keywords),
                field("comments", "Comments", &p.comments),
            ];
            Form::new("properties", "Properties", fields, &OK)
        }
        "goto" => {
            let d = s.active()?;
            Form::new("goto", "Go To Slide", vec![Field::list("slide", slide_titles(&d.doc), Some(d.selection.slide), 12)], &OK)
        }
        "print" => {
            let fields = vec![
                pick("what", "Print what", &PRINTS, "slides 1"),
                Field::choice("range", "Print range", strings(&["All Slides", "Current Slide", "Slides:"]), "All Slides"),
                Field::text("slides", "Slides", ""),
                pick("page", "Paper", &PAPERS, "a4"),
                Field::text("copies", "Copies", "1"),
            ];
            Form::new("print", "Print", fields, &OK)
        }
        _ => return None,
    })
}

/// A colour of the engine's JSON as `#RRGGBB`.
fn hex(v: &Json) -> String {
    let text = v.as_str().map(|t| t.trim_start_matches('#')).unwrap_or_default();
    text.get(..6).map(|t| format!("#{}", t.to_uppercase())).unwrap_or_default()
}

/// The one colour of a fill, the words for none, or nothing for gradients and pictures.
fn paint_text(ctx: &Ctx, fill: &Fill, of: Option<deckcraft_model::Rgba>, none: &str) -> String {
    match fill {
        Fill::Solid { color } => hex(&json!(ctx.color(color, of).hex())),
        Fill::None => none.into(),
        _ => String::new(),
    }
}

fn insert_form(s: &mut Session, name: &str) -> Option<Form> {
    Some(match name {
        "dateTime" => {
            let field = words("date", dates(), Some(0), 5);
            Form::new("dateTime", "Date and Time", vec![field, Field::check("update", "Update by itself", false)], &OK)
        }
        "symbol" => Form::new("symbol", "Symbol", vec![Field::palette("char", CHARACTERS)], &["Insert", "Close"]),
        "decorText" => {
            let styles: Vec<String> = (1..=8).map(|n| fill(tr("Style {0}"), &[&n.to_string()])).collect();
            let fields = vec![Field::text("text", "Text", ""), Field::list("style", styles, Some(1), 8)];
            Form::new("decorText", "Decorative Text", fields, &OK)
        }
        "chart" => Form::new("chart", "Insert Chart", vec![words("kind", names(&CHARTS), Some(0), 12)], &OK),
        "table" => {
            let fields = vec![Field::text("cols", "Columns", "3").half(), Field::text("rows", "Rows", "3").half()];
            Form::new("table", "Insert Table", fields, &OK)
        }
        "diagram" => {
            let fields = vec![
                pick("kind", "Kind", &DIAGRAMS, "hierarchy"),
                Field::text("items", "Items", ""),
                Field::note(tr("Put ; between the items, and > before one under another.")),
            ];
            Form::new("diagram", "Insert Diagram", fields, &OK)
        }
        "link" => {
            let d = s.active()?;
            let mut places = vec![String::new()];
            places.extend(slide_titles(&d.doc));
            let fields = vec![
                Field::text("url", "Address", ""),
                Field::choice("slide", "Or slide", places, ""),
                Field::text("text", "Text to show", ""),
                Field::note(tr("The text is used when nothing is selected.")),
            ];
            Form::new("link", "Hyperlink", fields, &["OK", "Remove", "Cancel"])
        }
        "shapes" | "changeShape" => {
            if name == "changeShape" {
                chosen(s)?;
            }
            let groups: Vec<String> = SHAPES.iter().map(|g| g.0.to_owned()).collect();
            let fields = vec![Field::choice("group", "Kind", groups, "Basic Shapes"), words("list", names(SHAPES[1].1), Some(0), 11)];
            if name == "shapes" { Form::new("shapes", "Shapes", fields, &OK) } else { Form::new("changeShape", "Change Shape", fields, &OK) }
        }
        _ => return None,
    })
}

/// Today in the ways the Date and Time dialog offers: two dates, the time, and the date with the time.
pub(crate) fn dates() -> Vec<String> {
    let Some(now) = deckcraft_text::datetime::DateTime::now_local() else { return Vec::new() };
    let month = MONTHS.get(now.month.saturating_sub(1) as usize).map_or("", |m| tr(m));
    let short = format!("{:02}/{:02}/{}", now.day, now.month, now.year);
    let time = format!("{:02}:{:02}", now.hour, now.minute);
    vec![short.clone(), time.clone(), format!("{} {month} {}", now.day, now.year), format!("{month} {}", now.year), format!("{short} {time}")]
}

fn text_form(s: &mut Session, name: &str) -> Option<Form> {
    let state = s.execute("format.state", &json!({})).ok()?;
    let on = |key: &str| state[key].as_bool() == Some(true);
    let font = state["font"].as_str().unwrap_or("Arial").to_owned();
    Some(match name {
        "font" => {
            let size = state["size"].as_f64().map(number).unwrap_or_default();
            let color = s.active().and_then(text_color).unwrap_or_default();
            let mut sizes = strings(&SIZES);
            if !size.is_empty() && !sizes.contains(&size) {
                sizes.insert(0, size.clone());
            }
            let fields = vec![
                Field::choice("font", "Font", font_list(s, &font), &font),
                Field::text("size", "Size", size),
                Field::color("color", "Color", "", &color),
                Field::check("bold", "Bold", on("bold")),
                Field::check("italic", "Italic", on("italic")),
                Field::check("underline", "Underline", on("underline")),
                Field::check("strike", "Strikethrough", on("strike")),
                Field::check("super", "Superscript", on("superscript")),
                Field::check("sub", "Subscript", on("subscript")),
            ];
            Form::new("font", "Font", fields, &OK)
        }
        "bullets" => {
            let mut mark = Field::list("char", strings(&BULLETS), Some(0), 6);
            mark.list.sel = Some(0);
            let fields = vec![
                Field::choice("kind", "Marks", strings(&["None", "Bullets", "Numbers"]), if on("numbering") { "Numbers" } else { "Bullets" }),
                mark,
                Field::choice("scheme", "Numbers", names(&NUMBERINGS), NUMBERINGS[0].0),
                Field::text("start", "Start at", "1").half(),
                Field::text("size", "Size (%)", "100").half(),
                Field::color("color", "Color", "Automatic", "Automatic"),
            ];
            Form::new("bullets", "Bullets and Numbering", fields, &OK)
        }
        "paragraph" => {
            let align = state["align"].as_str().unwrap_or("");
            let lines = state["lineSpacing"].as_f64().map(number).unwrap_or_default();
            let fields = vec![
                pick("align", "Alignment", &ALIGNS, align),
                Field::text("lines", "Line spacing", lines).half(),
                Field::note(""),
                Field::text("before", "Before (pt)", "").half(),
                Field::text("after", "After (pt)", "").half(),
                Field::note(tr("Boxes left empty change nothing.")),
            ];
            Form::new("paragraph", "Paragraph", fields, &OK)
        }
        "replaceFont" => {
            let used = s.execute("font.used", &json!({})).ok()?;
            let used: Vec<String> = used.as_array()?.iter().filter_map(Json::as_str).map(str::to_owned).collect();
            let first = used.first().cloned().unwrap_or_default();
            let fields = vec![Field::choice("font", "Replace", used, &first), Field::choice("font2", "With", font_list(s, "Arial"), "Arial")];
            Form::new("replaceFont", "Replace Fonts", fields, &OK)
        }
        "find" => Form::new("find", "Find", vec![Field::text("text", "Find what", ""), matching(), whole()], &["Find Next", "Close"]),
        "replace" => {
            let fields = vec![Field::text("text", "Find what", ""), Field::text("with", "Replace with", ""), matching(), whole()];
            Form::new("replace", "Replace", fields, &["Find Next", "Replace", "Replace All", "Close"])
        }
        _ => return None,
    })
}

fn matching() -> Field {
    Field::check("case", "Match case", false)
}

fn whole() -> Field {
    Field::check("whole", "Whole words only", false)
}

/// The colour of the text at the caret, or of the selected object's.
fn text_color(d: &deckcraft_engine::DocState) -> Option<String> {
    let sel = &d.selection;
    let (id, at) = match &sel.text {
        Some(t) => (t.shape, t.ordered().0.0),
        None => (*sel.shapes.first()?, 0),
    };
    let shape = d.shape(id)?;
    let ctx = Ctx::for_slide(&d.doc, d.current_slide()?)?;
    let para = shape.text.as_ref()?.paragraphs.get(at)?;
    let run = para.runs.first().map(|r| r.props.clone()).unwrap_or_default();
    Some(hex(&json!(resolve::text_color(&ctx, &resolve::run(&ctx, shape, para, &run)).hex())))
}

fn object_form(s: &mut Session, name: &str) -> Option<Form> {
    let d = s.active()?;
    let shape = chosen(s)?;
    let ctx = Ctx::for_slide(&d.doc, d.current_slide()?)?;
    Some(match name {
        "shape" => {
            let (fill, of) = resolve::fill(&ctx, shape);
            let fill = fill.map_or_else(|| "No Fill".into(), |f| paint_text(&ctx, &f, of, "No Fill"));
            let (line, of) = resolve::line(&ctx, shape);
            let color = line.fill.as_ref().map_or_else(|| "No Line".into(), |f| paint_text(&ctx, f, of, "No Line"));
            let dash = match &line.dash {
                Some(deckcraft_model::style::Dash::Preset { name }) => name.as_str(),
                _ => "solid",
            };
            let end = |e: &Option<deckcraft_model::style::LineEnd>| e.as_ref().map_or_else(|| "none".to_owned(), |e| e.kind.clone());
            let body = resolve::body(&ctx, shape);
            let anchor = match body.anchor {
                Some(Anchor::Middle) => "middle",
                Some(Anchor::Bottom) => "bottom",
                _ => "top",
            };
            let fit = match body.autofit {
                Some(AutoFit::Shrink { .. }) => "shrink",
                Some(AutoFit::Shape) => "resize",
                _ => "none",
            };
            let fields = vec![
                Field::color("fill", "Fill color", "No Fill", &fill),
                Field::text("clear", "Transparent (%)", ""),
                Field::color("line", "Line color", "No Line", &color),
                Field::number("weight", "Weight (pt)", line.width.unwrap_or(0.75)),
                pick("dash", "Dashed", &DASHES, dash),
                pick("head", "Begins with", &HEADS, &end(&line.head)),
                pick("tail", "Ends with", &HEADS, &end(&line.tail)),
                pick("anchor", "Text at", &ANCHORS, anchor).tab(1),
                pick("fit", "Fit text", &FITS, fit).tab(1),
                Field::check("wrap", "Wrap text in shape", body.wrap != Some(false)).tab(1),
                Field::note("").tab(1),
                Field::number("left", "Left (cm)", cm(body.inset_l.unwrap_or(7.2))).half().tab(1),
                Field::number("right", "Right (cm)", cm(body.inset_r.unwrap_or(7.2))).half().tab(1),
                Field::number("top", "Top (cm)", cm(body.inset_t.unwrap_or(3.6))).half().tab(1),
                Field::number("bottom", "Bottom (cm)", cm(body.inset_b.unwrap_or(3.6))).half().tab(1),
            ];
            Form::new("shape", "Colors and Lines", fields, &OK).tabbed(&["Colors and Lines", "Text Box"])
        }
        "size" => {
            let x = deckcraft_engine::cmd::xfrm_of(&d.doc, &d.selection, shape);
            let fields = vec![
                Field::number("w", "Width (cm)", cm(x.w)).half(),
                Field::number("h", "Height (cm)", cm(x.h)).half(),
                Field::number("x", "Left (cm)", cm(x.x)).half(),
                Field::number("y", "Top (cm)", cm(x.y)).half(),
                Field::number("rot", "Rotation (°)", x.rot).half(),
                Field::check("ratio", "Keep proportions", false),
            ];
            Form::new("size", "Size and Position", fields, &OK)
        }
        "align" => {
            let fields = vec![words("edge", names(&EDGES), Some(0), 8), Field::check("slide", "Relative to slide", d.selection.shapes.len() < 2)];
            Form::new("align", "Align or Distribute", fields, &OK)
        }
        "pictureFormat" => {
            let ShapeKind::Picture { fill } = &shape.kind else { return None };
            let (a, c) = (&fill.adjust, fill.crop);
            let percent = |v: f64| (v * 100.0).round();
            let fields = vec![
                Field::number("brightness", "Brightness (%)", percent(a.brightness)),
                Field::number("contrast", "Contrast (%)", percent(a.contrast)),
                Field::check("gray", "Grayscale", a.grayscale),
                Field::note(""),
                Field::note(tr("Crop, in per cent of the picture:")),
                Field::number("left", "Left", percent(c[0])).half(),
                Field::number("right", "Right", percent(c[2])).half(),
                Field::number("top", "Top", percent(c[1])).half(),
                Field::number("bottom", "Bottom", percent(c[3])).half(),
            ];
            Form::new("pictureFormat", "Format Picture", fields, &["OK", "Reset", "Cancel"])
        }
        "tableFormat" => {
            let ShapeKind::Table(t) = &shape.kind else { return None };
            let styles: Vec<(String, String)> = deckcraft_model::table::table_styles();
            let now = styles.iter().find(|s| s.0 == t.style).map(|s| s.1.clone()).unwrap_or_default();
            let fields = vec![
                Field::choice("style", "Style", styles.into_iter().map(|s| s.1).collect(), &now),
                Field::check("header", "Header row", t.first_row),
                Field::check("total", "Total row", t.last_row),
                Field::check("bands", "Banded rows", t.band_row),
                Field::check("first", "First column", t.first_col),
                Field::color("fill", "Cell color", "No Fill", ""),
                pick("which", "Borders", &BORDERS, ""),
                Field::color("line", "Border color", "", "#000000"),
                Field::text("weight", "Weight (pt)", "1"),
                Field::choice("anchor", "Text at", names(&ANCHORS), ""),
            ];
            Form::new("tableFormat", "Format Table", fields, &OK)
        }
        "chartType" | "chartData" | "chartOptions" => {
            let ShapeKind::Chart(chart) = &shape.kind else { return None };
            chart_form(chart, name)?
        }
        "animation" => animation_form(d, shape, None),
        "action" => action_form(d, shape),
        _ => return None,
    })
}

fn chart_form(chart: &deckcraft_model::Chart, name: &str) -> Option<Form> {
    let kind = serde_json::to_value(chart.kind).ok()?;
    let kind = kind.as_str().unwrap_or_default();
    Some(match name {
        "chartType" => Form::new("chartType", "Chart Type", vec![words("kind", names(&CHARTS), CHARTS.iter().position(|c| c.1 == kind), 12)], &OK),
        "chartOptions" => {
            let fields = vec![
                Field::text("title", "Title", chart.title.clone().unwrap_or_default()),
                pick("legend", "Legend", &LEGENDS, chart.legend.as_deref().unwrap_or("none")),
                Field::check("labels", "Show values", chart.data_labels),
                Field::check("grid", "Gridlines", chart.gridlines),
            ];
            Form::new("chartOptions", "Chart Options", fields, &OK)
        }
        _ => {
            if chart.series.len() >= SERIES {
                return None;
            }
            let mut fields = vec![Field::note(tr("Put ; between the values. A row is a series: Name: 1; 2; 3"))];
            fields.push(Field::text("categories", "Categories", chart.categories.join("; ")));
            for (i, id) in ROWS.iter().enumerate().take((chart.series.len() + 2).clamp(4, SERIES)) {
                let row = chart.series.get(i).map(series_text).unwrap_or_default();
                fields.push(Field::text(id, "Series", row));
            }
            Form::new("chartData", "Chart Data", fields, &OK)
        }
    })
}

/// A series as its row in the dialog: `Name: 1; 2,5; 3`.
fn series_text(s: &deckcraft_model::chart::Series) -> String {
    let value = |v: &Option<f64>| v.map(|v| v.to_string()).unwrap_or_default();
    format!("{}: {}", s.name.replace(':', " "), s.values.iter().map(value).collect::<Vec<_>>().join("; "))
}

/// A chart series: its name and values.
type Series = (String, Vec<Option<f64>>);

/// The rows of the Chart Data dialog that hold a series: name and values.
pub(crate) fn series(f: &Form) -> Result<Vec<Series>, String> {
    let mut out = Vec::new();
    for row in ROWS.iter().map(|id| f.get(id)).filter(|r| !r.is_empty()) {
        let (name, values) = row.rsplit_once(':').ok_or_else(|| tr("Write a series as Name: 1; 2; 3").to_owned())?;
        let value = |v: &str| match v.trim().replace(',', ".") {
            v if v.is_empty() => Ok(None),
            v => v.parse::<f64>().ok().filter(|v| v.is_finite()).map(Some).ok_or_else(|| fill(tr("{0} is not a number"), &[&v])),
        };
        out.push((name.trim().to_owned(), values.split(';').map(value).collect::<Result<_, _>>()?));
    }
    if out.is_empty() { Err(tr("A chart needs a series").to_owned()) } else { Ok(out) }
}

/// The animation dialog about one line of the slide's order.
pub(crate) fn animation_at(s: &mut Session, index: usize) -> Option<Form> {
    let shape = chosen(s)?;
    Some(animation_form(s.active()?, shape, Some(index)))
}

/// Edit the animation at `at`, or else the first one of the object.
fn animation_form(d: &deckcraft_engine::DocState, shape: &Shape, at: Option<usize>) -> Form {
    let slide = d.current_slide();
    let all = slide.map(|s| s.animations.as_slice()).unwrap_or_default();
    let at = at.filter(|i| *i < all.len()).or_else(|| all.iter().position(|a| a.shape == shape.id));
    let mine = at.and_then(|i| all.get(i));
    let edited = mine.map_or(shape.id, |a| a.shape);
    let name_of_shape = |id| d.shape(id).map(|s| s.name.clone()).unwrap_or_default();
    let named = |a: &deckcraft_model::Animation| {
        let with_way = format!("{}:{}", a.effect, a.option);
        match name_of(&EFFECTS, &with_way) {
            "" => name_of(&EFFECTS, &a.effect),
            name => name,
        }
    };
    let kind = |a: &deckcraft_model::Animation| match named(a) {
        "" => "Effect",
        name => name,
    };
    let items = all.iter().enumerate().map(|(i, a)| format!("{}. {} ({})", i + 1, name_of_shape(a.shape), tr(kind(a))));
    let effect = mine.map_or("No Effect", named);
    let start = mine.and_then(|a| serde_json::to_value(a.start).ok()).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_else(|| "onClick".into());
    let build = mine.is_some_and(|a| a.text_build == deckcraft_model::anim::TextBuild::ByParagraph || a.paragraph.is_some());
    let way = mine.filter(|a| DIRECTED.contains(&a.effect.as_str())).map_or("", |a| a.option.as_str());
    let way = if way.is_empty() { "b" } else { way };
    let pace = mine.map_or_else(String::new, |a| a.duration_ms.to_string());
    let letters = match mine.and_then(deckcraft_model::Animation::steps).map(|s| s.by) {
        Some(TextPiece::Word) => "word",
        Some(TextPiece::Letter) => "letter",
        None => "none",
    };
    let delay = mine.map_or(0.0, |a| f64::from(a.delay_ms) / 1000.0);
    let repeat = mine.map_or(1, |a| a.repeat.max(1)).to_string();
    let fields = vec![
        Field::hidden("index", &at.map_or_else(String::new, |i| i.to_string())),
        Field::hidden("shape", &edited.0.to_string()),
        Field::choice("effect", "Effect", names(&EFFECTS), effect),
        pick("direction", "Direction", &DIRECTIONS, way),
        pick("speed", "Speed", &PACES, &pace),
        pick("start", "Start", &STARTS, &start),
        pick("build", "Text", &BUILDS, if build { "byParagraph" } else { "asOne" }),
        pick("letters", "Letters", &LETTERS, letters),
        Field::number("delay", "Delay (s)", delay).half(),
        pick("repeat", "Repeat", &REPEATS, &repeat).half(),
        Field::check("add", "Add as another effect", false),
        Field::note(tr("Order on this slide:")),
        Field::list("order", items.collect(), at, 3),
    ];
    Form::new("animation", "Custom Animation", fields, &["OK", "Earlier", "Later", "Cancel"])
}

fn action_form(d: &deckcraft_engine::DocState, shape: &Shape) -> Form {
    use deckcraft_model::text::Action;
    let action = shape.click.as_ref().map(|l| &l.action);
    let (kind, slide, url) = match action {
        Some(Action::NextSlide) => ("next", None, ""),
        Some(Action::PreviousSlide) => ("previous", None, ""),
        Some(Action::FirstSlide) => ("first", None, ""),
        Some(Action::LastSlide) => ("last", None, ""),
        Some(Action::LastViewed) => ("lastViewed", None, ""),
        Some(Action::EndShow) => ("endShow", None, ""),
        Some(Action::Slide { slide }) => ("slide", d.doc.slides.iter().position(|s| s.id == *slide), ""),
        Some(Action::Url { url }) => ("url", None, url.as_str()),
        _ => ("none", None, ""),
    };
    let fields = vec![
        pick("action", "On mouse click", &ACTIONS, kind),
        Field::text("slide", "Slide number", slide.map(|i| (i + 1).to_string()).unwrap_or_default()),
        Field::text("url", "Address", url),
    ];
    Form::new("action", "Action Settings", fields, &OK)
}

fn show_form(s: &mut Session, name: &str) -> Option<Form> {
    Some(match name {
        "transition" => {
            let now = s.active()?.current_slide()?.transition.clone().unwrap_or_default();
            let key = format!("{} {}", now.kind, now.option);
            let at =
                TRANSITIONS.iter().position(|t| t.1 == key).or_else(|| TRANSITIONS.iter().position(|t| t.1.split(' ').next() == Some(&now.kind)));
            let speed = if now.kind == "none" {
                "400"
            } else if now.duration_ms <= 300 {
                "250"
            } else if now.duration_ms <= 750 {
                "400"
            } else {
                "500"
            };
            let fields = vec![
                words("kind", names(&TRANSITIONS), at, 9),
                pick("speed", "Speed", &SPEEDS, speed),
                Field::check("click", "On mouse click", now.advance_on_click),
                Field::check("timed", "Automatically", now.advance_after_ms.is_some()),
                Field::text("after", "After (seconds)", now.advance_after_ms.map(|ms| number(f64::from(ms) / 1000.0)).unwrap_or_else(|| "5".into())),
            ];
            Form::new("transition", "Slide Transition", fields, &APPLY)
        }
        "setup" => {
            let show = &s.active()?.doc.show;
            let range = show.range.map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
            let fields = vec![
                Field::check("loop", "Loop until Esc", show.loop_until_esc),
                Field::check("still", "Without animation", show.without_animation),
                Field::check("timings", "Use slide timings", show.use_timings),
                Field::note(""),
                Field::text("from", "From slide", range.0).half(),
                Field::text("to", "To", range.1).half(),
                Field::note(tr("Leave both empty to show all slides.")),
            ];
            Form::new("setup", "Set Up Show", fields, &OK)
        }
        "keys" => {
            const KEYS: [(&str, &str); 14] = [
                ("Ctrl+M", "New slide"),
                ("Tab / Shift+Tab", "Demote or promote a paragraph"),
                ("F5 / Shift+F5", "Slide show from the start or from this slide"),
                ("Page Up / Page Down", "Previous or next slide"),
                ("Ctrl+D", "Duplicate"),
                ("Ctrl+G / Ctrl+Shift+G", "Group or ungroup"),
                ("Ctrl+B, Ctrl+I, Ctrl+U", "Bold, italic, underline"),
                ("Ctrl+L, Ctrl+E, Ctrl+R", "Align left, center, right"),
                ("F6", "Outline, slide, notes, toolbar"),
                ("Shift+F10", "Shortcut menu"),
                ("Alt", "Menu of the underlined letter"),
                ("In a show: arrows, Space", "Next or previous"),
                ("In a show: B or W", "Black or white screen"),
                ("In a show: number, Enter", "Go to a slide"),
            ];
            let fields = KEYS.iter().map(|(keys, what)| Field::note(format!("{}: {}", tr(keys), tr(what)))).collect();
            Form::new("keys", "Keyboard Shortcuts", fields, &["OK"])
        }
        "about" => {
            let lines = [
                format!("{} {}", crate::TITLE, env!("CARGO_PKG_VERSION")),
                tr("Presentations on the Raspberry Pi 1, with the DeckCraft engine.").to_owned(),
                tr("Animations appear at once and transitions are kept short,").to_owned(),
                tr("to go easy on the processor. Files keep their own settings.").to_owned(),
                tr("Sound and video are not played.").to_owned(),
            ];
            Form::new("about", "About Ruztpi DeckCraft", lines.into_iter().map(Field::note).collect(), &["OK"])
        }
        _ => return None,
    })
}

/// The next word the spelling check does not know, from `ignored` on.
pub(crate) fn spelling(s: &mut Session, ignored: &[String]) -> Option<(Form, Json)> {
    let found = s.execute("review.spelling", &json!({"ignore": ignored})).ok()?;
    // Notes have no command to change one word in, so they are left to the desktop version.
    let hit = found.as_array()?.iter().find(|w| w["shape"].is_u64() && w["repeated"] != true)?.clone();
    let word = hit["word"].as_str()?.to_owned();
    let ideas: Vec<String> = hit["suggestions"].as_array().into_iter().flatten().filter_map(Json::as_str).map(str::to_owned).collect();
    let fields = vec![
        Field::note(fill(tr("Not in the dictionary: {0}"), &[&word])),
        Field::hidden("from", &word),
        Field::text("word", "Change to", ideas.first().unwrap_or(&word).clone()),
        Field::list("list", ideas, None, 5),
    ];
    Some((Form::new("spelling", "Spelling", fields, &["Change", "Ignore", "Add", "Close"]), hit))
}

/// Which slides of another file to take.
pub(crate) fn reuse(titles: Vec<String>) -> Form {
    let fields = vec![Field::list("list", titles, Some(0), 11), Field::check("keep", "Keep its design", false)];
    Form::new("reuse", "Slides from File", fields, &["Insert", "Insert All", "Close"])
}

#[cfg(test)]
mod tests {
    use super::{ACTIONS, EFFECTS, FITS, TRANSITIONS, build, names, reuse, spelling};
    use crate::answers::submit;
    use crate::app::execute;
    use crate::canvas::Canvas;
    use crate::form::Form;
    use deckcraft_engine::Session;
    use serde_json::json;

    const DIALOGS: [&str; 23] = [
        "newSlide",
        "layout",
        "pageSetup",
        "scheme",
        "background",
        "design",
        "headerFooter",
        "properties",
        "goto",
        "print",
        "dateTime",
        "symbol",
        "decorText",
        "chart",
        "table",
        "diagram",
        "link",
        "shapes",
        "find",
        "replace",
        "setup",
        "keys",
        "about",
    ];
    /// Dialogs about the selected object or its text, or the slide's show.
    const OBJECT: [&str; 13] = [
        "font",
        "bullets",
        "paragraph",
        "replaceFont",
        "shape",
        "size",
        "align",
        "animation",
        "action",
        "changeShape",
        "transition",
        "tableFormat",
        "chartType",
    ];

    const DOT: [u8; 68] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 11, 73, 68,
        65, 84, 120, 156, 99, 248, 15, 4, 0, 9, 251, 3, 253, 251, 94, 107, 43, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    /// A presentation with an object selected.
    fn session(object: &str) -> Session {
        let mut s = Session::new();
        s.execute("file.new", &json!({"size": [720, 540]})).expect("a presentation");
        s.execute("slide.new", &json!({})).expect("a slide");
        let (id, params) = match object {
            "table" => ("insert.table", json!({"rows": 2, "cols": 3})),
            "chart" => ("insert.chart", json!({"kind": "column"})),
            // One white dot.
            "picture" => ("insert.picture", json!({"data": crate::tools::base64(&DOT)})),
            _ => ("shape.insert", json!({"preset": "rect", "rect": [10, 10, 200, 100]})),
        };
        s.execute(id, &params).expect("an object");
        if object == "layout" {
            s.execute("view.slideMaster", &json!({})).expect("the master");
            s.execute("master.insertLayout", &json!({})).expect("a layout");
        }
        if object == "shape" {
            s.type_text("Isi").expect("text");
            s.execute("text.exit", &json!({})).expect("done");
        }
        s
    }

    fn needed(name: &str) -> &'static str {
        match name {
            "tableFormat" => "table",
            "pictureStyle" => "picture",
            "placeholder" => "layout",
            _ if name.starts_with("chart") => "chart",
            _ => "shape",
        }
    }

    fn form(s: &mut Session, name: &str) -> Form {
        build(s, name).unwrap_or_else(|| panic!("no dialog {name}"))
    }

    fn set(f: &mut Form, id: &str, value: &str) {
        f.field(id).unwrap_or_else(|| panic!("no field {id}")).put(value);
    }

    #[test]
    fn dialogs_open_and_their_answers_are_commands_the_engine_takes() {
        // What to fill in first, for dialogs that have nothing to do as they open.
        let filled = |name: &str| match name {
            "link" => vec![("url", "https://example.com/")],
            "decorText" => vec![("text", "Maju bersama")],
            "comment" => vec![("text", "Periksa angka")],
            "customShows" => vec![("name", "Singkat"), ("slides", "1")],
            _ => vec![],
        };
        let handled = ["design", "print", "shapes", "find", "replace", "keys", "about"];
        let all = DIALOGS.iter().chain(&OBJECT).chain(&crate::tools::DIALOGS).chain(&["chartData", "chartOptions"]).copied();
        let mut wrong = Vec::new();
        for name in all.filter(|n| !handled.contains(n)) {
            let mut s = session(needed(name));
            if name == "symbol" {
                s.type_text("Hak cipta ").expect("text");
            }
            let mut f = form(&mut s, name);
            filled(name).into_iter().for_each(|(id, v)| set(&mut f, id, v));
            match submit(&s, &f, 0) {
                Ok(steps) => {
                    if let Err(e) = execute(&mut s, &steps) {
                        wrong.push(format!("{name}: {e} {steps:?}"));
                    }
                }
                Err(e) => wrong.push(format!("{name}: {e}")),
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Set one list to each of its values and apply the dialog.
    fn every(name: &str, id: &str, values: Vec<String>) {
        for value in values {
            let mut s = session(needed(name));
            let mut f = form(&mut s, name);
            set(&mut f, id, &value);
            let steps = submit(&s, &f, 0).unwrap_or_else(|e| panic!("{name} {value}: {e}"));
            execute(&mut s, &steps).unwrap_or_else(|e| panic!("{name} {value}: {e} {steps:?}"));
            let again = form(&mut s, name);
            assert_eq!(again.get(id), value, "{name} shows what was set");
        }
    }

    #[test]
    fn what_a_dialog_sets_is_what_it_shows_next() {
        every("transition", "kind", names(&TRANSITIONS));
        every("animation", "effect", names(&EFFECTS));
        every("shape", "fit", names(&FITS));
        every("action", "action", names(&ACTIONS).into_iter().filter(|a| !a.ends_with("...")).collect());
    }

    #[test]
    fn an_object_takes_several_effects_and_each_is_edited_alone() {
        let mut s = session("shape");
        let apply = |s: &mut Session, f: &Form| {
            let steps = submit(s, f, 0).expect("an answer");
            execute(s, &steps).expect("done");
        };
        let effects = |s: &Session| s.active().and_then(|d| d.current_slide()).expect("a slide").animations.clone();
        let mut f = form(&mut s, "animation");
        set(&mut f, "effect", "Fade In");
        apply(&mut s, &f);
        let mut f = form(&mut s, "animation");
        set(&mut f, "add", "true");
        set(&mut f, "delay", "2");
        apply(&mut s, &f);
        assert_eq!(effects(&s).len(), 2);
        let before = effects(&s);
        let mut f = super::animation_at(&mut s, 0).expect("the first");
        set(&mut f, "effect", "Appear");
        set(&mut f, "repeat", "Twice");
        apply(&mut s, &f);
        let after = effects(&s);
        assert_eq!((after.len(), after[1].delay_ms), (2, before[1].delay_ms), "the other effect is left alone");
        assert!(after[0].effect != before[0].effect && after[0].repeat > before[0].repeat);
        let mut f = super::animation_at(&mut s, 1).expect("the second");
        set(&mut f, "effect", "No Effect");
        apply(&mut s, &f);
        assert_eq!(effects(&s).len(), 1);
    }

    #[test]
    fn a_chart_or_table_goes_where_the_layout_has_room() {
        for name in ["chart", "table"] {
            for layout in ["Title and Content", "Title Only"] {
                let mut s = Session::new();
                s.execute("file.new", &json!({"size": [720, 540]})).expect("a presentation");
                s.execute("slide.new", &json!({"layout": layout})).expect("a slide");
                let f = form(&mut s, name);
                let steps = submit(&s, &f, 0).expect(name);
                execute(&mut s, &steps).expect(name);
                let shapes = &s.active().and_then(|d| d.current_slide()).expect("a slide").shapes;
                assert_eq!(shapes.len(), 2, "{name} on {layout} leaves no empty box");
                let d = s.active().expect("open");
                let place = |i: usize| deckcraft_engine::cmd::xfrm_of(&d.doc, &d.selection, &shapes[i]);
                assert!(place(1).y >= place(0).y + place(0).h, "{name} is under the title of {layout}");
                assert!(place(1).y + place(1).h <= 540.0, "{name} is on the slide");
            }
        }
    }

    #[test]
    fn indonesian_dialogs_are_whole_and_fit() {
        let words = crate::lang::tests::indonesian();
        let canvas = Canvas::new(1, 1);
        let mut forms: Vec<Form> = Vec::new();
        for name in DIALOGS.iter().chain(&OBJECT).chain(&crate::tools::DIALOGS).chain(&["chartData", "chartOptions"]) {
            forms.push(form(&mut session(needed(name)), name));
        }
        forms.push(reuse(Vec::new()));
        let mut s = session("shape");
        s.execute("review.spelling", &json!({})).ok();
        forms.extend(spelling(&mut s, &[]).map(|f| f.0));
        let mut wrong = Vec::new();
        for form in &forms {
            for (text, room) in form.words() {
                match words.get(text) {
                    None => wrong.push(format!("{}: not translated: {text}", form.name)),
                    Some(shown) if canvas.width(shown, false) > room => {
                        wrong.push(format!("{}: {shown} needs {} of {room}", form.name, canvas.width(shown, false)))
                    }
                    _ => {}
                }
            }
        }
        wrong.sort();
        wrong.dedup();
        // The smallest screen of a Pi.
        let screen = crate::canvas::R::new(0, 0, 800, 480);
        for form in &mut forms {
            form.place(screen);
            if form.r.h > screen.h {
                wrong.push(format!("{}: {} high", form.name, form.r.h));
            }
        }
        wrong.sort();
        wrong.dedup();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
