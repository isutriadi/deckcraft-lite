//! Keys and the pointer, given to the part of the window they are for.
use deckcraft_engine::{Mods, PointerKind, Target, ToolKind};
use deckcraft_model::text::TextBody;
use deckcraft_model::{Shape, ShapeKind};
use serde_json::json;
use x11rb::protocol::xproto::{ButtonPressEvent, KeyButMask, KeyPressEvent};

use crate::Result;
use crate::app::{ALT, App, CTRL, Drag, Focus, Place, SHIFT, key_name, printable};
use crate::canvas::R;
use crate::chrome::Popup;
use crate::form::{self, Reply};
use crate::lang::tr;
use crate::menu;
use crate::panes::{ROW_H, Way};
use crate::view;

const DOUBLE_CLICK_MS: u32 = 450;

/// The keypad's caret keys as the ordinary ones.
pub(crate) fn off_keypad(key: u32) -> u32 {
    match key {
        0xff95 => form::HOME,
        0xff96 => form::LEFT,
        0xff97 => form::UP,
        0xff98 => form::RIGHT,
        0xff99 => form::DOWN,
        0xff9a => form::PAGE_UP,
        0xff9b => form::PAGE_DOWN,
        0xff9c => form::END,
        0xff9e => 0xff63,
        0xff9f => form::DELETE,
        _ => key,
    }
}

fn held(state: KeyButMask) -> u8 {
    let on = |m: KeyButMask, v: u8| if state.contains(m) { v } else { 0 };
    on(KeyButMask::SHIFT, SHIFT) | on(KeyButMask::CONTROL, CTRL) | on(KeyButMask::MOD1, ALT)
}

fn way(key: u32) -> Option<Way> {
    Some(match key {
        form::UP => Way::Up,
        form::DOWN => Way::Down,
        form::HOME => Way::Start,
        form::END => Way::End,
        _ => return None,
    })
}

impl App {
    // ---- Keyboard ----

    pub(crate) fn key(&mut self, event: &KeyPressEvent) -> Result<()> {
        let (sym, base) = self.win.keysym(event);
        let (sym, base) = (off_keypad(sym), if (0xffaa..=0xffb9).contains(&sym) { sym } else { off_keypad(base) });
        let mods = held(event.state);
        let (ctrl, alt) = (mods & CTRL != 0, mods & ALT != 0);
        let typed = printable(sym).filter(|_| !ctrl && !alt);
        if self.popup.is_some() {
            return self.popup_key(base, typed.or_else(|| printable(base)));
        }
        if self.form.is_some() || self.files.is_some() {
            return self.dialog_key(sym, base, mods, typed);
        }
        if self.on_bar && !ctrl && !alt {
            return self.bar_key(base);
        }
        self.touched = true;
        if alt
            && !ctrl
            && let Some(i) = printable(base).and_then(|c| menu::access(menu::MENUS.iter().map(|m| tr(m.title)), c))
        {
            self.open_menu(i);
            return Ok(());
        }
        self.notice.clear();
        self.follow = true;
        let done = match self.focus {
            Focus::Outline => self.outline_key(base, mods)?,
            Focus::Notes => self.notes_key(base, mods)?,
            Focus::Slides => self.slides_key(base, mods)?,
            Focus::Slide => base == form::ESCAPE && self.drop_tool(),
        };
        if done {
            return Ok(());
        }
        let Some(name) = key_name(base) else { return Ok(()) };
        if let Some(act) = self.keys.get(&(mods, name.clone())) {
            return self.act(act);
        }
        if typed.is_some() {
            self.center_new_text()?;
        }
        let done = match typed {
            Some(c) => self.s.type_text(c.encode_utf8(&mut [0; 4])),
            None => self.s.key(&name, Mods { shift: mods & SHIFT != 0, alt, cmd: ctrl }),
        };
        self.after(done.map(|_| serde_json::Value::Null))
    }

    /// The first text typed into a drawn shape goes in its middle, as on the shapes of other files.
    fn center_new_text(&mut self) -> Result<()> {
        if self.s.active().is_none_or(|d| d.selection.text.is_some() || d.selection.shapes.len() != 1) {
            return Ok(());
        }
        let empty =
            |s: &&Shape| matches!(s.kind, ShapeKind::Shape) && !s.text_box && s.ph.is_none() && s.text.as_ref().is_none_or(TextBody::is_empty);
        let Some(id) = crate::dialogs::chosen(&self.s).filter(empty).map(|s| s.id) else { return Ok(()) };
        let done = crate::app::execute(&mut self.s, &vec![("text.edit", json!({"id": id})), ("format.alignCenter", json!({}))]);
        self.after(done)
    }

    /// Put a drawing tool down. False if there is none.
    fn drop_tool(&mut self) -> bool {
        let taken = self.s.tool.kind != ToolKind::Select && !self.s.tool.dragging() || self.s.painter.is_some();
        if taken {
            self.s.set_tool(ToolKind::Select);
            self.s.painter = None;
        }
        taken
    }

    /// The caret in the outline: its text and place.
    fn outline_caret(&self) -> Option<(usize, (usize, usize))> {
        let d = self.s.active()?;
        let t = d.selection.text.as_ref()?;
        self.outline.block_of(d.selection.slide, t).map(|b| (b, t.caret))
    }

    fn outline_key(&mut self, key: u32, mods: u8) -> Result<bool> {
        let Some((block, caret)) = self.outline_caret() else {
            return match key {
                form::UP | form::DOWN => {
                    self.command(if key == form::UP { "slide.previous" } else { "slide.next" }, &json!({}))?;
                    Ok(true)
                }
                _ => Ok(false),
            };
        };
        if mods & (CTRL | ALT) != 0 {
            return Ok(false);
        }
        if let Some(way) = way(key) {
            if let Some((row, at)) = self.outline.flow.step(block, caret, way) {
                self.outline_go(self.outline.flow.rows[row].block, at, mods & SHIFT != 0)?;
            }
            return Ok(true);
        }
        match key {
            form::ESCAPE => {
                self.command("text.exit", &json!({}))?;
                self.command("edit.deselect", &json!({}))?;
            }
            // Under a title comes the next slide, as on the slide itself.
            form::ENTER | form::PAD_ENTER if self.outline.blocks[block].title && mods == 0 => {
                self.command("slide.new", &json!({}))?;
                if let Some(id) = self.s.active().and_then(|d| d.current_slide()?.shapes.first().map(|s| s.id)) {
                    self.command("text.edit", &json!({"id": id, "end": true}))?;
                }
                self.focus = Focus::Outline;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Put the caret of the outline somewhere, or mark up to there.
    fn outline_go(&mut self, block: usize, at: (usize, usize), extend: bool) -> Result<()> {
        let Some(&b) = self.outline.blocks.get(block) else { return Ok(()) };
        let now = self.outline_caret();
        if extend {
            let anchor = self.s.active().and_then(|d| d.selection.text.as_ref()).map(|t| t.anchor);
            if let (Some((from, _)), Some(anchor)) = (now, anchor)
                && from == block
            {
                return self.command("text.select", &json!({"anchor": [anchor.0, anchor.1], "caret": [at.0, at.1]}));
            }
            return Ok(());
        }
        if self.s.active().is_some_and(|d| d.selection.slide != b.slide) {
            self.command("slide.go", &json!({"index": b.slide}))?;
        }
        self.focus = Focus::Outline;
        match b.shape {
            Some(id) => self.command("text.edit", &json!({"id": id, "at": [at.0, at.1]})),
            None => self.command("edit.deselect", &json!({})),
        }
    }

    fn notes_key(&mut self, key: u32, mods: u8) -> Result<bool> {
        let Some((anchor, caret)) = self.s.active().and_then(|d| d.selection.text.as_ref()).map(|t| (t.anchor, t.caret)) else { return Ok(false) };
        if mods & (CTRL | ALT) != 0 {
            return Ok(false);
        }
        if key == form::ESCAPE {
            self.command("text.exit", &json!({}))?;
            return Ok(true);
        }
        let Some(way) = way(key) else { return Ok(false) };
        if let Some((_, at)) = self.notes.step(0, caret, way) {
            let from = if mods & SHIFT != 0 { anchor } else { at };
            self.command("text.select", &json!({"anchor": [from.0, from.1], "caret": [at.0, at.1]}))?;
        }
        Ok(true)
    }

    fn slides_key(&mut self, key: u32, mods: u8) -> Result<bool> {
        if mods & (CTRL | ALT) != 0 {
            return Ok(false);
        }
        let Some(d) = self.s.active() else { return Ok(false) };
        let (at, n, cols) = (d.selection.slide as i32, d.doc.slides.len() as i32, self.tiles().cols());
        let to = match key {
            form::LEFT => at - 1,
            form::RIGHT => at + 1,
            form::UP => at - cols,
            form::DOWN => at + cols,
            form::HOME => 0,
            form::END => n - 1,
            form::DELETE | form::BACKSPACE => {
                self.command("edit.delete", &json!({"scope": "slides"}))?;
                self.focus = Focus::Slides;
                return Ok(true);
            }
            form::ENTER | form::PAD_ENTER if self.sorter => {
                self.act("ui:normal")?;
                return Ok(true);
            }
            // Letters are for text.
            _ => return Ok(printable(key).is_some()),
        };
        if (0..n).contains(&to) {
            let id = if mods & SHIFT != 0 { ("slide.selectRange", json!({"to": to})) } else { ("slide.go", json!({"index": to})) };
            self.command(id.0, &id.1)?;
            self.focus = Focus::Slides;
        }
        Ok(true)
    }

    /// F6: the slide, the notes, the outline or the slides, the toolbars.
    pub(crate) fn next_part(&mut self) -> Result<()> {
        if self.sorter {
            self.on_bar = true;
            self.point_at(Some((0, 0)));
            return Ok(());
        }
        let slides = self.on_slides();
        match self.focus {
            Focus::Slide if self.with_notes && slides => {
                self.command("text.edit", &json!({"notes": true}))?;
                self.focus = Focus::Notes;
            }
            Focus::Slide | Focus::Notes if self.with_pane && slides => {
                self.command("text.exit", &json!({}))?;
                self.command("edit.deselect", &json!({}))?;
                self.focus = if self.slides_tab { Focus::Slides } else { Focus::Outline };
                let at = self.s.active().map_or(0, |d| d.selection.slide);
                if self.focus == Focus::Outline
                    && let Some(block) = self.outline.blocks.iter().position(|b| b.slide == at)
                {
                    self.outline_go(block, (0, 0), false)?;
                }
            }
            _ => {
                self.command("text.exit", &json!({}))?;
                self.focus = Focus::Slide;
                self.on_bar = true;
                self.point_at(Some((0, 0)));
            }
        }
        Ok(())
    }

    fn dialog_key(&mut self, sym: u32, base: u32, mods: u8, typed: Option<char>) -> Result<()> {
        let held = mods & (CTRL | ALT) != 0;
        if mods & CTRL != 0 && printable(base) == Some('v') {
            return match self.win.offered().map(str::to_owned) {
                Some(text) => self.paste_text(&text),
                None => self.win.ask_clipboard(),
            };
        }
        if let Some(files) = &mut self.files {
            let chosen = files.key(sym, held);
            return self.choose_file(chosen);
        }
        let window = self.c.bounds();
        let Some(form) = &mut self.form else { return Ok(()) };
        let before = form.extent();
        if held {
            if mods & CTRL != 0 && matches!(base, form::TAB | form::PAGE_DOWN | form::PAGE_UP) {
                form.next_tab(mods & SHIFT != 0 || base == form::PAGE_UP);
                self.mark(before);
            }
            return Ok(());
        }
        let key = if base == form::TAB && mods & SHIFT != 0 { form::BACKTAB } else { sym };
        let reply = form.key(key, typed, window);
        self.mark(before);
        self.reply(reply)
    }

    // ---- Pointer ----

    pub(crate) fn press(&mut self, b: &ButtonPressEvent) -> Result<()> {
        let (x, y) = (i32::from(b.event_x), i32::from(b.event_y));
        let mods = held(b.state);
        if matches!(b.detail, 4 | 5) {
            return self.wheel(x, y, if b.detail == 4 { -1 } else { 1 }, mods);
        }
        if !matches!(b.detail, 1 | 3) {
            return Ok(());
        }
        let (time, px, py, n) = self.click;
        let again = b.detail == 1 && b.time.wrapping_sub(time) < DOUBLE_CLICK_MS && (x - px).abs() < 4 && (y - py).abs() < 4;
        let count = if again { n % 3 + 1 } else { 1 };
        self.click = (b.time, x, y, count);
        let double = count == 2;
        if self.popup.is_some() {
            return self.popup_press(x, y);
        }
        if let Some(files) = &mut self.files {
            let chosen = files.press(x, y, double);
            return self.choose_file(chosen);
        }
        let window = self.c.bounds();
        if let Some(form) = &mut self.form {
            let before = form.extent();
            let reply = if form.press_tab(&self.c, x, y) { Reply::Stay } else { form.press(x, y, double, window) };
            self.mark(before);
            return self.reply(reply);
        }
        self.on_bar = false;
        self.notice.clear();
        self.touched = true;
        let f = self.frame;
        if b.detail == 3 {
            self.right_click(x, y)
        } else if f.slide.has(x, y) {
            self.focus = Focus::Slide;
            self.drag = Some(Drag::Tool);
            self.tool_event(PointerKind::Down, x, y, mods)
        } else if f.pane.has(x, y) {
            self.click_pane(x, y, mods)
        } else if f.notes.has(x, y) {
            self.click_notes(x, y, mods & SHIFT != 0)?;
            self.drag = Some(Drag::Text);
            self.word_click(count)
        } else {
            self.click_chrome(x, y)
        }
    }

    fn tool_event(&mut self, kind: PointerKind, x: i32, y: i32, mods: u8) -> Result<()> {
        let done = view::pointer(&mut self.s, &self.view, kind, (x, y), mods);
        self.after(done)
    }

    /// Two clicks mark the word and three the paragraph.
    fn word_click(&mut self, count: u8) -> Result<()> {
        match count {
            2 => self.command("text.selectWord", &json!({})),
            3 => self.command("text.selectParagraph", &json!({})),
            _ => Ok(()),
        }
    }

    fn click_pane(&mut self, x: i32, y: i32, mods: u8) -> Result<()> {
        let pane = self.frame.pane;
        let count = self.click.3;
        if !self.on_slides() {
            let row = (y - pane.y - 4 + self.pane_at) / ROW_H;
            let target = usize::try_from(row).ok().and_then(|r| self.masters().get(r).map(|m| m.2));
            return match target {
                Some(Target::Master { master }) => self.command("view.slideMaster", &json!({"master": master})),
                Some(Target::Layout { master, layout }) => self.command("view.slideMaster", &json!({"master": master, "layout": layout})),
                _ => Ok(()),
            };
        }
        if !self.on_tiles() {
            let Some((row, ch)) = self.outline.flow.at(x - pane.x, y - pane.y + self.pane_at) else { return Ok(()) };
            let row = &self.outline.flow.rows[row];
            let (block, at) = (row.block, (row.para, ch));
            self.outline_go(block, at, mods & SHIFT != 0)?;
            self.drag = Some(Drag::Text);
            return self.word_click(count);
        }
        let Some(d) = self.s.active() else { return Ok(()) };
        let Some(i) = self.tiles().at(x, y, d.doc.slides.len()) else { return Ok(()) };
        let id = d.doc.slides[i].id;
        let picked = d.selection.slides.contains(&id);
        self.command("text.exit", &json!({}))?;
        self.focus = Focus::Slides;
        if count == 2 && self.sorter {
            return self.act("ui:normal");
        }
        self.drag = Some(Drag::Slides(x, y, None));
        if mods & SHIFT != 0 {
            self.command("slide.selectRange", &json!({"to": i}))
        } else if mods & CTRL != 0 {
            self.command("slide.selectSlides", &json!({"ids": [id], "add": true}))
        } else if picked {
            // Several selected slides stay so, to be dragged.
            Ok(())
        } else {
            self.command("slide.go", &json!({"index": i}))
        }
    }

    fn click_notes(&mut self, x: i32, y: i32, extend: bool) -> Result<()> {
        let r = self.frame.notes;
        let Some((row, ch)) = self.notes.at(x - r.x, y - r.y + self.notes_at) else { return Ok(()) };
        let at = (self.notes.rows[row].para, ch);
        let now = self.s.active().and_then(|d| d.selection.text.as_ref()).filter(|t| t.notes).map(|t| t.anchor);
        if now.is_none() {
            self.command("text.edit", &json!({"notes": true}))?;
        }
        self.focus = Focus::Notes;
        let from = now.filter(|_| extend).unwrap_or(at);
        self.command("text.select", &json!({"anchor": [from.0, from.1], "caret": [at.0, at.1]}))
    }

    fn right_click(&mut self, x: i32, y: i32) -> Result<()> {
        let f = self.frame;
        if f.slide.has(x, y) {
            self.focus = Focus::Slide;
            self.tool_event(PointerKind::ContextClick, x, y, 0)?;
        } else if f.pane.has(x, y) && self.on_slides() {
            if self.on_tiles() {
                self.click_pane(x, y, 0)?;
                self.drag = None;
            }
        } else if !f.notes.has(x, y) {
            return Ok(());
        }
        self.context(x, y);
        Ok(())
    }

    fn wheel(&mut self, x: i32, y: i32, by: i32, mods: u8) -> Result<()> {
        if let Some(files) = &mut self.files {
            files.wheel(by > 0);
            let r = files.r;
            self.mark(r);
            return Ok(());
        }
        match (&mut self.popup, &mut self.form) {
            (Some(Popup::List { list, .. }), _) => {
                list.scroll(by as isize * 3);
                let r = list.r;
                self.mark(r);
            }
            (Some(_), _) => {}
            (None, Some(form)) => {
                form.wheel(x, y, by as isize * 3);
                let r = form.extent();
                self.mark(r);
            }
            _ if mods & CTRL != 0 && self.frame.slide.has(x, y) => {
                let step = |p: i32| if by < 0 { p * 5 / 4 } else { p * 4 / 5 };
                self.set_zoom(Some(step(self.view.percent())));
            }
            _ => {
                let place = if self.frame.pane.has(x, y) {
                    Place::Pane
                } else if self.frame.notes.has(x, y) {
                    Place::Notes
                } else if mods & SHIFT != 0 {
                    Place::Across
                } else {
                    Place::Slide
                };
                let lines = if place == Place::Slide && self.view.slack(true).0 > 0 { by * 2 } else { by };
                return self.scroll_by(place, lines);
            }
        }
        Ok(())
    }

    pub(crate) fn release(&mut self, x: i32, y: i32, state: KeyButMask) -> Result<()> {
        if let Some(drag) = self.drag.take() {
            self.touched = true;
            return self.drop_drag(drag, x, y, held(state));
        }
        if self.popup.is_some() {
            return self.popup_release(x, y);
        }
        if let Some(files) = &mut self.files {
            let chosen = files.release(x, y);
            return self.choose_file(chosen);
        }
        if let Some(form) = &mut self.form {
            let before = form.extent();
            let reply = form.release(x, y);
            let after = form.extent();
            self.mark(before.join(after));
            return self.reply(reply);
        }
        Ok(())
    }

    fn drop_drag(&mut self, drag: Drag, x: i32, y: i32, mods: u8) -> Result<()> {
        match drag {
            Drag::Tool => {
                self.tool_event(PointerKind::Up, x, y, mods)?;
                self.follow = self.s.active().is_some_and(|d| d.selection.text.is_some());
                match self.click.3 {
                    2 => self.double_click(x, y, mods),
                    3 => self.tool_event(PointerKind::TripleClick, x, y, mods),
                    _ => Ok(()),
                }
            }
            Drag::Slides(_, _, Some(gap)) => {
                let Some(d) = self.s.active() else { return Ok(()) };
                let ids = d.selection.slides.clone();
                // The gap is counted without the slides that leave their place.
                let before = d.doc.slides.iter().take(gap).filter(|s| ids.contains(&s.id)).count();
                self.command("slide.move", &json!({"ids": ids, "to": gap - before}))?;
                self.focus = Focus::Slides;
                Ok(())
            }
            Drag::Slides(..) if mods & (SHIFT | CTRL) == 0 => {
                let slides = self.s.active().map_or(0, |d| d.doc.slides.len());
                match self.tiles().at(x, y, slides) {
                    Some(i) => {
                        self.command("slide.go", &json!({"index": i}))?;
                        self.focus = Focus::Slides;
                        Ok(())
                    }
                    None => Ok(()),
                }
            }
            Drag::Bar(Place::Slide, _) => match self.slide_ahead.take() {
                Some(slide) => self.command("slide.go", &json!({"index": slide})),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// A chart opens its data; anything else is for the engine.
    fn double_click(&mut self, x: i32, y: i32, mods: u8) -> Result<()> {
        let chart = crate::dialogs::chosen(&self.s).is_some_and(|s| matches!(s.kind, ShapeKind::Chart(_)));
        if chart { self.act("ui:chartData") } else { self.tool_event(PointerKind::DoubleClick, x, y, mods) }
    }

    pub(crate) fn motion(&mut self, x: i32, y: i32, state: KeyButMask) -> Result<()> {
        if let Some(drag) = self.drag {
            return self.drag_to(drag, x, y, held(state));
        }
        let dragged = state.contains(KeyButMask::BUTTON1);
        if self.popup.is_some() {
            self.popup_motion(x, y, dragged);
        } else if let Some(files) = &mut self.files {
            if dragged {
                files.motion(x, y);
                let r = files.r;
                self.mark(r);
            }
        } else if let Some(form) = &mut self.form {
            if form.motion(x, y, dragged) {
                let r = form.extent();
                self.mark(r);
            }
        } else if !self.on_bar {
            let over = self.tool_at(x, y);
            self.point_at(over);
            // Drawing point by point and joining shapes show where the next click goes.
            if self.frame.slide.has(x, y) && self.s.tool.kind != ToolKind::Select {
                self.tool_event(PointerKind::Move, x, y, held(state))?;
            }
        }
        self.point(x, y)
    }

    fn drag_to(&mut self, drag: Drag, x: i32, y: i32, mods: u8) -> Result<()> {
        self.touched = true;
        match drag {
            Drag::Tool => {
                self.tool_event(PointerKind::Drag, x, y, mods)?;
                self.follow = self.s.active().is_some_and(|d| d.selection.text.is_some());
                Ok(())
            }
            Drag::Text if self.focus == Focus::Notes => self.click_notes(x, y, true),
            Drag::Text => {
                let pane = self.frame.pane;
                match self.outline.flow.at(x - pane.x, y - pane.y + self.pane_at) {
                    Some((row, ch)) => {
                        let row = &self.outline.flow.rows[row];
                        let (block, at) = (row.block, (row.para, ch));
                        self.outline_go(block, at, true)
                    }
                    None => Ok(()),
                }
            }
            Drag::Bar(place, grip) => {
                let to = self.dragged_to(place, if place == Place::Across { x } else { y } - grip);
                if place == Place::Slide && self.view.slack(true).0 == 0 {
                    // Slides take a while to draw, so the number says where the drag is.
                    self.slide_ahead = usize::try_from(to).ok();
                    return Ok(());
                }
                self.scroll_to(place, to)
            }
            Drag::Slides(px, py, gap) => {
                if gap.is_none() && (x - px).abs() < 5 && (y - py).abs() < 5 {
                    return Ok(());
                }
                let n = self.s.active().map_or(0, |d| d.doc.slides.len());
                let new = Some(self.tiles().gap(x, y, n));
                if new != gap {
                    self.drag = Some(Drag::Slides(px, py, new));
                    let r: R = self.frame.pane;
                    self.mark(r);
                }
                Ok(())
            }
        }
    }
}
