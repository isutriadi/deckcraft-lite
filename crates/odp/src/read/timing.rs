//! Transitions and animations.

use std::collections::HashMap;

use craft_xml::El;
use deckcraft_model::ShapeId;
use deckcraft_model::anim::{AnimClass, AnimStart, Animation, TextPiece, TextSteps, Transition};

use super::look::own_value;
use super::styles::Chain;
use crate::names::TRANSITIONS;

/// Most animations of a slide.
const MAX: usize = 10_000;

/// `0.5s`, `500ms` or `PT4S`, in milliseconds.
fn millis(s: &str) -> Option<u32> {
    let s = s.trim();
    let v = if let Some(iso) = s.strip_prefix("PT") {
        let (mut total, mut num) = (0.0, String::new());
        for c in iso.chars() {
            let each = match c {
                'H' => 3600.0,
                'M' => 60.0,
                'S' => 1.0,
                _ => {
                    num.push(if c == ',' { '.' } else { c });
                    continue;
                }
            };
            total += std::mem::take(&mut num).parse::<f64>().ok()? * each;
        }
        total * 1000.0
    } else if let Some(ms) = s.strip_suffix("ms") {
        ms.parse::<f64>().ok()?
    } else {
        s.trim_end_matches('s').parse::<f64>().ok()? * 1000.0
    };
    (v.is_finite() && (0.0..=86_400_000.0).contains(&v)).then_some(v.round() as u32)
}

pub(super) fn transition(page: &El, style: &Chain) -> Option<Transition> {
    if let Some(t) = own_value::<Transition>(page.attr("deckcraft:transition")) {
        return Some(t);
    }
    let after = (style.graphic("presentation:transition-type") == Some("automatic"))
        .then(|| style.graphic("presentation:duration").and_then(millis).unwrap_or(0));
    let root = page.child("anim:par");
    // The timeline knows how long it takes; the page's style only how fast.
    let filter = root.into_iter().flat_map(|r| r.children("anim:par")).find_map(|p| p.child("anim:transitionFilter"));
    let of = |k: &str| filter.and_then(|f| f.attr(k)).or_else(|| style.graphic(k));
    let mut t = Transition { advance_after_ms: after, ..Default::default() };
    if let Some(kind) = of("smil:type") {
        let (sub, reverse) = (of("smil:subtype").unwrap_or_default(), of("smil:direction") == Some("reverse"));
        let all = || TRANSITIONS.iter().filter(|e| e.2 == kind);
        let found = all().find(|e| e.3 == sub && e.4 == reverse).or_else(|| all().find(|e| e.3 == sub)).or_else(|| all().next());
        let (name, option) = found.map_or(("fade", "smoothly"), |e| (e.0, e.1));
        (t.kind, t.option) = (name.into(), option.into());
        t.duration_ms = filter.and_then(|f| f.attr("smil:dur")).and_then(millis).unwrap_or(match style.graphic("presentation:transition-speed") {
            Some("fast") => 500,
            Some("slow") => 2000,
            _ => 1000,
        });
    } else if after.is_none() {
        return None;
    }
    Some(t)
}

pub(super) fn animations(page: &El, ids: &HashMap<String, ShapeId>) -> Vec<Animation> {
    if let Some(list) = own_value::<Vec<Animation>>(page.attr("deckcraft:animations")) {
        let known = |a: Animation| {
            let trigger = match a.trigger {
                Some(t) => Some(*ids.get(&format!("s{t}"))?),
                None => None,
            };
            Some(Animation { shape: *ids.get(&format!("s{}", a.shape))?, trigger, ..a })
        };
        return list.into_iter().take(MAX).filter_map(known).collect();
    }
    let Some(main) = page.child("anim:par").and_then(|r| r.children("anim:seq").find(|s| s.attr("presentation:node-type") == Some("main-sequence")))
    else {
        return vec![];
    };
    let mut found = Vec::new();
    effects(main, &mut found, 0);
    found.into_iter().take(MAX).filter_map(|p| effect(p, ids)).collect()
}

fn effects<'a>(e: &'a El, out: &mut Vec<&'a El>, depth: usize) {
    for c in e.elements().filter(|_| depth < 64) {
        if c.has_attr("presentation:preset-class") { out.push(c) } else { effects(c, out, depth + 1) }
    }
}

fn effect(p: &El, ids: &HashMap<String, ShapeId>) -> Option<Animation> {
    let exit = match p.attr("presentation:preset-class")? {
        "entrance" => false,
        "exit" => true,
        // Emphasis and motion paths have no likeness that can be told from their name.
        _ => return None,
    };
    let shape = p.elements().find_map(|e| ids.get(e.attr("smil:targetElement")?).copied())?;
    let id = p.attr("presentation:preset-id").unwrap_or_default().trim_start_matches("ooo-entrance-").trim_start_matches("ooo-exit-");
    let from = match p.attr("presentation:preset-sub-type").unwrap_or_default() {
        "from-left" => "l",
        "from-top" => "t",
        "from-right" => "r",
        _ => "b",
    };
    let (effect, option) = match id {
        "appear" | "disappear" => ("appear", ""),
        "wipe" => ("wipe", from),
        "fly-in" | "fly-out" | "fly-in-slow" => ("fly", from),
        "dissolve-in" | "dissolve" => ("dissolve", ""),
        _ => ("fade", ""),
    };
    let name = match (exit, effect) {
        (false, e) => e.to_string(),
        (true, "appear") => "disappear".into(),
        (true, e) => format!("{e}Out"),
    };
    let long = p.elements().filter(|e| e.name != "anim:set").filter_map(|e| millis(e.attr("smil:dur")?)).max().unwrap_or(0);
    let by = match p.attr("anim:iterate-type") {
        Some("by-word") => Some(TextPiece::Word),
        Some("by-letter") => Some(TextPiece::Letter),
        _ => None,
    };
    let gap = p.attr("anim:iterate-interval").and_then(millis).unwrap_or(0);
    Some(Animation {
        shape,
        text_steps: by.map(|by| TextSteps::with_gap_ms(by, f64::from(gap), long)),
        class: if exit { AnimClass::Exit } else { AnimClass::Entrance },
        effect: name,
        option: option.into(),
        start: match p.attr("presentation:node-type") {
            Some("with-previous") => AnimStart::WithPrevious,
            Some("after-previous") => AnimStart::AfterPrevious,
            _ => AnimStart::OnClick,
        },
        duration_ms: long,
        delay_ms: p.attr("smil:begin").and_then(millis).unwrap_or(0),
        ..Default::default()
    })
}
