//! Effects that take the words or letters of a text one after another (`p:iterate`, ISO/IEC 29500-1
//! §19.5.51). The shared reader and writer (`craft-pptx`) have no such element, so it is read from
//! the slides and put into them here.

use craft_xml::{El, Local, value};
use deckcraft_model::anim::{AnimClass, Animation, TextBuild, TextPiece, TextSteps};
use deckcraft_model::{Shape, ShapeKind, Slide};

/// An effect of the file's timing tree.
struct Effect {
    shape: u32,
    group: String,
    class: AnimClass,
    preset: Option<u32>,
    paragraph: Option<u32>,
    /// The pieces, and the time between them: a share of the duration, or milliseconds.
    steps: Option<(TextPiece, Gap)>,
    used: bool,
}

#[derive(Clone, Copy)]
enum Gap {
    Share(f64),
    Millis(f64),
}

fn collect(e: &El, out: &mut Vec<Effect>, depth: usize) {
    if depth > 64 || out.len() > 10_000 {
        return;
    }
    for c in e.elements() {
        if !(c.is(Local("cTn")) && c.attr_local("presetClass").is_some()) {
            collect(c, out, depth + 1);
            continue;
        }
        let number = |e: &El, name: &str| e.attr_local(name).and_then(value::to_u32_lossy);
        let Some(target) = c.find(Local("spTgt")) else { continue };
        let Some(shape) = number(target, "spid") else { continue };
        let steps = c.child(Local("iterate")).and_then(|i| {
            let by = match i.attr_local("type")? {
                "wd" => TextPiece::Word,
                "lt" => TextPiece::Letter,
                _ => return None,
            };
            let val = |name| i.child(Local(name)).and_then(|g| g.attr_local("val")).and_then(value::to_f64).filter(|v| *v >= 0.0);
            let gap = val("tmPct").map(|v| Gap::Share(v / 100_000.0)).or_else(|| val("tmAbs").map(Gap::Millis));
            Some((by, gap.unwrap_or(Gap::Share(0.1))))
        });
        out.push(Effect {
            shape,
            group: c.attr_local("grpId").unwrap_or("0").to_owned(),
            class: AnimClass::from_xml(c.attr_local("presetClass").unwrap_or("entr")),
            preset: number(c, "presetID"),
            paragraph: target.path(&[Local("txEl"), Local("pRg")]).and_then(|p| number(p, "st")),
            steps,
            used: false,
        });
    }
}

/// Take the pieces of the texts from a slide's `p:timing`.
pub(crate) fn read(timing: &El, slide: &mut Slide) {
    let mut effects = Vec::new();
    collect(timing, &mut effects, 0);
    if effects.iter().all(|e| e.steps.is_none()) {
        return;
    }
    for a in &mut slide.animations {
        let build = a.text_build == TextBuild::ByParagraph;
        let mine = |e: &Effect| {
            !e.used
                && e.shape == a.shape.0
                && e.class == a.class
                && e.preset == a.preset_id
                && (if build { e.paragraph.is_some() } else { e.paragraph == a.paragraph })
        };
        let Some(first) = effects.iter().position(mine) else { continue };
        let (steps, group) = (effects[first].steps, effects[first].group.clone());
        for e in effects.iter_mut().skip(first).take(if build { usize::MAX } else { 1 }) {
            e.used |= e.shape == a.shape.0 && e.group == group;
        }
        a.text_steps = steps.map(|(by, gap)| match gap {
            Gap::Share(gap) => TextSteps { by, gap },
            Gap::Millis(ms) => TextSteps::with_gap_ms(by, ms, a.duration_ms),
        });
    }
}

/// The effects of a slide that take their text in pieces: shape id in the file, build group,
/// paragraph and element.
pub(crate) type Kept = Vec<(u32, u32, Option<u32>, String)>;

fn element(a: &Animation, steps: TextSteps) -> String {
    let kind = if steps.by == TextPiece::Word { "wd" } else { "lt" };
    let gap = if a.duration_ms > 1 {
        format!(r#"<p:tmPct val="{}"/>"#, (steps.gap_ms(100_000)).round())
    } else {
        format!(r#"<p:tmAbs val="{}"/>"#, steps.gap_ms(a.duration_ms).round())
    };
    format!(r#"<p:iterate type="{kind}">{gap}</p:iterate>"#)
}

/// What [`write`] has to put into the file of `slide`.
pub(crate) fn kept(slide: &Slide) -> Kept {
    if slide.animations.iter().all(|a| a.steps().is_none()) {
        return Kept::new();
    }
    let mut shapes: std::collections::HashMap<u32, (u32, &Shape)> = std::collections::HashMap::new();
    crate::assign_spids(&slide.shapes, |spid, s| {
        shapes.entry(s.id.0).or_insert((spid, s));
    });
    let mut out = Kept::new();
    // Effects of a shape count up in `grpId`, but for the paragraphs of one build, as the writer does it.
    let mut groups: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut last: Option<(&Animation, u32)> = None;
    for a in &slide.animations {
        let Some(&(spid, shape)) = shapes.get(&a.shape.0) else { continue };
        let on_paragraph = a.paragraph.is_some() && a.text_build != TextBuild::ByParagraph;
        let on_paragraph = on_paragraph && matches!(shape.kind, ShapeKind::Shape) && shape.text.is_some();
        let joined = last.filter(|(l, _)| on_paragraph && l.shape == a.shape && l.class == a.class && l.trigger == a.trigger);
        let group = joined.map(|l| l.1).unwrap_or_else(|| {
            let next = groups.entry(spid).or_insert(0);
            *next += 1;
            *next - 1
        });
        last = on_paragraph.then_some((a, group));
        if let Some(steps) = a.steps().filter(|_| shape.text.as_ref().is_some_and(|t| !t.is_empty())) {
            out.push((spid, group, a.paragraph.filter(|_| on_paragraph), element(a, steps)));
        }
    }
    out
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag.get(at..)?.split('"').next()
}

/// Put the elements into a slide that the shared writer wrote.
pub(crate) fn write(xml: &[u8], kept: &Kept) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(xml) else { return xml.to_vec() };
    let mut out = String::with_capacity(text.len() + kept.len() * 80);
    let mut rest = text;
    while let Some(at) = rest.find(" presetID=\"") {
        let node = &rest[at..];
        let Some(end) = node.find('>') else { break };
        // The next effect starts after this one's target.
        let own = node.get(end..).and_then(|n| n.find(" presetID=\"")).map_or(node, |n| &node[..end + n]);
        let number = |tag: Option<&str>, name| tag.and_then(|t| attr(t, name)).and_then(|v| v.parse::<u32>().ok());
        let target = own.find("<p:spTgt ").map(|t| &own[t..]);
        let shape = number(target, "spid");
        let paragraph = target.and_then(|t| t.split("</p:tgtEl>").next()).and_then(|t| t.find("<p:pRg ").map(|p| &t[p..]));
        let paragraph = number(paragraph, "st");
        let group = number(node.get(..end), "grpId");
        let found = kept.iter().find(|k| Some(k.0) == shape && Some(k.1) == group && (k.2.is_none() || k.2 == paragraph));
        let children = own.find("<p:childTnLst>");
        let cut = at + children.unwrap_or(end);
        out.push_str(&rest[..cut]);
        if let (Some(k), true) = (found, children.is_some()) {
            out.push_str(&k.3);
        }
        rest = &rest[cut..];
    }
    out.push_str(rest);
    out.into_bytes()
}
