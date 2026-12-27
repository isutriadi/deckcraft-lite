//! Menus and toolbars as data. An action is an engine command with JSON parameters, or `ui:` and a window action.
use crate::icons::{self, Icon};

pub(crate) struct Item {
    pub label: &'static str,
    pub keys: &'static str,
    pub act: &'static str,
}

const fn item(label: &'static str, keys: &'static str, act: &'static str) -> Item {
    Item { label, keys, act }
}

/// A line between groups.
const LINE: Item = item("", "", "");

pub(crate) struct Menu {
    pub title: &'static str,
    pub items: &'static [Item],
}

pub(crate) const MENUS: [Menu; 9] = [
    Menu {
        title: "&File",
        items: &[
            item("&New", "Ctrl+N", "ui:new"),
            item("&Open...", "Ctrl+O", "ui:open"),
            item("&Close", "Ctrl+W", "ui:close"),
            LINE,
            item("&Save", "Ctrl+S", "ui:save"),
            item("Save &As...", "F12", "ui:saveAs"),
            item("Save as Te&mplate...", "", "ui:template"),
            item("&Export PDF...", "", "ui:pdf"),
            item("Export Out&line...", "", "ui:outlineOut"),
            item("Export Slide as P&icture...", "", "ui:png"),
            LINE,
            item("Page Set&up...", "", "ui:pageSetup"),
            item("&Print...", "Ctrl+P", "ui:print"),
            LINE,
            item("Proper&ties...", "", "ui:properties"),
            LINE,
            item("E&xit", "Alt+F4", "ui:exit"),
        ],
    },
    Menu {
        title: "&Edit",
        items: &[
            item("&Undo", "Ctrl+Z", "edit.undo"),
            item("&Redo", "Ctrl+Y", "edit.redo"),
            LINE,
            item("Cu&t", "Ctrl+X", "ui:cut"),
            item("&Copy", "Ctrl+C", "ui:copy"),
            item("&Paste", "Ctrl+V", "ui:paste"),
            item("Dupl&icate", "Ctrl+D", "edit.duplicate"),
            item("Cle&ar", "Del", "edit.delete"),
            item("Select A&ll", "Ctrl+A", "edit.selectAll"),
            LINE,
            item("&Duplicate Slide", "", "slide.duplicate"),
            item("Delete &Slide", "", "slide.delete"),
            LINE,
            item("&Find...", "Ctrl+F", "ui:find"),
            item("R&eplace...", "Ctrl+H", "ui:replace"),
            item("&Go To Slide...", "", "ui:goto"),
        ],
    },
    Menu {
        title: "&View",
        items: &[
            item("&Normal", "", "ui:normal"),
            item("Sli&de Sorter", "", "ui:sorter"),
            item("Slide Sho&w", "F5", "show.fromStart"),
            item("Slide &Master", "", "ui:master"),
            LINE,
            item("&Outline and Slides", "", "ui:pane"),
            item("No&tes", "", "ui:notes"),
            LINE,
            item("&Header and Footer...", "", "ui:headerFooter"),
            item("&Guides...", "", "ui:guides"),
            item("Comment&s...", "", "ui:comments"),
            item("&Zoom...", "", "ui:zoom"),
        ],
    },
    Menu {
        title: "&Insert",
        items: &[
            item("&New Slide...", "Ctrl+M", "ui:newSlide"),
            item("Slides from &File...", "", "ui:reuse"),
            item("Slides from &Outline...", "", "ui:outlineIn"),
            item("Comm&ent...", "", "ui:comment"),
            LINE,
            item("Slide N&umber", "", "insert.slideNumber"),
            item("Date and Ti&me...", "", "ui:dateTime"),
            item("&Symbol...", "", "ui:symbol"),
            LINE,
            item("&Picture...", "", "ui:picture"),
            item("Te&xt Box", "", "ui:textBox"),
            item("&Decorative Text...", "", "ui:decorText"),
            item("C&hart...", "", "ui:chart"),
            item("Ta&ble...", "", "ui:table"),
            item("Dia&gram...", "", "ui:diagram"),
            item("Hyperl&ink...", "Ctrl+K", "ui:link"),
            item("I&con...", "", "ui:icons"),
            item("Photo A&lbum from Folder...", "", "ui:album"),
            item("Master La&yout", "", "master.insertLayout"),
            item("Placeholde&r...", "", "ui:placeholder"),
        ],
    },
    Menu {
        title: "F&ormat",
        items: &[
            item("&Font...", "", "ui:font"),
            item("&Bullets and Numbering...", "", "ui:bullets"),
            item("&Paragraph...", "", "ui:paragraph"),
            item("R&eplace Fonts...", "", "ui:replaceFont"),
            LINE,
            item("Slide &Layout...", "", "ui:layout"),
            item("Slide &Color Scheme...", "", "ui:scheme"),
            item("Bac&kground...", "", "ui:background"),
            item("&Apply Design...", "", "ui:design"),
            item("Background P&icture...", "", "ui:backgroundPicture"),
            item("Backgr&ound Pattern...", "", "ui:pattern"),
            item("T&heme Fonts and Effects...", "", "ui:themeFonts"),
            item("&Reset Slide", "", "slide.reset"),
            LINE,
            item("Colors and Li&nes...", "", "ui:shape"),
            item("&Size and Position...", "", "ui:size"),
            item("&Table...", "", "ui:tableFormat"),
            item("Pict&ure...", "", "ui:pictureFormat"),
            item("Picture St&yles...", "", "ui:pictureStyle"),
            item("Chan&ge Case...", "", "ui:case"),
            item("Diagra&m Layout...", "", "ui:diagramChange"),
        ],
    },
    Menu {
        title: "&Tools",
        items: &[
            item("&Spelling...", "F7", "ui:spelling"),
            item("&AutoCorrect Options...", "", "ui:autocorrect"),
            item("&Compress Pictures", "", r#"picture.compress {"ppi":96,"all":true}"#),
            item("&Lock Shape", "", "shape.lock"),
        ],
    },
    Menu {
        title: "Sli&de Show",
        items: &[
            item("&View Show", "F5", "show.fromStart"),
            item("From &Current Slide", "Shift+F5", "show.fromCurrent"),
            item("Set &Up Show...", "", "ui:setup"),
            item("Custo&m Shows...", "", "ui:customShows"),
            LINE,
            item("Slide &Transition...", "", "ui:transition"),
            item("Custom &Animation...", "", "ui:animation"),
            item("Action &Settings...", "", "ui:action"),
            LINE,
            item("&Hide Slide", "", "slide.hide"),
        ],
    },
    // Filled with the open documents when shown.
    Menu { title: "&Window", items: &[] },
    Menu { title: "&Help", items: &[item("&Keyboard Shortcuts...", "F1", "ui:keys"), item("&About Ruztpi DeckCraft...", "", "ui:about")] },
];

/// The Draw button's menu.
pub(crate) const DRAW: &[Item] = &[
    item("&Group", "Ctrl+G", "arrange.group"),
    item("&Ungroup", "Ctrl+Shift+G", "arrange.ungroup"),
    LINE,
    item("Bring to &Front", "", "arrange.bringToFront"),
    item("Send to &Back", "", "arrange.sendToBack"),
    item("Bring For&ward", "", "arrange.bringForward"),
    item("Send Bac&kward", "", "arrange.sendBackward"),
    LINE,
    item("&Align or Distribute...", "", "ui:align"),
    item("Rotate &Left", "", "arrange.rotateLeft"),
    item("Rotate &Right", "", "arrange.rotateRight"),
    item("Flip &Horizontal", "", "arrange.flipHorizontal"),
    item("Flip &Vertical", "", "arrange.flipVertical"),
    LINE,
    item("&Change Shape...", "", "ui:changeShape"),
    item("Co&nnect Shapes", "", "ui:connect"),
    item("&Edit Points", "", "shape.editPoints"),
];

/// Shown by the right mouse button and Shift+F10 on a slide.
pub(crate) const CONTEXT: &[Item] = &[
    item("Cu&t", "Ctrl+X", "ui:cut"),
    item("&Copy", "Ctrl+C", "ui:copy"),
    item("&Paste", "Ctrl+V", "ui:paste"),
    LINE,
    item("Slide &Layout...", "", "ui:layout"),
    item("Slide Color Sche&me...", "", "ui:scheme"),
    item("Bac&kground...", "", "ui:background"),
    item("&Apply Design...", "", "ui:design"),
    item("Slide T&ransition...", "", "ui:transition"),
];

/// On selected objects.
pub(crate) const OBJECT: &[Item] = &[
    item("Cu&t", "Ctrl+X", "ui:cut"),
    item("&Copy", "Ctrl+C", "ui:copy"),
    item("&Paste", "Ctrl+V", "ui:paste"),
    LINE,
    item("Edit Te&xt", "Enter", "text.edit"),
    item("&Group", "Ctrl+G", "arrange.group"),
    item("&Ungroup", "Ctrl+Shift+G", "arrange.ungroup"),
    item("Bring to &Front", "", "arrange.bringToFront"),
    item("Send to &Back", "", "arrange.sendToBack"),
    LINE,
    item("Custom &Animation...", "", "ui:animation"),
    item("Action &Settings...", "", "ui:action"),
    item("Colors and Li&nes...", "", "ui:shape"),
    item("Si&ze and Position...", "", "ui:size"),
];

/// While text is edited.
pub(crate) const TEXT: &[Item] = &[
    item("Cu&t", "Ctrl+X", "ui:cut"),
    item("&Copy", "Ctrl+C", "ui:copy"),
    item("&Paste", "Ctrl+V", "ui:paste"),
    LINE,
    item("&Font...", "", "ui:font"),
    item("&Bullets and Numbering...", "", "ui:bullets"),
    item("Paragrap&h...", "", "ui:paragraph"),
    LINE,
    item("Pro&mote", "Shift+Tab", "format.outdent"),
    item("&Demote", "Tab", "format.indent"),
    LINE,
    item("Hyperl&ink...", "Ctrl+K", "ui:link"),
];

/// In a table.
pub(crate) const TABLE: &[Item] = &[
    item("Insert Row &Above", "", "table.insertRowAbove"),
    item("Insert Row &Below", "", "table.insertRowBelow"),
    item("Insert Column to the &Left", "", "table.insertColumnLeft"),
    item("Insert Column to the &Right", "", "table.insertColumnRight"),
    LINE,
    item("Delete Ro&ws", "", "table.deleteRow"),
    item("Delete &Columns", "", "table.deleteColumn"),
    LINE,
    item("&Merge Cells", "", "ui:merge"),
    item("&Split Cell", "", "table.split"),
    LINE,
    item("&Table...", "", "ui:tableFormat"),
    item("&Font...", "", "ui:font"),
];

/// On a chart.
pub(crate) const CHART: &[Item] = &[
    item("Chart T&ype...", "", "ui:chartType"),
    item("Chart &Data...", "", "ui:chartData"),
    item("Chart &Options...", "", "ui:chartOptions"),
    LINE,
    item("Cu&t", "Ctrl+X", "ui:cut"),
    item("&Copy", "Ctrl+C", "ui:copy"),
    item("Custom &Animation...", "", "ui:animation"),
    item("Si&ze and Position...", "", "ui:size"),
];

/// On slides of the sorter, the slides pane and the outline.
pub(crate) const SLIDES: &[Item] = &[
    item("Cu&t", "Ctrl+X", "ui:cut"),
    item("&Copy", "Ctrl+C", "ui:copy"),
    item("&Paste", "Ctrl+V", "ui:paste"),
    LINE,
    item("&New Slide...", "Ctrl+M", "ui:newSlide"),
    item("&Duplicate Slide", "", "slide.duplicate"),
    item("Delete &Slide", "", "slide.delete"),
    LINE,
    item("Slide &Layout...", "", "ui:layout"),
    item("Slide T&ransition...", "", "ui:transition"),
    item("&Hide Slide", "", "slide.hide"),
];

pub(crate) enum Tool {
    Button {
        icon: &'static Icon,
        mirror: bool,
        tip: &'static str,
        act: &'static str,
    },
    /// A button with a word on it that opens a menu or list.
    Word {
        label: &'static str,
        act: &'static str,
    },
    /// A drop-down list: `ui:` action and width.
    Combo {
        tip: &'static str,
        act: &'static str,
        w: i32,
    },
    Gap,
}

const fn tool(icon: &'static Icon, tip: &'static str, act: &'static str) -> Tool {
    Tool::Button { icon, mirror: false, tip, act }
}

const fn flipped(icon: &'static Icon, tip: &'static str, act: &'static str) -> Tool {
    Tool::Button { icon, mirror: true, tip, act }
}

const fn combo(tip: &'static str, act: &'static str, w: i32) -> Tool {
    Tool::Combo { tip, act, w }
}

/// The standard and formatting toolbars at the top, and the drawing toolbar at the bottom.
pub(crate) const BARS: [&[Tool]; 3] = [
    &[
        tool(&icons::NEW, "New (Ctrl+N)", "ui:new"),
        tool(&icons::OPEN, "Open (Ctrl+O)", "ui:open"),
        tool(&icons::SAVE, "Save (Ctrl+S)", "ui:save"),
        Tool::Gap,
        tool(&icons::PRINT, "Print (Ctrl+P)", "ui:print"),
        tool(&icons::SPELL, "Check spelling (F7)", "ui:spelling"),
        Tool::Gap,
        tool(&icons::CUT, "Cut (Ctrl+X)", "ui:cut"),
        tool(&icons::COPY, "Copy (Ctrl+C)", "ui:copy"),
        tool(&icons::PASTE, "Paste (Ctrl+V)", "ui:paste"),
        tool(&icons::BRUSH, "Copy formatting to the next text or object you click", "ui:painter"),
        Tool::Gap,
        tool(&icons::UNDO, "Undo (Ctrl+Z)", "edit.undo"),
        flipped(&icons::UNDO, "Redo (Ctrl+Y)", "edit.redo"),
        Tool::Gap,
        tool(&icons::LINK, "Hyperlink (Ctrl+K)", "ui:link"),
        tool(&icons::TABLE, "Insert table", "ui:table"),
        tool(&icons::CHART, "Insert chart", "ui:chart"),
        tool(&icons::FIND, "Find (Ctrl+F)", "ui:find"),
        Tool::Gap,
        tool(&icons::NEW_SLIDE, "New slide (Ctrl+M)", "ui:newSlide"),
        tool(&icons::SHOW, "Slide show from this slide (Shift+F5)", "show.fromCurrent"),
        combo("Zoom", "ui:zoomList", 72),
    ],
    &[
        combo("Font", "ui:fontList", 142),
        combo("Font size", "ui:sizeList", 48),
        Tool::Gap,
        tool(&icons::BOLD, "Bold (Ctrl+B)", "format.bold"),
        tool(&icons::ITALIC, "Italic (Ctrl+I)", "format.italic"),
        tool(&icons::UNDERLINE, "Underline (Ctrl+U)", "format.underline"),
        Tool::Gap,
        tool(&icons::LEFT, "Align left (Ctrl+L)", "format.alignLeft"),
        tool(&icons::CENTER, "Center (Ctrl+E)", "format.alignCenter"),
        flipped(&icons::LEFT, "Align right (Ctrl+R)", "format.alignRight"),
        Tool::Gap,
        tool(&icons::NUMBERS, "Numbering", "format.numbering"),
        tool(&icons::BULLETS, "Bullets", "format.bullets"),
        Tool::Gap,
        tool(&icons::GROW, "Increase font size", "format.grow"),
        tool(&icons::SHRINK, "Decrease font size", "format.shrink"),
        Tool::Gap,
        flipped(&icons::INDENT, "Promote (Shift+Tab)", "format.outdent"),
        tool(&icons::INDENT, "Demote (Tab)", "format.indent"),
        Tool::Gap,
        Tool::Word { label: "Design", act: "ui:design" },
        Tool::Word { label: "Layout", act: "ui:layout" },
    ],
    &[
        Tool::Word { label: "Draw", act: "ui:drawMenu" },
        tool(&icons::SELECT, "Select objects", "ui:select"),
        Tool::Gap,
        Tool::Word { label: "Shapes", act: "ui:shapes" },
        tool(&icons::LINE, "Line", "ui:tool line"),
        tool(&icons::ARROW, "Arrow", "ui:tool arrow"),
        tool(&icons::BOX, "Rectangle", "ui:tool rect"),
        tool(&icons::OVAL, "Oval", "ui:tool ellipse"),
        tool(&icons::TEXT_BOX, "Text box", "ui:textBox"),
        tool(&icons::WORD_ART, "Insert decorative text", "ui:decorText"),
        tool(&icons::PICTURE, "Insert picture", "ui:picture"),
        Tool::Gap,
        tool(&icons::FILL, "Fill color", "ui:fillList"),
        tool(&icons::LINE_COLOR, "Line color", "ui:lineList"),
        tool(&icons::COLOR, "Font color", "ui:colorList"),
        Tool::Gap,
        tool(&icons::WEIGHT, "Line style", "ui:weightList"),
        tool(&icons::DASH, "Dash style", "ui:dashList"),
        flipped(&icons::ARROW, "Arrow style", "ui:arrowList"),
        tool(&icons::SHADOW, "Shadow", "ui:shadow"),
        Tool::Gap,
        tool(&icons::FRONT, "Bring to front", "arrange.bringToFront"),
    ],
];

/// The buttons under the outline: normal view, slide sorter, slide show.
pub(crate) const VIEWS: [(&Icon, &str, &str); 3] = [
    (&icons::NORMAL, "Normal view", "ui:normal"),
    (&icons::SORTER, "Slide sorter view", "ui:sorter"),
    (&icons::SHOW, "Slide show from this slide (Shift+F5)", "show.fromCurrent"),
];

/// Command and parameters of an engine action.
pub(crate) fn parse(act: &str) -> (&str, serde_json::Value) {
    let (id, json) = act.split_once(' ').unwrap_or((act, "{}"));
    (id, serde_json::from_str(json).unwrap_or_else(|_| serde_json::json!({})))
}

/// Position of the item whose access key is `key`.
pub(crate) fn access<'a>(mut labels: impl Iterator<Item = &'a str>, key: char) -> Option<usize> {
    labels.position(|l| l.split_once('&').and_then(|(_, rest)| rest.chars().next()).is_some_and(|c| c.eq_ignore_ascii_case(&key)))
}

#[cfg(test)]
mod tests {
    use super::{BARS, CHART, CONTEXT, DRAW, Item, MENUS, OBJECT, SLIDES, TABLE, TEXT, Tool, VIEWS, access, parse};
    use crate::lang::tests::indonesian;

    fn popups() -> impl Iterator<Item = &'static [Item]> {
        MENUS.iter().map(|m| m.items).chain([DRAW, CONTEXT, OBJECT, TEXT, TABLE, CHART, SLIDES])
    }

    fn unique(labels: &[&str]) {
        for (i, label) in labels.iter().enumerate() {
            if let Some(key) = label.split_once('&').and_then(|(_, r)| r.chars().next()) {
                assert_eq!(access(labels.iter().copied(), key), Some(i), "{label}");
            }
        }
    }

    #[test]
    fn indonesian_menus_are_whole_and_their_access_keys_unique() {
        let words = indonesian();
        let word = |text: &str| words.get(text).unwrap_or_else(|| panic!("not translated: {text}")).as_str();
        unique(&MENUS.iter().map(|m| word(m.title)).collect::<Vec<_>>());
        for items in popups() {
            unique(&items.iter().filter(|i| !i.label.is_empty()).map(|i| word(i.label)).collect::<Vec<_>>());
        }
        for tool in BARS.iter().copied().flatten() {
            if let Tool::Button { tip, .. } | Tool::Combo { tip, .. } | Tool::Word { label: tip, .. } = tool {
                word(tip);
            }
        }
        VIEWS.iter().for_each(|v| assert!(!word(v.1).is_empty()));
    }

    #[test]
    fn every_command_exists_and_access_keys_are_unique() {
        let known = |act: &str| {
            if !act.is_empty() && !act.starts_with("ui:") {
                assert!(deckcraft_engine::find_command(parse(act).0).is_some(), "{act}");
            }
        };
        unique(&MENUS.iter().map(|m| m.title).collect::<Vec<_>>());
        for items in popups() {
            unique(&items.iter().map(|i| i.label).collect::<Vec<_>>());
            items.iter().for_each(|i| known(i.act));
        }
        for tool in BARS.iter().copied().flatten() {
            if let Tool::Button { act, .. } = tool {
                known(act);
            }
        }
    }
}
