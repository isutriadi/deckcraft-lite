//! The slide show on the whole screen. Effects of the file's animations appear at once, in their
//! order; the next picture is drawn while the current one is looked at.
use std::sync::Arc;
use std::time::{Duration, Instant};

use deckcraft_anim::{AnimState, Click, HitShape, ShowAction, ShowState, StepStamp, Timeline};
use deckcraft_model::{Presentation, ShapeId};
use deckcraft_render::{Placed, RenderOpts, ShapeState};
use x11rb::protocol::xproto::ButtonPressEvent;

use crate::Result;
use crate::app::App;
use crate::canvas::{Canvas, LIGHT, R};
use crate::effects::{Effect, WHOLE, effect, parts};
use crate::form;
use crate::lang::{fill, tr};
use crate::view::pixels;
use crate::xwin::Stage;

/// The least and the most a transition takes. Slides are looked at, not waited for.
const TIMES: (u64, u64) = (250, 500);
/// A new part of a transition every so often.
const FRAME: Duration = Duration::from_millis(30);

/// A picture of the show.
#[derive(Clone, Debug, PartialEq)]
enum Look {
    Slide { slide: usize, step: usize, stamps: Vec<StepStamp> },
    End,
}

pub(crate) struct Show {
    stage: Stage,
    doc: Arc<Presentation>,
    state: ShowState,
    /// The pictures on the screen and in store.
    shown: Option<Look>,
    ahead: Option<Look>,
    since: Instant,
    began: Instant,
    /// The slide shown before this one.
    last: Option<usize>,
    /// Slides changed so far, to vary random transitions.
    turns: usize,
    number: usize,
    blank: bool,
    /// Where the pointer was first seen, until it moves.
    pointer: Option<(i16, i16)>,
    arrow: bool,
    placed: Option<(usize, Placed)>,
    /// A link that could not be opened.
    trouble: Option<String>,
}

fn look(state: &ShowState) -> Look {
    if state.ended { Look::End } else { Look::Slide { slide: state.slide, step: state.step, stamps: state.trigger_stamps() } }
}

fn shape_state(tl: &Timeline, id: ShapeId, state: &ShowState) -> ShapeState {
    let (plays, stamps) = (state.trigger_plays(), state.trigger_stamps());
    let at = |para| tl.state_ordered(id, para, state.step, 0.0, &plays, &stamps);
    let paras = tl.paragraph_targets(id).into_iter().map(|p| (p, at(Some(p)).into())).collect();
    ShapeState { paras, ..ShapeState::from(at(None)) }
}

/// How large and where the slide is on a screen.
fn place(doc: &Presentation, w: i32, h: i32) -> (f64, R) {
    let size = doc.slide_size;
    let scale = (f64::from(w) / size.width.max(1.0)).min(f64::from(h) / size.height.max(1.0));
    let (sw, sh) = (((size.width * scale).round() as i32).clamp(1, w), ((size.height * scale).round() as i32).clamp(1, h));
    (scale, R::new((w - sw) / 2, (h - sh) / 2, sw, sh))
}

/// Finish what plays: nothing moves on its own here.
fn settle(state: &mut ShowState, doc: &Presentation) {
    state.step_done(doc);
    if state.trigger_playing() {
        let tl = ShowState::timeline(doc, state.slide);
        state.tick(&tl, 0.0);
        state.tick(&tl, 3600.0);
    }
}

impl Show {
    fn picture(&self, state: &ShowState) -> Vec<u32> {
        let (w, h) = (self.stage.w, self.stage.h);
        if state.ended {
            let mut c = Canvas::new(w, h);
            c.fill(c.bounds(), 0);
            let text = tr("End of slide show. Click to exit.");
            let x = (w - c.width(text, false)) / 2;
            c.text(x, 8, text, LIGHT);
            return c.px;
        }
        let (scale, r) = place(&self.doc, w, h);
        let animated = !self.doc.show.without_animation;
        let tl = ShowState::timeline(&self.doc, state.slide);
        let shape = |id: ShapeId| shape_state(&tl, id, state);
        let opts =
            RenderOpts { scale, size: Some((r.w as u32, r.h as u32)), state: if animated { Some(&shape) } else { None }, ..RenderOpts::default() };
        let image = deckcraft_render::render_slide(&self.doc, state.slide, &opts);
        let mut px = vec![0; (w * h) as usize];
        let mut from = pixels(&image);
        for y in r.y..r.bottom() {
            let at = (y * w + r.x) as usize;
            if let Some(row) = px.get_mut(at..at + r.w as usize) {
                row.iter_mut().zip(&mut from).for_each(|(to, p)| *to = p);
            }
        }
        px
    }

    /// The state a click leads to.
    fn after(&self) -> ShowState {
        let mut next = self.state.clone();
        next.next(&self.doc);
        settle(&mut next, &self.doc);
        next
    }

    /// The shapes under the pointer and which of all shapes can be seen.
    fn hits(&mut self, x: i32, y: i32) -> (Vec<HitShape>, Vec<ShapeId>) {
        let slide = self.state.slide;
        let placed = match self.placed.take() {
            Some(p) if p.0 == slide => p,
            _ => (slide, deckcraft_render::place_slide(&self.doc, slide)),
        };
        let (scale, r) = place(&self.doc, self.stage.w, self.stage.h);
        let at = deckcraft_geom::Point::new(f64::from(x - r.x) / scale, f64::from(y - r.y) / scale);
        let tl = ShowState::timeline(&self.doc, slide);
        let (plays, stamps) = (self.state.trigger_plays(), self.state.trigger_stamps());
        let seen = |id: ShapeId| {
            let s: AnimState = tl.state_ordered(id, None, self.state.step, 0.0, &plays, &stamps);
            self.doc.show.without_animation || s.visible && s.opacity > 0.0
        };
        let shapes = placed.1.shapes.iter().map(|s| HitShape {
            id: s.id,
            parent: s.parent,
            is_group: s.is_group,
            link: s.link.as_ref().map(|l| l.action.clone()),
            under_pointer: s.rect.contains(at),
        });
        let out = (shapes.collect(), placed.1.shapes.iter().map(|s| s.id).filter(|id| seen(*id)).collect());
        self.placed = Some(placed);
        out
    }

    /// What a click does.
    fn click(&mut self, x: i32, y: i32) -> Option<ShowAction> {
        if self.state.ended {
            return Some(ShowAction::Exit);
        }
        let (shapes, seen) = self.hits(x, y);
        let visible = |id: ShapeId| seen.contains(&id);
        let tl = ShowState::timeline(&self.doc, self.state.slide);
        let (scale, r) = place(&self.doc, self.stage.w, self.stage.h);
        let at = deckcraft_geom::Point::new(f64::from(x - r.x) / scale, f64::from(y - r.y) / scale);
        // A link in the text of the shape on top.
        let top = self.state.top(&self.doc, &tl, &shapes, &visible).and_then(|i| shapes.get(i)).map(|s| s.id);
        let link = self.placed.iter().flat_map(|p| p.1.links.iter().rev()).find(|l| l.text && Some(l.shape) == top && l.rect.contains(at));
        let click = match link.map(|l| l.link.clone()) {
            Some(link) => Click::from(self.state.follow_link(&self.doc, &link, self.last)),
            None => {
                let now = self.began.elapsed().as_secs_f64();
                self.state.click(&self.doc, &tl, &shapes, &visible, now, self.last)
            }
        };
        match click {
            Click::Show(action) => Some(action),
            Click::Exit => Some(ShowAction::Exit),
            Click::Animated => Some(ShowAction::FinishStep(0)),
            Click::Open(url) => {
                if !browse(&url) {
                    self.trouble = Some(url);
                }
                None
            }
            Click::None => None,
        }
    }

    /// Time until the slide goes on by itself.
    fn left(&self) -> Option<Duration> {
        let after = self.state.advance_after(&self.doc).filter(|_| !self.blank)?;
        Some(Duration::try_from_secs_f64(after).ok()?.saturating_sub(self.since.elapsed()))
    }
}

/// Open a web or mail address, which the engine has checked, with the system's program for it.
fn browse(url: &str) -> bool {
    let found = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("xdg-open").is_file()));
    if found {
        let url = url.to_owned();
        std::thread::spawn(move || std::process::Command::new("xdg-open").arg(url).status());
    }
    found
}

impl App {
    pub(crate) fn start_show(&mut self, from: usize, only_shown: bool) -> Result<()> {
        let Some(doc) = self.s.active().map(|d| d.doc.clone()) else { return Ok(()) };
        let state = if only_shown { ShowState::new(&doc) } else { ShowState::start_at(&doc, from) };
        if doc.slides.is_empty() || state.ended {
            self.say("There are no slides to show");
            return Ok(());
        }
        let stage = self.win.open_stage()?;
        let now = Instant::now();
        let mut show = Show {
            stage,
            doc,
            state,
            shown: None,
            ahead: None,
            since: now,
            began: now,
            last: None,
            turns: 0,
            number: 0,
            blank: false,
            pointer: None,
            arrow: false,
            placed: None,
            trouble: None,
        };
        settle(&mut show.state, &show.doc);
        self.show = Some(show);
        self.bring(Effect::Cut, TIMES.0)
    }

    fn stop_show(&mut self) -> Result<()> {
        let Some(show) = self.show.take() else { return Ok(()) };
        self.win.close_stage(&show.stage)?;
        // Go on editing at the slide that was shown last.
        let at = serde_json::json!({"index": show.state.slide});
        if self.s.active().is_some_and(|d| d.selection.slide != show.state.slide) {
            self.command("slide.go", &at)?;
        }
        if let Some(url) = show.trouble {
            self.say(&fill(tr("Could not open {0}"), &[&url]));
        }
        self.touched = true;
        Ok(())
    }

    /// Have a picture ready on the server.
    fn prepare(&self, show: &mut Show, state: &ShowState) -> Result<()> {
        let want = look(state);
        if show.ahead.as_ref() != Some(&want) {
            show.ahead = None;
            self.win.prepare(&show.stage, 0, &show.picture(state))?;
            show.ahead = Some(want);
        }
        Ok(())
    }

    /// Put the show's current picture on the screen.
    fn bring(&mut self, effect: Effect, time: u64) -> Result<()> {
        let Some(mut show) = self.show.take() else { return Ok(()) };
        if show.shown.as_ref() == Some(&look(&show.state)) {
            self.win.repaint_stage(&show.stage)?;
        } else {
            let state = show.state.clone();
            self.prepare(&mut show, &state)?;
            let (start, mut at) = (Instant::now(), 0);
            while effect != Effect::Cut && at < WHOLE {
                let frame = Instant::now();
                let to =
                    (start.elapsed().as_millis() as i64 * i64::from(WHOLE) / time.max(1) as i64).clamp(i64::from(at) + 1, i64::from(WHOLE)) as i32;
                self.win.show_parts(&show.stage, &parts(&effect, (show.stage.w, show.stage.h), (at, to)))?;
                at = to;
                std::thread::sleep(FRAME.saturating_sub(frame.elapsed()));
            }
            self.win.turn(&mut show.stage)?;
            std::mem::swap(&mut show.shown, &mut show.ahead);
        }
        show.blank = false;
        show.since = Instant::now();
        self.show = Some(show);
        Ok(())
    }

    fn show_did(&mut self, action: ShowAction, from: usize) -> Result<()> {
        if action == ShowAction::Exit {
            return self.stop_show();
        }
        let Some(show) = &mut self.show else { return Ok(()) };
        settle(&mut show.state, &show.doc);
        let (mut kind, mut time) = (Effect::Cut, TIMES.0);
        if let ShowAction::Slide(to) = action {
            show.last = Some(from);
            show.turns += 1;
            let transition = show.doc.slides.get(to).and_then(|s| s.transition.as_ref());
            if let Some(t) = transition.filter(|_| !show.state.backward) {
                kind = effect(&t.kind, &t.option, show.turns);
                time = u64::from(t.duration_ms).clamp(TIMES.0, TIMES.1);
            }
        }
        self.bring(kind, time)
    }

    fn show_step(&mut self, step: impl FnOnce(&mut ShowState, &Presentation) -> ShowAction) -> Result<()> {
        let Some(show) = &mut self.show else { return Ok(()) };
        let from = show.state.slide;
        let action = step(&mut show.state, &show.doc);
        self.show_did(action, from)
    }

    pub(crate) fn show_key(&mut self, sym: u32, base: u32) -> Result<()> {
        let Some(show) = &mut self.show else { return Ok(()) };
        let number = std::mem::take(&mut show.number);
        let digit = crate::app::printable(sym).and_then(|c| c.to_digit(10));
        if let Some(d) = digit {
            show.number = (number * 10 + d as usize).min(9999);
            return Ok(());
        }
        if show.blank && base != form::ESCAPE {
            // Any key brings the slide back.
            return self.bring(Effect::Cut, TIMES.0);
        }
        match base {
            form::ESCAPE | 0x2d => self.stop_show(),
            form::ENTER | form::PAD_ENTER if number > 0 => self.show_step(|s, doc| s.goto(doc, number - 1)),
            form::RIGHT | form::DOWN | form::PAGE_DOWN | form::ENTER | form::PAD_ENTER | 0x20 | 0x6e => self.show_step(ShowState::next),
            form::LEFT | form::UP | form::PAGE_UP | form::BACKSPACE | 0x70 => self.show_step(ShowState::prev),
            form::HOME => self.show_step(|s, doc| s.first_index(doc).map_or(ShowAction::None, |i| s.goto(doc, i))),
            form::END => self.show_step(|s, doc| s.last_index(doc).map_or(ShowAction::None, |i| s.goto(doc, i))),
            0x62 | 0x2e | 0x77 | 0x2c => {
                show.blank = true;
                self.win.blank_stage(&show.stage, matches!(base, 0x77 | 0x2c))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn show_press(&mut self, b: &ButtonPressEvent) -> Result<()> {
        let Some(show) = &mut self.show else { return Ok(()) };
        if show.blank {
            return self.bring(Effect::Cut, TIMES.0);
        }
        match b.detail {
            1 => {
                let from = show.state.slide;
                match show.click(b.event_x.into(), b.event_y.into()) {
                    Some(action) => self.show_did(action, from),
                    None => Ok(()),
                }
            }
            5 => self.show_step(ShowState::next),
            3 | 4 => self.show_step(ShowState::prev),
            _ => Ok(()),
        }
    }

    pub(crate) fn show_motion(&mut self, x: i16, y: i16) -> Result<()> {
        let Some(show) = self.show.as_mut().filter(|s| !s.arrow) else { return Ok(()) };
        let (px, py) = *show.pointer.get_or_insert((x, y));
        if x.abs_diff(px) + y.abs_diff(py) > 4 {
            show.arrow = true;
            self.win.stage_arrow(&show.stage)?;
        }
        Ok(())
    }

    pub(crate) fn show_expose(&self) -> Result<()> {
        let Some(show) = &self.show else { return Ok(()) };
        self.win.focus_stage(&show.stage)?;
        if show.blank { Ok(()) } else { self.win.repaint_stage(&show.stage) }
    }

    pub(crate) fn on_stage(&self, window: u32) -> bool {
        self.show.as_ref().is_some_and(|s| crate::xwin::Window::is_stage(&s.stage, window))
    }

    /// How long the show can wait for the next event; nothing when it need not wake up at all.
    pub(crate) fn show_wait(&self) -> Option<Duration> {
        self.show.as_ref().and_then(Show::left)
    }

    /// Between events: draw the next picture, and go on when the slide's time is over.
    pub(crate) fn show_idle(&mut self) -> Result<()> {
        if let Some(mut show) = self.show.take() {
            let next = show.after();
            let done = self.prepare(&mut show, &next);
            self.show = Some(show);
            done?;
        }
        if self.show_wait().is_some_and(|d| d.is_zero()) { self.show_step(ShowState::next) } else { Ok(()) }
    }

    /// The next picture is not ready yet.
    pub(crate) fn show_busy(&self) -> bool {
        self.show.as_ref().is_some_and(|s| s.ahead != Some(look(&s.after())))
    }
}
