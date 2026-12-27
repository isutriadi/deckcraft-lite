//! Words and letters that enter one after another (`p:iterate`) survive saving, and only on the
//! effects that have them.

use std::io::{Cursor, Read, Write};

use deckcraft_geom::Xfrm;
use deckcraft_model::anim::{AnimClass, Animation, TextBuild, TextPiece, TextSteps};
use deckcraft_model::text::TextBody;
use deckcraft_model::{Presentation, Shape, ShapeId, defaults};

fn deck(animations: impl Fn(ShapeId, ShapeId) -> Vec<Animation>) -> Presentation {
    let mut p = defaults::new_presentation(None);
    let ids = [(); 2].map(|()| ShapeId(p.alloc_id().expect("id")));
    let slide = std::sync::Arc::make_mut(&mut p.slides[0]);
    slide.shapes = ids
        .map(|id| Shape {
            id,
            text_box: true,
            xfrm: Some(Xfrm::new(10.0, 10.0, 300.0, 100.0)),
            text: Some(TextBody::from_text("One two\nThree four")),
            ..Default::default()
        })
        .into();
    slide.animations = animations(ids[0], ids[1]);
    p
}

fn again(p: &Presentation) -> Vec<Animation> {
    deckcraft_pptx::import(&deckcraft_pptx::export(p).expect("export")).expect("import").slides[0].animations.clone()
}

fn steps(by: TextPiece, gap: f64) -> Option<TextSteps> {
    Some(TextSteps { by, gap })
}

#[test]
fn each_effect_keeps_its_own_pieces() {
    let p = deck(|a, b| {
        let fade = Animation { effect: "fade".into(), duration_ms: 500, ..Default::default() };
        vec![
            Animation { shape: a, text_steps: steps(TextPiece::Letter, 0.1), ..fade.clone() },
            Animation { shape: b, text_steps: steps(TextPiece::Word, 0.25), text_build: TextBuild::ByParagraph, ..fade.clone() },
            Animation { shape: a, class: AnimClass::Emphasis, effect: "pulse".into(), ..fade.clone() },
            Animation { shape: b, class: AnimClass::Exit, effect: "fadeOut".into(), text_steps: steps(TextPiece::Letter, 0.5), ..fade.clone() },
        ]
    });
    let (was, now) = (&p.slides[0].animations, again(&p));
    let told = |all: &[Animation]| all.iter().map(|a| (a.effect.clone(), a.text_build, a.text_steps)).collect::<Vec<_>>();
    assert_eq!(told(&now), told(was));
}

#[test]
fn paragraphs_and_effects_without_a_duration_keep_theirs() {
    let p = deck(|a, _| {
        let appear = Animation { shape: a, effect: "appear".into(), duration_ms: 1, ..Default::default() };
        vec![
            Animation { paragraph: Some(1), text_steps: Some(TextSteps::with_gap_ms(TextPiece::Letter, 80.0, 1)), ..appear.clone() },
            Animation { paragraph: Some(0), ..appear },
        ]
    });
    let now = again(&p);
    let [first, second] = &now[..] else { panic!("{now:?}") };
    let gap = first.text_steps.map(|s| (s.by, s.gap_ms(first.duration_ms).round()));
    assert_eq!((first.paragraph, gap), (Some(1), Some((TextPiece::Letter, 80.0))));
    assert_eq!((second.paragraph, second.text_steps), (Some(0), None));
}

#[test]
fn odd_pieces_in_a_file_do_not_break_it() {
    let p = deck(|a, _| {
        vec![Animation { shape: a, effect: "fade".into(), duration_ms: 500, text_steps: steps(TextPiece::Letter, 0.1), ..Default::default() }]
    });
    let bytes = deckcraft_pptx::export(&p).expect("export");
    for (from, to) in [(r#"val="10000""#, r#"val="1e999""#), (r#"val="10000""#, r#"val="-5""#), (r#"type="lt""#, r#"type="el""#)] {
        let mut z = zip::ZipArchive::new(Cursor::new(&bytes)).expect("zip");
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..z.len() {
            let mut f = z.by_index(i).expect("entry");
            let (name, mut d) = (f.name().to_owned(), Vec::new());
            f.read_to_end(&mut d).expect("read");
            if name == "ppt/slides/slide1.xml" {
                let xml = String::from_utf8(d).expect("utf8");
                assert!(xml.contains(from), "{xml}");
                d = xml.replace(from, to).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
            out.write_all(&d).expect("write");
        }
        let q = deckcraft_pptx::import(&out.finish().expect("finish").into_inner()).expect("import");
        let [a] = &q.slides[0].animations[..] else { panic!() };
        assert!(a.text_steps.is_none_or(|s| s.gap.is_finite() && s.gap >= 0.0), "{to}: {:?}", a.text_steps);
    }
}
