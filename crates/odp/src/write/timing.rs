//! Transitions and animations, in SMIL's terms.

use deckcraft_model::anim::{AnimClass, AnimStart, Animation, TextPiece, Transition};
use deckcraft_model::{ShapeId, Slide, find_shape};

use super::{Out, Props, num};
use crate::names::TRANSITIONS;

/// What a transition is in SMIL: `(smil:type, smil:subtype, reverse)`.
fn smil(t: &Transition) -> Option<(&'static str, &'static str, bool)> {
    let of_kind = || TRANSITIONS.iter().filter(|e| e.0 == t.kind);
    let found = of_kind().find(|e| e.1 == t.option).or_else(|| of_kind().next()).map(|e| (e.2, e.3, e.4));
    // Any other transition is a fade elsewhere.
    found.or_else(|| (!matches!(t.kind.as_str(), "none" | "" | "cut")).then_some(("fade", "crossfade", false)))
}

pub(crate) fn is_kept(a: &Animation) -> bool {
    a.trigger.is_none() && matches!(a.effect.as_str(), "appear" | "disappear" | "fade" | "fadeOut" | "wipe" | "wipeOut" | "fly" | "flyOut")
}

fn secs(ms: u32) -> String {
    format!("{}s", num(f64::from(ms) / 1000.0))
}

fn filter(a: &mut Props, (kind, sub, reverse): (&str, &str, bool)) {
    a.put("smil:type", kind);
    if !sub.is_empty() {
        a.put("smil:subtype", sub);
    }
    if reverse {
        a.put("smil:direction", "reverse");
    }
    if kind == "fade" {
        a.put("smil:fadeColor", "#000000");
    }
}

/// The page properties for how the slide comes and when it goes.
pub(super) fn page(t: &Transition, to: &mut Props) {
    if let Some(ms) = t.advance_after_ms {
        to.put("presentation:transition-type", "automatic").put("presentation:duration", format!("PT{}S", num(f64::from(ms) / 1000.0)));
    }
    if let Some(s) = smil(t) {
        let speed = match t.duration_ms {
            0..=750 => "fast",
            751..=1500 => "medium",
            _ => "slow",
        };
        to.put("presentation:transition-speed", speed);
        filter(to, s);
    }
}

/// One animation at its time within a step.
struct Placed<'a> {
    a: &'a Animation,
    /// When the ones it follows are over, in milliseconds.
    at: u32,
}

impl Out<'_> {
    pub(super) fn timing(&mut self, s: &Slide, page: &str) {
        let filter_of = s.transition.as_ref().and_then(|t| Some((smil(t)?, t.duration_ms)));
        let list: Vec<&Animation> = s
            .animations
            .iter()
            .filter(|a| matches!(a.class, AnimClass::Entrance | AnimClass::Exit) && find_shape(&s.shapes, a.shape).is_some())
            .collect();
        if filter_of.is_none() && list.is_empty() {
            return;
        }
        self.w.open("anim:par", &[("presentation:node-type", "timing-root")]);
        if let Some((f, ms)) = filter_of {
            self.w.tag("anim:par").attr("smil:begin", format!("{page}.begin")).open();
            let mut a = Props::default();
            a.put("smil:dur", secs(ms));
            filter(&mut a, f);
            self.w.raw(&a.element("anim:transitionFilter"));
            self.w.close();
        }
        self.w.open("anim:seq", &[("presentation:node-type", "main-sequence")]);
        for step in steps(&list) {
            let clicked = step.first().is_some_and(|p| p.a.start == AnimStart::OnClick);
            let begin = if clicked { "next".into() } else { format!("{page}.begin") };
            self.w.tag("anim:par").attr("smil:begin", begin).attr("smil:fill", "hold").open();
            let mut open = None;
            for p in &step {
                if open != Some(p.at) {
                    if open.is_some() {
                        self.w.close();
                    }
                    self.w.tag("anim:par").attr("smil:begin", secs(p.at)).attr("smil:fill", "hold").open();
                    open = Some(p.at);
                }
                self.effect(p.a);
            }
            if open.is_some() {
                self.w.close();
            }
            self.w.close();
        }
        self.w.close();
        self.w.close();
    }

    fn effect(&mut self, a: &Animation) {
        let out = a.class == AnimClass::Exit;
        let effect = if is_kept(a) { a.effect.trim_end_matches("Out") } else { "fade" };
        let (preset, side) = match effect {
            "appear" => ("ooo-entrance-appear", None),
            "disappear" => ("ooo-exit-disappear", None),
            "wipe" => (if out { "ooo-exit-wipe" } else { "ooo-entrance-wipe" }, Some(a.option.as_str())),
            "fly" => (if out { "ooo-exit-fly-out" } else { "ooo-entrance-fly-in" }, Some(a.option.as_str())),
            _ => (if out { "ooo-exit-fade-out" } else { "ooo-entrance-fade-in" }, None),
        };
        let from = side.map(|s| match s {
            "l" => "from-left",
            "t" => "from-top",
            "r" => "from-right",
            _ => "from-bottom",
        });
        let start = match a.start {
            AnimStart::OnClick => "on-click",
            AnimStart::WithPrevious => "with-previous",
            AnimStart::AfterPrevious => "after-previous",
        };
        // The words or letters of a text are a container of its own kind.
        let steps = a.steps();
        self.w
            .tag(if steps.is_some() { "anim:iterate" } else { "anim:par" })
            .attr("smil:begin", secs(a.delay_ms))
            .attr("smil:fill", "hold")
            .attr_opt("smil:targetElement", steps.map(|_| format!("s{}", a.shape)))
            .attr_opt("anim:sub-item", steps.map(|_| "text"))
            .attr_opt("anim:iterate-type", steps.map(|s| if s.by == TextPiece::Word { "by-word" } else { "by-letter" }))
            .attr_opt("anim:iterate-interval", steps.map(|s| format!("{}s", num(s.gap_ms(a.duration_ms) / 1000.0))))
            .attr("presentation:node-type", start)
            .attr("presentation:preset-class", if out { "exit" } else { "entrance" })
            .attr("presentation:preset-id", preset)
            .attr_opt("presentation:preset-sub-type", from)
            .open();
        if !out {
            self.show(a.shape, "0s".into(), "visible");
        }
        match effect {
            "appear" | "disappear" => {}
            "fly" => self.fly(a, from.unwrap_or_default(), out),
            _ => {
                let mut f = Props::default();
                f.put("smil:dur", secs(a.duration_ms)).put("smil:fill", "hold").put("smil:targetElement", format!("s{}", a.shape));
                match from {
                    None => f.put("smil:type", "fade").put("smil:subtype", "crossfade"),
                    Some(side) => {
                        f.put("smil:type", "barWipe");
                        f.put("smil:subtype", if matches!(side, "from-left" | "from-right") { "leftToRight" } else { "topToBottom" });
                        if matches!(side, "from-right" | "from-bottom") {
                            f.put("smil:direction", "reverse");
                        }
                        &mut f
                    }
                };
                if out {
                    f.put("smil:mode", "out");
                }
                self.w.raw(&f.element("anim:transitionFilter"));
            }
        }
        if out {
            self.show(a.shape, secs(a.duration_ms.saturating_sub(1)), "hidden");
        }
        self.w.close();
    }

    fn show(&mut self, s: ShapeId, begin: String, to: &str) {
        let tag = self.w.tag("anim:set").attr("smil:begin", begin).attr("smil:dur", "0.001s").attr("smil:fill", "hold");
        tag.attr("smil:targetElement", format!("s{s}")).attr("smil:attributeName", "visibility").attr("smil:to", to).empty();
    }

    fn fly(&mut self, a: &Animation, side: &str, out: bool) {
        let (x, y) = match side {
            "from-left" => ("0-width/2", "y"),
            "from-right" => ("1+width/2", "y"),
            "from-top" => ("x", "0-height/2"),
            _ => ("x", "1+height/2"),
        };
        for (name, away) in [("x", x), ("y", y)] {
            let values = if out { format!("{name};{away}") } else { format!("{away};{name}") };
            let tag = self.w.tag("anim:animate").attr("smil:dur", secs(a.duration_ms)).attr("smil:fill", "hold");
            let tag = tag.attr("smil:targetElement", format!("s{}", a.shape)).attr("smil:attributeName", name);
            tag.attr("smil:values", values).attr("smil:keyTimes", "0;1").empty();
        }
    }
}

/// The steps a click takes the slide through, each with what happens in it.
fn steps<'a>(list: &[&'a Animation]) -> Vec<Vec<Placed<'a>>> {
    let mut out: Vec<Vec<Placed>> = vec![];
    // When the current run starts, and when all so far is over.
    let (mut at, mut over) = (0u32, 0u32);
    for a in list {
        match a.start {
            AnimStart::OnClick => {
                out.push(vec![]);
                (at, over) = (0, 0);
            }
            AnimStart::AfterPrevious => at = over,
            AnimStart::WithPrevious => {}
        }
        if out.is_empty() {
            out.push(vec![]);
        }
        over = over.max(at.saturating_add(a.delay_ms).saturating_add(a.duration_ms));
        if let Some(step) = out.last_mut() {
            step.push(Placed { a, at });
        }
    }
    out
}
