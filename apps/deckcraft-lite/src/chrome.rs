//! Everything around the slide: menus, toolbars, the panes' frames, scroll bars and the status bar.
use deckcraft_engine::{Target, find_command, page_size};
use deckcraft_model::ShapeKind;
use serde_json::json;

use crate::app::{App, Drag, Focus, Place};
use crate::canvas::{Canvas, DARK, FACE, INK, LIGHT, R, SELECT, SHADE};
use crate::colors::{Picked, Picker};
use crate::dialogs::{self, DASHES, ENDS, SIZES, WEIGHTS, ZOOMS, chosen, value_of};
use crate::form::{self, List};
use crate::lang::{fill, tr};
use crate::menu::{self, BARS, Item, MENUS, Tool, VIEWS};
use crate::panes::{self, Tiles};
use crate::view::DESK;
use crate::{Result, TITLE};

const MENU_H: i32 = 22;
const BAR_H: i32 = 26;
const STATUS_H: i32 = 22;
const SCROLL: i32 = 16;
const ITEM_H: i32 = 20;
const LINE_ITEM_H: i32 = 8;
/// The pane beside the slide, with its tabs above and the view buttons below.
const PANE_W: i32 = 186;
const TAB_H: i32 = 21;
const VIEWS_H: i32 = 23;
const NOTES_H: i32 = 68;
/// Between two panes.
const SPLIT: i32 = 4;
/// Widths of the status bar's boxes: slide, message, design, language of the proofing.
const CELLS: [i32; 3] = [130, 0, 170];
/// Height of the strips compared to find which part of the window really changed.
const BAND: i32 = 8;

pub(crate) struct Entry {
    label: String,
    keys: &'static str,
    act: String,
    gray: bool,
    ticked: bool,
}

pub(crate) enum Popup {
    Menu { index: Option<usize>, entries: Vec<Entry>, sel: Option<usize>, r: R },
    List { act: &'static str, list: List },
    Colors { act: &'static str, picker: Picker },
}

impl Popup {
    pub fn area(&self) -> R {
        match self {
            Self::Menu { r, .. } => *r,
            Self::List { list, .. } => list.r,
            Self::Colors { picker, .. } => picker.r,
        }
    }
}

/// How a toolbar control looks now.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Face {
    text: String,
    down: bool,
    gray: bool,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Status {
    cells: [String; 3],
    thumbs: Vec<(Place, R)>,
}

/// Where the parts of the window are.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Frame {
    /// Between the toolbars, without the status bar.
    pub body: R,
    pub tabs: R,
    /// The outline or the slides, or everything in the sorter, without its scroll bar.
    pub pane: R,
    pub views: R,
    pub slide: R,
    pub notes: R,
    /// The slide is larger than its area and can be scrolled across.
    across: bool,
}

/// What a scroll bar scrolls: all of it, how much shows, and where.
struct Span {
    bar: R,
    all: i32,
    page: i32,
    at: i32,
    line: i32,
}

fn entry_h(e: &Entry) -> i32 {
    if e.label.is_empty() { LINE_ITEM_H } else { ITEM_H }
}

fn step(entries: &[Entry], from: Option<usize>, back: bool) -> Option<usize> {
    let n = entries.len();
    let start = from.unwrap_or(if back { 0 } else { n.checked_sub(1)? });
    (1..=n).map(|k| if back { (start + n - k) % n } else { (start + k) % n }).find(|i| !entries[*i].label.is_empty())
}

impl App {
    fn top(&self) -> i32 {
        MENU_H + 2 * BAR_H
    }

    pub(crate) fn status_rect(&self) -> R {
        R::new(0, self.c.h - STATUS_H, self.c.w, STATUS_H)
    }

    /// Lay the window out for the view, the panes that show and the window's size.
    pub(crate) fn lay_out(&mut self) {
        let top = self.top();
        let body = R::new(0, top, self.c.w, (self.c.h - STATUS_H - BAR_H - top).max(40));
        let mut f = Frame { body, ..Frame::default() };
        let views = |w: i32| R::new(0, body.bottom() - VIEWS_H, w, VIEWS_H);
        if self.sorter {
            f.views = views(body.w);
            f.pane = R::new(0, body.y, body.w - SCROLL, body.h - VIEWS_H);
            self.frame = f;
            return;
        }
        let mut x = 0;
        if self.with_pane {
            f.tabs = R::new(0, body.y, PANE_W, TAB_H);
            f.pane = R::new(0, body.y + TAB_H, PANE_W - SCROLL, body.h - TAB_H - VIEWS_H);
            f.views = views(PANE_W);
            x = PANE_W + SPLIT;
        }
        let mut bottom = body.bottom();
        if self.with_notes && self.on_slides() {
            f.notes = R::new(x, bottom - NOTES_H, body.w - x - SCROLL, NOTES_H);
            bottom -= NOTES_H + SPLIT;
        }
        f.slide = R::new(x, body.y, body.w - x - SCROLL, bottom - body.y);
        let size = self.s.active().map(page_size).unwrap_or_default();
        self.view.fit(f.slide, size);
        f.across = self.view.slack(false).0 > 0;
        if f.across {
            f.slide.h -= SCROLL;
            self.view.fit(f.slide, size);
        }
        self.frame = f;
    }

    /// Slides are edited, not their master.
    pub(crate) fn on_slides(&self) -> bool {
        self.s.active().is_none_or(|d| d.selection.target == Target::Slides)
    }

    /// One box of the status bar. The message takes the width the others leave.
    fn cell_rect(&self, index: usize) -> R {
        let bar = self.status_rect();
        let rest = bar.w - 2 - CELLS.iter().map(|w| w + 2).sum::<i32>();
        let width = |w: i32| if w == 0 { rest.max(0) } else { w };
        let x = 2 + CELLS[..index].iter().map(|w| width(*w) + 2).sum::<i32>();
        R::new(x, bar.y + 2, width(CELLS[index]), STATUS_H - 4)
    }

    fn tool_width(&self, tool: &Tool) -> i32 {
        match tool {
            Tool::Button { .. } => 24,
            Tool::Combo { w, .. } => w + 4,
            Tool::Word { label, .. } => self.c.width(tr(label), false) + 26,
            Tool::Gap => 8,
        }
    }

    fn bar_y(&self, bar: usize) -> i32 {
        if bar < 2 { MENU_H + bar as i32 * BAR_H } else { self.c.h - STATUS_H - BAR_H }
    }

    fn tool_rect(&self, bar: usize, index: usize) -> R {
        let x = 4 + BARS[bar][..index].iter().map(|t| self.tool_width(t)).sum::<i32>();
        R::new(x, self.bar_y(bar) + 1, self.tool_width(&BARS[bar][index]), BAR_H - 2)
    }

    fn tools() -> impl Iterator<Item = (usize, usize, &'static Tool)> {
        BARS.iter().enumerate().flat_map(|(b, bar)| bar.iter().enumerate().map(move |(i, t)| (b, i, t)))
    }

    pub(crate) fn tool_at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let bar = (0..BARS.len()).find(|b| (self.bar_y(*b)..self.bar_y(*b) + BAR_H).contains(&y))?;
        (0..BARS[bar].len()).find(|i| !matches!(BARS[bar][*i], Tool::Gap) && self.tool_rect(bar, *i).has(x, y)).map(|i| (bar, i))
    }

    fn find_tool(&self, name: &str) -> Option<((usize, usize), R)> {
        let wanted = |t: &Tool| matches!(t, Tool::Button { act, .. } | Tool::Combo { act, .. } | Tool::Word { act, .. } if act.strip_prefix("ui:") == Some(name));
        Self::tools().find(|(_, _, t)| wanted(t)).map(|(b, i, _)| ((b, i), self.tool_rect(b, i)))
    }

    /// Light up the toolbar control under the pointer or keyboard.
    pub(crate) fn point_at(&mut self, tool: Option<(usize, usize)>) {
        if tool == self.tool {
            return;
        }
        for (b, i) in [self.tool, tool].into_iter().flatten() {
            self.mark(self.tool_rect(b, i));
        }
        self.tool = tool;
        self.status.cells[1] = self.message();
        self.mark(self.cell_rect(1));
    }

    pub(crate) fn bar_key(&mut self, key: u32) -> Result<()> {
        let (b, i) = self.tool.unwrap_or((0, 0));
        let stops: Vec<_> = Self::tools().filter(|t| !matches!(t.2, Tool::Gap)).map(|t| (t.0, t.1)).collect();
        let at = stops.iter().position(|s| *s == (b, i)).unwrap_or(0);
        match key {
            form::LEFT => self.point_at(stops.get((at + stops.len() - 1) % stops.len()).copied()),
            form::RIGHT | form::TAB => self.point_at(stops.get((at + 1) % stops.len()).copied()),
            form::UP => self.point_at(Some((b.saturating_sub(1), 0))),
            form::DOWN => self.point_at(Some(((b + 1).min(BARS.len() - 1), 0))),
            form::ENTER | form::PAD_ENTER | 0x20 => return self.press_tool(b, i),
            _ => {
                self.on_bar = false;
                self.point_at(None);
            }
        }
        Ok(())
    }

    fn press_tool(&mut self, bar: usize, index: usize) -> Result<()> {
        self.on_bar = false;
        match &BARS[bar][index] {
            Tool::Button { act, .. } | Tool::Combo { act, .. } | Tool::Word { act, .. } => self.act(act),
            Tool::Gap => Ok(()),
        }
    }

    // ---- Toolbar lists ----

    pub(crate) fn drop(&mut self, name: &str) {
        let Some((at, tool)) = self.find_tool(name) else { return };
        let names = |table: &dialogs::Table| table.iter().map(|t| t.0.to_owned()).collect::<Vec<_>>();
        let strings = |items: &[&str]| items.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>();
        if let "fillList" | "lineList" | "colorList" = name {
            return self.drop_colors(name, at, tool);
        }
        let now = self.faces.get(at.0).and_then(|f| f.get(at.1)).map(|f| f.text.clone()).unwrap_or_default();
        let (act, items) = match name {
            "zoomList" => ("zoom", strings(&ZOOMS)),
            "fontList" => ("font", dialogs::font_list(&mut self.s, &now)),
            "sizeList" => ("size", strings(&SIZES)),
            "weightList" => ("weight", WEIGHTS.iter().map(|w| format!("{w} pt")).collect()),
            "dashList" => ("dash", names(&DASHES)),
            _ => ("ends", names(&ENDS)),
        };
        let sel = items.iter().position(|i| *i == now);
        let below = R { w: tool.w.max(110), ..tool };
        let below = R { x: below.x.min(self.c.w - below.w).max(0), ..below };
        let list = List::drop(items, matches!(act, "zoom" | "dash" | "ends"), sel, below, self.c.bounds());
        self.mark(list.r);
        self.tool = Some(at);
        self.popup = Some(Popup::List { act, list });
    }

    fn drop_colors(&mut self, name: &str, at: (usize, usize), tool: R) {
        let (act, none) = match name {
            "fillList" => ("fill", "No Fill"),
            "lineList" => ("line", "No Line"),
            _ => ("color", ""),
        };
        let picker = Picker::new(none, "", tool, self.c.bounds());
        self.mark(picker.r);
        self.tool = Some(at);
        self.popup = Some(Popup::Colors { act, picker });
    }

    /// Go on after the palette of a toolbar button was used. `before` is where it was.
    fn color_picked(&mut self, act: &str, picked: Picked, before: R) -> Result<()> {
        match picked {
            Picked::Color(color) => self.choose(act, &color),
            Picked::Cancel => {
                self.close_popup();
                self.on_bar = false;
                Ok(())
            }
            Picked::Nothing => {
                let now = self.popup.as_ref().map_or(before, Popup::area);
                self.mark(before.join(now));
                Ok(())
            }
        }
    }

    pub(crate) fn popup_release(&mut self, x: i32, y: i32) -> Result<()> {
        let Some(Popup::Colors { act, picker }) = &mut self.popup else { return Ok(()) };
        let (act, before) = (*act, picker.r);
        let picked = picker.release(x, y);
        self.color_picked(act, picked, before)
    }

    /// Apply the item chosen in a list.
    fn choose(&mut self, act: &str, value: &str) -> Result<()> {
        self.close_popup();
        self.on_bar = false;
        self.touched = true;
        let number = |text: &str| text.trim_end_matches([' ', 'p', 't', '%']).parse::<f64>().unwrap_or(1.0);
        match act {
            "zoom" => {
                self.set_zoom(value.strip_suffix('%').and_then(|v| v.parse().ok()));
                Ok(())
            }
            "font" => self.command("format.font", &json!({"family": value})),
            "size" => self.command("format.size", &json!({"size": number(value)})),
            "weight" => self.command("shape.line", &json!({"width": number(value)})),
            "dash" => self.command("shape.line", &json!({"dash": value_of(&DASHES, value)})),
            "ends" => {
                let (head, tail) = value_of(&ENDS, value).and_then(|v| v.split_once(' ')).unwrap_or(("none", "none"));
                self.command("shape.line", &json!({"head": head, "tail": tail}))
            }
            "fill" => self.command("shape.fill", &crate::answers::paint(value)),
            "line" => self.command("shape.line", &crate::answers::paint(value)),
            _ => self.command("format.color", &json!({"color": value})),
        }
    }

    // ---- Menus ----

    /// Nothing to do this with right now.
    fn grayed(&self, act: &str) -> bool {
        let object = chosen(&self.s);
        let (id, _) = menu::parse(act);
        match id.strip_prefix("ui:") {
            Some("shape" | "size" | "animation" | "action" | "align" | "changeShape") => object.is_none(),
            Some("pictureFormat") => !object.is_some_and(|s| matches!(s.kind, ShapeKind::Picture { .. })),
            Some("tableFormat") => !object.is_some_and(|s| matches!(s.kind, ShapeKind::Table(_))),
            Some("merge") => self.s.active().is_none_or(|d| d.selection.cells.is_none()),
            Some("notes" | "transition") => !self.on_slides(),
            Some(_) => false,
            None if matches!(id, "edit.delete" | "edit.duplicate") => {
                !self.on_thumbs() && !find_command(id).is_some_and(|c| (c.enabled)(&self.s).is_ok())
            }
            None => !id.is_empty() && !find_command(id).is_some_and(|c| (c.enabled)(&self.s).is_ok()),
        }
    }

    /// Views and modes with a tick in the menus.
    fn ticked(&self, act: &str) -> bool {
        let master = !self.on_slides();
        match act {
            "ui:normal" => !self.sorter && !master,
            "ui:sorter" => self.sorter,
            "ui:master" => master && !self.sorter,
            "ui:pane" => self.with_pane,
            "ui:notes" => self.with_notes,
            "slide.hide" => self.s.active().and_then(|d| d.current_slide()).is_some_and(|s| s.hidden),
            "shape.lock" => chosen(&self.s).is_some_and(|s| s.locked),
            _ => false,
        }
    }

    fn entries(&self, items: &[Item]) -> Vec<Entry> {
        let entry = |i: &Item| Entry {
            label: tr(i.label).to_owned(),
            keys: i.keys,
            act: i.act.to_owned(),
            gray: self.grayed(i.act),
            ticked: self.ticked(i.act),
        };
        items.iter().map(entry).collect()
    }

    fn title_rect(&self, index: usize) -> R {
        let mut x = 4;
        for (i, m) in MENUS.iter().enumerate() {
            let w = self.c.width(&tr(m.title).replace('&', ""), false) + 14;
            if i == index {
                return R::new(x, 1, w, MENU_H - 2);
            }
            x += w;
        }
        R::default()
    }

    pub(crate) fn open_menu(&mut self, index: usize) {
        self.close_popup();
        let mut entries = self.entries(MENUS[index].items);
        if entries.is_empty() {
            let active = self.s.active_index();
            for (n, d) in self.s.documents().iter().enumerate().take(9) {
                let star = if d.is_dirty() { " *" } else { "" };
                let label = format!("&{} {}{star}", n + 1, crate::app::title(d));
                entries.push(Entry { label, keys: "", act: format!("ui:window{n}"), gray: false, ticked: Some(n) == active });
            }
        }
        let title = self.title_rect(index);
        self.show_menu(Some(index), entries, title.x, title.bottom());
        self.mark(title);
    }

    /// The menu of the Draw button, over it.
    pub(crate) fn draw_menu(&mut self) {
        let Some((_, r)) = self.find_tool("drawMenu") else { return };
        let entries = self.entries(menu::DRAW);
        let h = entries.iter().map(entry_h).sum::<i32>() + 6;
        self.show_menu(None, entries, r.x, r.y - h);
    }

    /// The menu of what is under the pointer.
    pub(crate) fn context(&mut self, x: i32, y: i32) {
        let items = if self.on_thumbs() {
            menu::SLIDES
        } else {
            let sel = self.s.active().map(|d| &d.selection);
            match chosen(&self.s).map(|s| &s.kind) {
                Some(ShapeKind::Table(_)) => menu::TABLE,
                _ if sel.is_some_and(|s| s.text.is_some()) => menu::TEXT,
                Some(ShapeKind::Chart(_)) => menu::CHART,
                Some(_) => menu::OBJECT,
                None => menu::CONTEXT,
            }
        };
        self.show_menu(None, self.entries(items), x, y);
    }

    fn show_menu(&mut self, index: Option<usize>, entries: Vec<Entry>, x: i32, y: i32) {
        let mut w = 120;
        for e in &entries {
            w = w.max(self.c.width(&e.label, false) + self.c.width(e.keys, false) + 64);
        }
        let h = entries.iter().map(entry_h).sum::<i32>() + 6;
        let r = R::new(x.min(self.c.w - w).max(0), y.min(self.c.h - h).max(0), w, h);
        self.mark(r);
        let sel = step(&entries, None, false);
        self.popup = Some(Popup::Menu { index, entries, sel, r });
    }

    pub(crate) fn close_popup(&mut self) {
        let Some(popup) = self.popup.take() else { return };
        self.mark(popup.area());
        if let Popup::Menu { index: Some(i), .. } = popup {
            self.mark(self.title_rect(i));
        }
        self.point_at(None);
    }

    fn pick(&mut self, i: usize) -> Result<()> {
        let Some(Popup::Menu { entries, .. }) = &self.popup else { return Ok(()) };
        let Some(e) = entries.get(i).filter(|e| !e.label.is_empty() && !e.gray) else { return Ok(()) };
        let act = e.act.clone();
        if let Some(n) = act.strip_prefix("ui:window").and_then(|n| n.parse().ok()) {
            self.close_popup();
            self.s.set_active(n);
            self.arrange();
            return Ok(());
        }
        self.act(&act)
    }

    pub(crate) fn popup_key(&mut self, key: u32, typed: Option<char>) -> Result<()> {
        if matches!(key, form::ESCAPE | 0xffc7) {
            self.close_popup();
            self.on_bar = false;
            return Ok(());
        }
        let enter = matches!(key, form::ENTER | form::PAD_ENTER);
        let Some(popup) = &mut self.popup else { return Ok(()) };
        let area = popup.area();
        match popup {
            Popup::Colors { act, picker } => {
                let (act, picked) = (*act, picker.key(typed.map_or(key, u32::from)));
                return self.color_picked(act, picked, area);
            }
            Popup::List { act, list } => {
                if enter {
                    let (act, item) = (*act, list.sel.and_then(|i| list.items.get(i)).cloned());
                    return match item {
                        Some(item) => self.choose(act, &item),
                        None => Ok(()),
                    };
                }
                if !list.step(key) {
                    typed.into_iter().for_each(|c| list.jump(c));
                }
            }
            Popup::Menu { index, entries, sel, .. } => match (key, *index) {
                (form::UP, _) => *sel = step(entries, *sel, true),
                (form::DOWN, _) => *sel = step(entries, *sel, false),
                (form::LEFT, Some(i)) => self.open_menu((i + MENUS.len() - 1) % MENUS.len()),
                (form::RIGHT, Some(i)) => self.open_menu((i + 1) % MENUS.len()),
                _ => {
                    let hit = if enter { *sel } else { typed.and_then(|c| menu::access(entries.iter().map(|e| e.label.as_str()), c)) };
                    if let Some(i) = hit {
                        return self.pick(i);
                    }
                }
            },
        }
        self.mark(area);
        Ok(())
    }

    fn entry_at(&self, x: i32, y: i32) -> Option<usize> {
        let Some(Popup::Menu { entries, r, .. }) = &self.popup else { return None };
        let mut top = r.y + 3;
        entries.iter().position(|e| {
            let row = R::new(r.x, top, r.w, entry_h(e));
            top += row.h;
            !e.label.is_empty() && row.has(x, y)
        })
    }

    pub(crate) fn popup_press(&mut self, x: i32, y: i32) -> Result<()> {
        if let Some(i) = self.entry_at(x, y) {
            return self.pick(i);
        }
        match &mut self.popup {
            Some(Popup::Colors { act, picker }) => {
                let (act, before) = (*act, picker.r);
                let picked = picker.press(x, y);
                self.color_picked(act, picked, before)
            }
            Some(Popup::List { act, list }) if list.r.has(x, y) => {
                let (act, r) = (*act, list.r);
                let item = list.at(x, y).and_then(|i| list.items.get(i)).cloned();
                self.mark(r);
                match item {
                    Some(item) => self.choose(act, &item),
                    None => Ok(()),
                }
            }
            Some(Popup::Menu { r, .. }) if r.has(x, y) => Ok(()),
            Some(Popup::Menu { index, .. }) => {
                let from = *index;
                self.close_popup();
                if let Some(i) = (0..MENUS.len()).find(|i| self.title_rect(*i).has(x, y))
                    && Some(i) != from
                {
                    self.open_menu(i);
                }
                Ok(())
            }
            _ => {
                self.close_popup();
                Ok(())
            }
        }
    }

    pub(crate) fn popup_motion(&mut self, x: i32, y: i32, dragged: bool) {
        if let Some(Popup::Colors { picker, .. }) = &mut self.popup {
            if picker.motion(x, y, dragged) {
                let r = picker.r;
                self.mark(r);
            }
            return;
        }
        let hit = self.entry_at(x, y);
        let over = if y < MENU_H { (0..MENUS.len()).find(|i| self.title_rect(*i).has(x, y)) } else { None };
        let Some(Popup::Menu { index, sel, r, .. }) = &mut self.popup else { return };
        let (now, area) = (*index, *r);
        if hit.is_some() && hit != *sel {
            *sel = hit;
            self.mark(area);
        }
        if let (Some(i), Some(now)) = (over, now)
            && i != now
        {
            self.open_menu(i);
        }
    }

    // ---- Pointer on the bars ----

    /// A press on anything but the panes' contents. False if there is nothing there.
    pub(crate) fn click_chrome(&mut self, x: i32, y: i32) -> Result<()> {
        if let Some(i) = (0..MENUS.len()).find(|i| self.title_rect(*i).has(x, y)) {
            self.open_menu(i);
            return Ok(());
        }
        if let Some((b, i)) = self.tool_at(x, y) {
            return self.press_tool(b, i);
        }
        if let Some(i) = (0..VIEWS.len()).find(|i| self.view_rect(*i).has(x, y)) {
            return self.act(VIEWS[i].2);
        }
        if let Some(i) = (0..2).find(|i| self.tab_rect(*i).has(x, y)).filter(|_| self.on_slides()) {
            self.slides_tab = i == 1;
            self.focus = if i == 1 { Focus::Slides } else { Focus::Outline };
            self.arrange();
            return Ok(());
        }
        for place in [Place::Slide, Place::Across, Place::Pane, Place::Notes] {
            let Some(span) = self.span(place).filter(|s| s.bar.has(x, y)) else { continue };
            let down = place != Place::Across;
            let (track, thumb) = span.thumb(down);
            let (at, from, to) = if down { (y, thumb.y, thumb.bottom()) } else { (x, thumb.x, thumb.right()) };
            if thumb.has(x, y) {
                self.drag = Some(Drag::Bar(place, at - from));
                return Ok(());
            }
            let by = if track.has(x, y) { span.page } else { span.line };
            return self.scroll_to(place, span.at + if at >= to { by } else { -by });
        }
        Ok(())
    }

    fn view_rect(&self, i: usize) -> R {
        let v = self.frame.views;
        if v.empty() { v } else { R::new(v.x + 2 + i as i32 * 24, v.y + 1, 23, VIEWS_H - 2) }
    }

    fn tab_rect(&self, i: usize) -> R {
        let t = self.frame.tabs;
        if t.empty() { t } else { R::new(t.x + 4 + i as i32 * 76, t.y + 2, 76, t.h - 2) }
    }

    /// The slides of the sorter, or those beside the slide.
    pub(crate) fn tiles(&self) -> Tiles {
        Tiles::new(self.frame.pane, !self.sorter, self.pane_at, self.thumbs.h)
    }

    // ---- Scroll bars ----

    fn span(&self, place: Place) -> Option<Span> {
        let f = &self.frame;
        let beside = |r: R| R::new(r.right(), r.y, SCROLL, r.h);
        let n = self.s.active().map_or(0, |d| d.doc.slides.len()) as i32;
        let span = match place {
            Place::Slide if f.slide.empty() => return None,
            Place::Slide if self.view.slack(true).0 == 0 => {
                // The whole slide shows, so this bar goes through the slides.
                let at = self.s.active().map_or(0, |d| d.selection.slide) as i32;
                let n = if self.on_slides() { n } else { 1 };
                Span { bar: beside(f.slide), all: n.max(1), page: 1, at, line: 1 }
            }
            Place::Slide => {
                let (slack, at) = self.view.slack(true);
                Span { bar: beside(f.slide), all: slack + f.slide.h, page: f.slide.h, at, line: 24 }
            }
            Place::Across if !f.across => return None,
            Place::Across => {
                let (slack, at) = self.view.slack(false);
                Span { bar: R::new(f.slide.x, f.slide.bottom(), f.slide.w, SCROLL), all: slack + f.slide.w, page: f.slide.w, at, line: 24 }
            }
            Place::Pane if f.pane.empty() => return None,
            Place::Pane => Span { bar: beside(f.pane), all: self.pane_height(), page: f.pane.h, at: self.pane_at, line: 32 },
            Place::Notes if f.notes.empty() => return None,
            Place::Notes => Span { bar: beside(f.notes), all: self.notes.height(), page: f.notes.h, at: self.notes_at, line: panes::ROW_H },
        };
        Some(span)
    }

    fn pane_height(&self) -> i32 {
        let n = self.s.active().map_or(0, |d| d.doc.slides.len());
        if !self.on_slides() {
            self.masters().len() as i32 * panes::ROW_H + 8
        } else if self.on_tiles() {
            self.tiles().height(n)
        } else {
            self.outline.flow.height()
        }
    }

    /// The pane shows pictures of the slides.
    pub(crate) fn on_tiles(&self) -> bool {
        self.sorter || self.with_pane && self.slides_tab && self.on_slides()
    }

    pub(crate) fn scroll_to(&mut self, place: Place, to: i32) -> Result<()> {
        let Some(span) = self.span(place) else { return Ok(()) };
        let to = to.clamp(0, (span.all - span.page).max(0));
        if to == span.at {
            return Ok(());
        }
        self.touched = true;
        match place {
            Place::Slide if self.view.slack(true).0 == 0 => return self.command("slide.go", &json!({"index": to})),
            Place::Slide | Place::Across => self.view.scroll_to(to, place == Place::Slide),
            Place::Pane => self.pane_at = to,
            Place::Notes => self.notes_at = to,
        }
        self.mark(match place {
            Place::Pane => self.frame.pane,
            Place::Notes => self.frame.notes,
            _ => self.frame.slide,
        });
        Ok(())
    }

    pub(crate) fn scroll_by(&mut self, place: Place, lines: i32) -> Result<()> {
        let Some(span) = self.span(place) else { return Ok(()) };
        self.scroll_to(place, span.at + lines * span.line)
    }

    /// Where a thumb dragged to a window position scrolls to.
    pub(crate) fn dragged_to(&self, place: Place, pos: i32) -> i32 {
        let Some(span) = self.span(place) else { return 0 };
        let down = place != Place::Across;
        let (track, thumb) = span.thumb(down);
        let (from, room) = if down { (track.y, track.h - thumb.h) } else { (track.x, track.w - thumb.w) };
        let most = i64::from((span.all - span.page).max(0));
        ((i64::from((pos - from).clamp(0, room.max(0))) * most + i64::from(room / 2)) / i64::from(room.max(1))) as i32
    }

    // ---- Keeping up with the session ----

    pub(crate) fn sync_bars(&mut self) -> Result<()> {
        let faces = self.new_faces();
        for (b, i, _) in Self::tools() {
            if self.faces.get(b).and_then(|f| f.get(i)) != faces.get(b).and_then(|f| f.get(i)) {
                self.mark(self.tool_rect(b, i));
            }
        }
        self.faces = faces;
        let places = [Place::Slide, Place::Across, Place::Pane, Place::Notes];
        let thumbs = places.into_iter().filter_map(|p| self.span(p).map(|s| (p, s.thumb(p != Place::Across).1))).collect();
        let next = Status { cells: self.cells(), thumbs };
        let old = std::mem::replace(&mut self.status, next);
        for i in 0..CELLS.len() {
            if old.cells[i] != self.status.cells[i] {
                self.mark(self.cell_rect(i));
            }
        }
        for place in places {
            let find = |s: &Status| s.thumbs.iter().find(|t| t.0 == place).map(|t| t.1);
            if find(&old) != find(&self.status)
                && let Some(span) = self.span(place)
            {
                self.mark(span.bar);
            }
        }
        let star = if self.s.active().is_some_and(deckcraft_engine::DocState::is_dirty) { "*" } else { "" };
        let title = format!("{}{star} - {TITLE}", self.name());
        self.win.set_title(&title)
    }

    fn new_faces(&self) -> Vec<Vec<Face>> {
        let on = |key: &str| self.format[key].as_bool() == Some(true);
        let align = self.format["align"].as_str();
        let history = self.s.active().map(|d| &d.history);
        let face = |tool: &Tool| match tool {
            Tool::Gap | Tool::Word { .. } => Face::default(),
            Tool::Combo { act, .. } => {
                let text = match *act {
                    "ui:zoomList" => format!("{}%", self.view.percent()),
                    "ui:fontList" => self.format["font"].as_str().unwrap_or_default().to_owned(),
                    _ => self.format["size"].as_f64().map(form::number).unwrap_or_default(),
                };
                Face { text, ..Face::default() }
            }
            Tool::Button { act, .. } => {
                let down = match *act {
                    "format.bold" => on("bold"),
                    "format.italic" => on("italic"),
                    "format.underline" => on("underline"),
                    "format.bullets" => on("bullets"),
                    "format.numbering" => on("numbering"),
                    "format.alignLeft" => align == Some("left"),
                    "format.alignCenter" => align == Some("center"),
                    "format.alignRight" => align == Some("right"),
                    "ui:painter" => self.s.painter.is_some(),
                    _ => self.tool_down(act),
                };
                let gray = match *act {
                    "edit.undo" => history.is_none_or(|h| h.undo.is_empty()),
                    "edit.redo" => history.is_none_or(|h| h.redo.is_empty()),
                    _ => false,
                };
                Face { text: String::new(), down, gray }
            }
        };
        BARS.iter().map(|bar| bar.iter().map(face).collect()).collect()
    }

    /// The tip of the control under the pointer, or the last message.
    fn message(&self) -> String {
        let tip = self.tool.and_then(|(b, i)| match &BARS[b][i] {
            Tool::Button { tip, .. } | Tool::Combo { tip, .. } => Some(tr(tip).to_owned()),
            _ => None,
        });
        tip.unwrap_or_else(|| self.notice.clone())
    }

    fn cells(&self) -> [String; 3] {
        let Some(d) = self.s.active() else { return Default::default() };
        let slide = match (d.selection.target, self.drag) {
            (_, Some(Drag::Bar(Place::Slide, _))) if self.slide_ahead.is_some() => self.slide_ahead.unwrap_or(0),
            _ => d.selection.slide,
        };
        let place = match d.selection.target {
            Target::Slides => fill(tr("Slide {0} of {1}"), &[&(slide + 1).to_string(), &d.doc.slides.len().to_string()]),
            _ => tr("Slide Master").to_owned(),
        };
        let master = d.doc.masters.first().map(|m| m.theme.name.clone()).unwrap_or_default();
        [place, self.message(), master]
    }

    // ---- Painting ----

    pub(crate) fn paint(&mut self) -> Result<()> {
        // Marks were joined one at a time, so earlier ones may overlap by now.
        let mut damage: Vec<R> = Vec::new();
        for r in std::mem::take(&mut self.damage) {
            match damage.iter_mut().find(|d| !d.cut(r).empty()) {
                Some(d) => *d = d.join(r),
                None => damage.push(r),
            }
        }
        let exposed = std::mem::take(&mut self.exposed);
        for r in damage {
            let before = if exposed || r.h < 4 * BAND { Vec::new() } else { bands(&self.c, r) };
            self.c.clip(r);
            self.draw(r);
            if before.is_empty() {
                self.win.put(&self.c, r)?;
                continue;
            }
            // Sending a picture costs more than drawing it, so only send the strips that changed.
            let after = bands(&self.c, r);
            let mut from = None;
            for i in 0..=after.len() {
                let changed = i < after.len() && before[i] != after[i];
                match (changed, from) {
                    (true, None) => from = Some(i as i32),
                    (false, Some(first)) => {
                        let y = r.y + first * BAND;
                        self.win.put(&self.c, R::new(r.x, y, r.w, (i as i32 - first) * BAND).cut(r))?;
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        use x11rb::connection::Connection;
        self.win.conn.flush()?;
        Ok(())
    }

    fn draw(&mut self, r: R) {
        let touches = |a: R| !a.cut(r).empty();
        let f = self.frame;
        if touches(R::new(0, 0, self.c.w, self.top())) || touches(R::new(0, self.bar_y(2), self.c.w, BAR_H)) {
            self.draw_bars();
        }
        if touches(f.body) {
            self.draw_frames();
        }
        if touches(f.slide) {
            self.view.paint(&mut self.c, &self.marks);
        }
        if touches(f.pane) {
            self.draw_pane();
        }
        if touches(f.notes) {
            self.draw_notes();
        }
        for place in [Place::Slide, Place::Across, Place::Pane, Place::Notes] {
            if let Some(span) = self.span(place).filter(|s| touches(s.bar)) {
                draw_scroll(&mut self.c, &span, place != Place::Across);
            }
        }
        if touches(self.status_rect()) {
            self.draw_status();
        }
        if let Some(form) = self.form.as_mut().filter(|f| touches(f.extent())) {
            form.draw(&mut self.c);
        }
        if let Some(files) = self.files.as_mut().filter(|f| touches(f.r)) {
            files.draw(&mut self.c);
        }
        match &mut self.popup {
            Some(Popup::Colors { picker, .. }) if touches(picker.r) => picker.draw(&mut self.c),
            Some(Popup::List { list, .. }) if touches(list.r) => list.draw(&mut self.c),
            Some(Popup::Menu { entries, sel, r, .. }) if touches(*r) => draw_menu(&mut self.c, entries, *sel, *r),
            _ => {}
        }
    }

    /// The tabs, the view buttons and the lines between the panes.
    fn draw_frames(&mut self) {
        let f = self.frame;
        for r in [f.tabs, f.views] {
            self.c.fill(r, FACE);
        }
        if !f.tabs.empty() {
            let x = f.tabs.right();
            for r in
                [R::new(x, f.body.y, SPLIT, f.body.h), R::new(x + SPLIT, f.notes.y - SPLIT, f.body.w - x, if f.notes.empty() { 0 } else { SPLIT })]
            {
                self.c.fill(r, FACE);
            }
            self.c.fill(R::new(x, f.body.y, 1, f.body.h), LIGHT);
            self.c.fill(R::new(x + SPLIT - 1, f.body.y, 1, f.body.h), SHADE);
        } else if !f.notes.empty() {
            self.c.fill(R::new(f.notes.x, f.notes.y - SPLIT, f.body.w, SPLIT), FACE);
        }
        if f.across {
            self.c.fill(R::new(f.slide.right(), f.slide.bottom(), SCROLL, SCROLL), FACE);
        }
        if self.on_slides() {
            for (i, name) in ["Outline", "Slides"].into_iter().enumerate() {
                let r = self.tab_rect(i);
                if r.empty() {
                    break;
                }
                let on = self.slides_tab == (i == 1);
                let r = if on { r } else { R::new(r.x, r.y + 2, r.w, r.h - 2) };
                self.c.fill(r, if on { LIGHT } else { FACE });
                self.c.edge(R::new(r.x, r.y, r.w, r.h + 1), LIGHT, DARK);
                let w = self.c.width(tr(name), on);
                self.c.styled(r.x + (r.w - w) / 2, r.y + 1, tr(name), INK, on);
            }
        } else {
            self.c.styled(f.tabs.x + 8, f.tabs.y + 2, tr("Masters"), INK, true);
        }
        let now = if self.sorter { 1 } else { 0 };
        for (i, (icon, _, _)) in VIEWS.iter().enumerate() {
            let r = self.view_rect(i);
            if !r.empty() {
                if i == now {
                    self.c.fill(r, 0xe8e6e0);
                    self.c.edge(r, SHADE, LIGHT);
                }
                self.c.icon(r.x + 3, r.y + 3, icon, false, false);
            }
        }
    }

    fn draw_pane(&mut self) {
        let r = self.frame.pane;
        let old = self.c.clip(self.c.clipped(r));
        let Some(d) = self.s.active() else { return };
        let sel = &d.selection;
        if !self.on_slides() {
            self.c.fill(r, LIGHT);
            for (i, (name, depth, at)) in self.masters().iter().enumerate() {
                let row = R::new(r.x + 2, r.y + 4 + i as i32 * panes::ROW_H - self.pane_at, r.w - 4, panes::ROW_H);
                let on = *at == sel.target;
                if on {
                    self.c.fill(row, SELECT);
                }
                self.c.text_in(R::new(row.x + 6 + depth * 12, row.y, row.w - 8 - depth * 12, row.h), tr(name), if on { LIGHT } else { INK });
            }
        } else if self.on_tiles() {
            let (tiles, below) = (self.tiles(), self.sorter);
            self.c.fill(r, if below { DESK } else { LIGHT });
            for i in tiles.visible(d.doc.slides.len()) {
                let (slide, place) = (&d.doc.slides[i], tiles.place(i));
                if place.inset(-30).cut(self.c.clipped(r)).empty() {
                    continue;
                }
                self.thumbs.paint(&mut self.c, place, slide.id);
                let chosen = sel.slides.contains(&slide.id) && self.focus == Focus::Slides;
                panes::frame(&mut self.c, place, (i + 1, slide.hidden), (chosen, i == sel.slide), below);
            }
            if let Some(Drag::Slides(_, _, Some(gap))) = self.drag {
                self.c.fill(tiles.line(gap), if below { LIGHT } else { SELECT });
            }
        } else {
            let text = sel.text.as_ref().filter(|_| self.focus == Focus::Outline);
            let block = text.and_then(|t| self.outline.block_of(sel.slide, t).map(|b| (b, t)));
            self.outline.draw(&mut self.c, r, self.pane_at, sel.slide, block);
        }
        self.c.clip(old);
    }

    fn draw_notes(&mut self) {
        let r = self.frame.notes;
        let old = self.c.clip(self.c.clipped(r));
        self.c.fill(r, LIGHT);
        let sel = self.s.active().and_then(|d| d.selection.text.as_ref()).filter(|t| t.notes);
        if sel.is_none() && self.notes.rows.iter().all(|r| r.from == r.to) {
            self.c.text(r.x + 6, r.y + 3, tr("Click to add notes"), SHADE);
        } else {
            self.notes.draw(&mut self.c, r, self.notes_at, sel.map(|t| (0, t)));
        }
        self.c.clip(old);
    }

    fn draw_bars(&mut self) {
        let w = self.c.w;
        self.c.fill(R::new(0, 0, w, self.top()), FACE);
        self.c.fill(R::new(0, self.bar_y(2), w, BAR_H), FACE);
        let open = match &self.popup {
            Some(Popup::Menu { index, .. }) => *index,
            _ => None,
        };
        for (i, m) in MENUS.iter().enumerate() {
            let r = self.title_rect(i);
            let ink = if open == Some(i) {
                self.c.fill(r, SELECT);
                LIGHT
            } else {
                INK
            };
            self.c.access(r.x + 7, r.y + 1, tr(m.title), ink);
        }
        for b in 0..BARS.len() {
            let y = self.bar_y(b);
            self.c.fill(R::new(0, y - if b < 2 { 1 } else { 0 }, w, 1), SHADE);
            self.c.fill(R::new(0, y + if b < 2 { 0 } else { 1 }, w, 1), LIGHT);
        }
        for (b, i, tool) in Self::tools() {
            let r = self.tool_rect(b, i);
            let face = self.faces.get(b).and_then(|f| f.get(i)).cloned().unwrap_or_default();
            draw_tool(&mut self.c, tool, r, &face, self.tool == Some((b, i)));
        }
    }

    fn draw_status(&mut self) {
        let r = self.status_rect();
        self.c.fill(r, FACE);
        self.c.fill(R::new(0, r.y, r.w, 1), LIGHT);
        for (i, text) in self.status.cells.iter().enumerate() {
            let b = self.cell_rect(i);
            if !self.c.clipped(b).empty() {
                self.c.edge(b, SHADE, LIGHT);
                self.c.text_in(R::new(b.x + 5, b.y, b.w - 7, b.h), text, INK);
            }
        }
    }
}

impl Span {
    /// The bar's track, without its arrows, and its thumb.
    fn thumb(&self, down: bool) -> (R, R) {
        let bar = self.bar;
        let ends = SCROLL.min(if down { bar.h } else { bar.w } / 2);
        let track = if down { R::new(bar.x, bar.y + ends, bar.w, bar.h - 2 * ends) } else { R::new(bar.x + ends, bar.y, bar.w - 2 * ends, bar.h) };
        let room = if down { track.h } else { track.w };
        if self.all <= self.page {
            return (track, R::new(track.x, track.y, 0, 0));
        }
        let size = (i64::from(room) * i64::from(self.page) / i64::from(self.all)) as i32;
        let size = size.clamp(16.min(room), room);
        let at = (i64::from(room - size) * i64::from(self.at) / i64::from(self.all - self.page)) as i32;
        let at = at.clamp(0, room - size);
        (track, if down { R::new(track.x, track.y + at, track.w, size) } else { R::new(track.x + at, track.y, size, track.h) })
    }
}

fn draw_scroll(c: &mut Canvas, span: &Span, down: bool) {
    let (track, thumb) = span.thumb(down);
    c.fill(span.bar, 0xe8e6e0);
    if !thumb.empty() {
        c.raised(thumb);
    }
    let bar = span.bar;
    let ends = if down {
        [(R::new(bar.x, bar.y, bar.w, track.y - bar.y), -1), (R::new(bar.x, track.bottom(), bar.w, bar.bottom() - track.bottom()), 1)]
    } else {
        [(R::new(bar.x, bar.y, track.x - bar.x, bar.h), -2), (R::new(track.right(), bar.y, bar.right() - track.right(), bar.h), 2)]
    };
    for (r, dir) in ends {
        c.raised(r);
        c.arrow(r.x + 7, r.y + r.h / 2, dir, if thumb.empty() { SHADE } else { INK });
    }
}

/// A number for each strip of a rectangle that changes with its pixels.
fn bands(c: &Canvas, r: R) -> Vec<u32> {
    let row = |y: i32| {
        let at = (y * c.w + r.x) as usize;
        &c.px[at..at + r.w as usize]
    };
    let strip =
        |top: i32| (top..(top + BAND).min(r.bottom())).flat_map(row).fold(0x811c_9dc5u32, |h, p| (h.rotate_left(5) ^ p).wrapping_mul(0x0100_0193));
    (r.y..r.bottom()).step_by(BAND as usize).map(strip).collect()
}

fn draw_tool(c: &mut Canvas, tool: &Tool, r: R, face: &Face, hot: bool) {
    match tool {
        Tool::Gap => {
            c.fill(R::new(r.x + 3, r.y + 3, 1, r.h - 6), SHADE);
            c.fill(R::new(r.x + 4, r.y + 3, 1, r.h - 6), LIGHT);
        }
        Tool::Button { icon, mirror, .. } => {
            if face.down {
                c.fill(r, 0xe8e6e0);
                c.edge(r, SHADE, LIGHT);
            } else if hot {
                c.edge(r, LIGHT, SHADE);
            }
            c.icon(r.x + 4, r.y + 4, icon, *mirror, face.gray);
        }
        Tool::Word { label, act } => {
            if hot {
                c.edge(r, LIGHT, SHADE);
            }
            c.text(r.x + 6, r.y + 3, tr(label), INK);
            // Those at the bottom open upwards.
            let up = matches!(*act, "ui:drawMenu" | "ui:shapes");
            c.arrow(r.right() - 11, r.y + r.h / 2, if up { -1 } else { 1 }, INK);
        }
        Tool::Combo { .. } => {
            let b = R::new(r.x, r.y + 1, r.w - 4, r.h - 2);
            c.sunken(b, LIGHT);
            c.text_in(R::new(b.x + 5, b.y, b.w - 24, b.h), &face.text, INK);
            let arrow = R::new(b.right() - 17, b.y + 2, 15, b.h - 4);
            c.raised(arrow);
            c.arrow(arrow.x + 7, arrow.y + arrow.h / 2, 1, INK);
            if hot {
                c.edge(b, SELECT, SELECT);
            }
        }
    }
}

fn draw_menu(c: &mut Canvas, entries: &[Entry], sel: Option<usize>, r: R) {
    c.raised(r);
    let mut y = r.y + 3;
    for (i, e) in entries.iter().enumerate() {
        let row = R::new(r.x + 3, y, r.w - 6, entry_h(e));
        y += row.h;
        if e.label.is_empty() {
            c.fill(R::new(row.x, row.y + 3, row.w, 1), SHADE);
            c.fill(R::new(row.x, row.y + 4, row.w, 1), LIGHT);
            continue;
        }
        let chosen = sel == Some(i);
        if chosen {
            c.fill(row, SELECT);
        }
        let ink = match (e.gray, chosen) {
            (true, _) => SHADE,
            (_, true) => LIGHT,
            _ => INK,
        };
        if e.ticked {
            c.fill(R::new(row.x + 7, row.y + 7, 6, 6), ink);
        }
        c.access(row.x + 22, row.y + 1, &e.label, ink);
        let w = c.width(e.keys, false);
        c.text(row.right() - w - 10, row.y + 1, e.keys, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::{Span, bands};
    use crate::canvas::{Canvas, R};

    #[test]
    fn one_changed_pixel_changes_its_strip_only() {
        let mut c = Canvas::new(50, 40);
        let r = R::new(3, 2, 40, 30);
        let before = bands(&c, r);
        c.fill(R::new(20, 15, 1, 1), 0x0000_0001);
        let after = bands(&c, r);
        let changed: Vec<usize> = (0..before.len()).filter(|i| before[*i] != after[*i]).collect();
        assert_eq!(changed, [1]);
    }

    #[test]
    fn a_thumb_stays_in_its_track_and_reaches_the_end() {
        let bar = R::new(10, 20, 16, 200);
        for (all, page) in [(8, 1), (500, 100), (100_000, 60)] {
            let at = |at| Span { bar, all, page, at, line: 1 }.thumb(true);
            let (track, last) = at(all - page);
            assert_eq!((at(0).1.y, last.bottom()), (track.y, track.bottom()));
        }
        assert!(Span { bar, all: 1, page: 1, at: 0, line: 1 }.thumb(true).1.empty());
    }
}
