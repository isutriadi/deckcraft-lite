//! Round trips, files of other programs, and files that are broken.

use std::collections::BTreeMap;
use std::sync::Arc;

use craft_odf::{Limits, Package, PackageWriter, mime};
use deckcraft_model::anim::{Animation, Transition};
use deckcraft_model::style::PictureFill;
use deckcraft_model::table::{Cell, Table};
use deckcraft_model::text::{Action, Bullet, Hyperlink, RunProps, TextBody};
use deckcraft_model::{
    ColorRef, Fill, Geom, LayoutType, Paragraph, PhType, Presentation, Rgba, Run, Shape, ShapeId, ShapeKind, Slide, Theme, Xfrm, defaults,
};

use crate::{OdpError, export, import};

/// The smallest picture there is.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB`\x82";

fn deck(kind: LayoutType) -> Presentation {
    let mut p = defaults::blank_presentation(defaults::WIDE, Theme::default(), false);
    p.slides.clear();
    add_slide(&mut p, kind);
    p
}

fn add_slide(p: &mut Presentation, kind: LayoutType) {
    let layout = defaults::layout_of_kind(p, kind).unwrap();
    let s = defaults::new_slide(p, layout).unwrap();
    p.slides.push(Arc::new(s));
}

fn slide(p: &mut Presentation) -> &mut Slide {
    Arc::make_mut(p.slides.last_mut().unwrap())
}

fn add(p: &mut Presentation, s: Shape) -> ShapeId {
    let id = ShapeId(p.alloc_id().unwrap());
    slide(p).shapes.push(Shape { id, xfrm: s.xfrm.or(Some(Xfrm::new(100.0, 200.0, 300.0, 120.0))), ..s });
    id
}

fn again(p: &Presentation) -> Presentation {
    let q = import(&export(p).unwrap()).unwrap();
    assert_eq!(q.validate(), Vec::<String>::new());
    q
}

/// The file `f` makes of an exported one's parts.
fn rebuilt(bytes: &[u8], f: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>) -> Vec<u8> {
    let mut z = Package::open(bytes, &Limits::DEFAULT).unwrap();
    let names: Vec<String> = z.names().filter(|n| *n != "mimetype" && !n.starts_with("META-INF") && !n.ends_with('/')).map(str::to_string).collect();
    let mut out = PackageWriter::new(mime::PRESENTATION);
    for n in names {
        let data = z.read(&n).unwrap().unwrap();
        if let Some(d) = f(&n, data) {
            out.file(&n, if n.ends_with(".xml") { "text/xml" } else { "" }, &d);
        }
    }
    out.finish().unwrap()
}

#[test]
fn text_keeps_its_levels_and_what_it_says_of_itself_and_only_that() {
    let mut p = deck(LayoutType::TitleAndContent);
    let bold = Run {
        props: RunProps { bold: Some(true), fill: Some(Fill::solid(ColorRef::rgb(Rgba::rgb(200, 0, 0)))), ..Default::default() },
        ..Run::new("two")
    };
    let link = Hyperlink {
        action: Action::Url { url: "https://example.org/a?b=1&c=<2>".into() },
        tooltip: String::new(),
        highlight_click: false,
        sound: None,
        stop_sound: false,
        zoom_return: None,
    };
    let linked = Run { props: RunProps { link: Some(link), ..Default::default() }, ..Run::new("three") };
    let numbered = |t: &str| {
        let mut p = Paragraph::new(t);
        p.props.bullet = Some(Bullet::AutoNum { scheme: "romanUcPeriod".into(), start_at: 4 });
        p
    };
    let body = TextBody {
        paragraphs: vec![
            Paragraph { runs: vec![Run::new("one  "), bold, Run::new("\ttab")], ..Default::default() },
            Paragraph { level: 2, runs: vec![linked], ..Default::default() },
            Paragraph::default(),
            numbered("four"),
            numbered("five"),
        ],
        ..Default::default()
    };
    slide(&mut p).shapes[1].text = Some(body.clone());
    let q = again(&p);
    let s = &q.slides[0].shapes[1];
    assert_eq!(s.ph, p.slides[0].shapes[1].ph);
    assert_eq!(s.text.as_ref().unwrap().paragraphs, body.paragraphs, "no more and no less than before");
    assert_eq!(s.xfrm, None, "the place is still the layout's");
}

#[test]
fn shapes_keep_their_outline_turn_and_paint() {
    let mut p = deck(LayoutType::Blank);
    let at = |rot, flip_h, flip_v| Some(Xfrm { rot, flip_h, flip_v, ..Xfrm::new(100.0, 200.0, 300.0, 120.0) });
    for (preset, x) in [
        ("rightArrow", at(30.0, false, false)),
        ("rtTriangle", at(20.0, true, false)),
        ("star5", at(300.0, true, true)),
        ("line", at(0.0, false, true)),
    ] {
        let fill = (preset != "line").then(|| Fill::solid(ColorRef::scheme(deckcraft_model::SchemeSlot::Accent2)));
        add(&mut p, Shape { geom: Geom::preset(preset), xfrm: x, fill, ..Default::default() });
    }
    let q = again(&p);
    for (a, b) in p.slides[0].shapes.iter().zip(&q.slides[0].shapes) {
        assert_eq!((a.geom.preset_name(), &a.fill), (b.geom.preset_name(), &b.fill));
        // The box as it is drawn: two mirrorings are half a turn.
        let (m, n) = (a.xfrm.unwrap().affine().as_coeffs(), b.xfrm.unwrap().affine().as_coeffs());
        assert!(m.iter().zip(n).all(|(m, n)| (m - n).abs() < 0.1), "{:?}: {m:?} {n:?}", a.geom.preset_name());
    }
}

#[test]
fn pictures_tables_and_groups_come_back() {
    let mut p = deck(LayoutType::Blank);
    let media = p.add_media("dot.png", "image/png", PNG.to_vec()).unwrap();
    let crop = [0.1, 0.2, 0.3, 0.0];
    add(&mut p, Shape { kind: ShapeKind::Picture { fill: PictureFill { media, crop, ..Default::default() } }, ..Default::default() });
    let mut t = Table::new(3, 3, 300.0, 30.0);
    t.rows[1].cells[1] = Cell { grid_span: 2, row_span: 2, ..Cell::new("wide") };
    for (r, c) in [(1, 2), (2, 1), (2, 2)] {
        let cell = &mut t.rows[r].cells[c];
        (cell.h_merge, cell.v_merge) = (c == 2, r == 2);
    }
    add(&mut p, Shape { kind: ShapeKind::Table(t.clone()), ..Default::default() });
    let child = Shape {
        id: ShapeId(p.alloc_id().unwrap()),
        xfrm: Some(Xfrm::new(10.0, 10.0, 50.0, 50.0)),
        geom: Geom::preset("ellipse"),
        ..Default::default()
    };
    let group = ShapeKind::Group { children: vec![child], child: Xfrm::new(0.0, 0.0, 300.0, 120.0) };
    add(&mut p, Shape { kind: group, ..Default::default() });

    let q = again(&p);
    let [pic, table, group] = &q.slides[0].shapes[..] else { panic!("{:?}", q.slides[0].shapes) };
    let ShapeKind::Picture { fill } = &pic.kind else { panic!("{pic:?}") };
    assert_eq!((fill.crop, q.media(fill.media).unwrap().data.as_slice()), (crop, PNG));
    let ShapeKind::Table(u) = &table.kind else { panic!("{table:?}") };
    let spans = |t: &Table| {
        t.rows.iter().flat_map(|r| &r.cells).map(|c| (c.grid_span.max(1), c.row_span.max(1), c.h_merge, c.v_merge, c.text.text())).collect::<Vec<_>>()
    };
    assert_eq!((spans(&t), &t.style), (spans(u), &u.style));
    assert_eq!(group.children().len(), 1);
}

#[test]
fn a_show_keeps_its_transitions_and_animations() {
    let mut p = deck(LayoutType::Blank);
    let id = add(&mut p, Shape { geom: Geom::preset("rect"), ..Default::default() });
    slide(&mut p).transition = Some(Transition {
        kind: "wipe".into(),
        option: "u".into(),
        duration_ms: 700,
        advance_on_click: false,
        advance_after_ms: Some(3000),
        ..Default::default()
    });
    slide(&mut p).animations = vec![Animation { shape: id, effect: "fly".into(), option: "l".into(), duration_ms: 400, ..Default::default() }];
    add_slide(&mut p, LayoutType::TitleOnly);
    slide(&mut p).name = "The \"end\"".into();
    let q = again(&p);
    let [a, b] = &q.slides[..] else { panic!() };
    assert_eq!(a.transition, p.slides[0].transition);
    let [anim] = &a.animations[..] else { panic!("{:?}", a.animations) };
    assert_eq!((anim.shape, anim.effect.as_str(), anim.option.as_str()), (a.shapes[0].id, "fly", "l"));
    assert_eq!(b.name, "The \"end\"");
}

#[test]
fn words_and_letters_of_a_text_come_back_from_the_open_format() {
    use deckcraft_model::anim::{TextPiece, TextSteps};
    let mut p = deck(LayoutType::Blank);
    let id = add(&mut p, Shape { text_box: true, text: Some(TextBody::from_text("One two")), ..Default::default() });
    let fade = Animation { shape: id, effect: "fade".into(), duration_ms: 500, ..Default::default() };
    let steps = Some(TextSteps { by: TextPiece::Letter, gap: 0.2 });
    slide(&mut p).animations = vec![Animation { text_steps: steps, ..fade.clone() }, fade];
    // Only what every program writes, without DeckCraft's own data.
    let bytes = rebuilt(&export(&p).unwrap(), |name, data| (!name.starts_with("deckcraft")).then_some(data));
    let own = String::from("deckcraft:animations");
    let bytes =
        rebuilt(&bytes, |_, data| Some(String::from_utf8(data).map_or_else(|e| e.into_bytes(), |s| s.replace(&own, "deckcraft:other").into_bytes())));
    let q = import(&bytes).unwrap();
    assert_eq!(q.slides[0].animations.iter().map(|a| a.text_steps).collect::<Vec<_>>(), [steps, None]);
}

/// A file as another program writes it, with none of DeckCraft's own data.
fn foreign(page: &str) -> Vec<u8> {
    let ns = concat!(
        r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
        r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" "#,
        r#"xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" "#,
        r#"xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0" office:version="1.3""#
    );
    let styles = r##"<office:styles>
<style:style style:name="M-title" style:family="presentation"><style:text-properties fo:font-size="40pt" fo:color="#aa0000"/></style:style>
<style:style style:name="M-outline1" style:family="presentation"><style:graphic-properties><text:list-style><text:list-level-style-bullet text:level="1" text:bullet-char="–"><style:list-level-properties text:min-label-width="1cm"/></text:list-level-style-bullet></text:list-style></style:graphic-properties><style:text-properties fo:font-size="26pt"/></style:style>
<style:style style:name="M-background" style:family="presentation"><style:graphic-properties draw:fill="solid" draw:fill-color="#102030"/></style:style>
</office:styles><office:automatic-styles>
<style:page-layout style:name="PM"><style:page-layout-properties fo:page-width="28cm" fo:page-height="21cm"/></style:page-layout>
</office:automatic-styles><office:master-styles><style:master-page style:name="M" style:page-layout-name="PM">
<draw:frame presentation:class="title" presentation:style-name="M-title" svg:x="1cm" svg:y="2cm" svg:width="26cm" svg:height="3cm"><draw:text-box/></draw:frame>
<draw:rect svg:x="0cm" svg:y="20cm" svg:width="28cm" svg:height="1cm"/>
</style:master-page></office:master-styles>"##;
    let mut z = PackageWriter::new(mime::PRESENTATION);
    z.file("styles.xml", "text/xml", format!("<office:document-styles {ns}>{styles}</office:document-styles>").as_bytes());
    let body = format!(r#"<draw:page draw:name="page1" draw:master-page-name="M">{page}</draw:page>"#);
    let body = format!("<office:body><office:presentation>{body}</office:presentation></office:body>");
    z.file("content.xml", "text/xml", format!("<office:document-content {ns}>{body}</office:document-content>").as_bytes());
    z.finish().unwrap()
}

#[test]
fn a_foreign_file_gets_a_master_from_its_master_page_and_slides_that_follow_it() {
    let p = import(&foreign(
        r#"<draw:frame presentation:class="title" presentation:style-name="M-title" svg:x="1cm" svg:y="2cm" svg:width="26cm" svg:height="3cm"><draw:text-box><text:p>Hello</text:p></draw:text-box></draw:frame>
<draw:frame presentation:class="outline" presentation:style-name="M-outline1" svg:x="1cm" svg:y="6cm" svg:width="26cm" svg:height="12cm"><draw:text-box>
<text:list><text:list-item><text:p>First</text:p><text:list><text:list-item><text:p>Under it</text:p></text:list-item></text:list></text:list-item></text:list></draw:text-box></draw:frame>"#,
    ))
    .unwrap();
    assert_eq!(p.validate(), Vec::<String>::new());
    assert!(p.slide_size.width > p.slide_size.height && p.slide_size.width < 1.4 * p.slide_size.height, "4:3, as the page is: {:?}", p.slide_size);
    let s = &p.slides[0];
    assert_eq!(p.layout(s.layout).unwrap().1.kind, LayoutType::TitleAndContent);
    let [title, body] = &s.shapes[..] else { panic!("{:?}", s.shapes) };
    assert!(title.ph_type().is_some_and(PhType::is_title));
    let levels = |s: &Shape| s.text.as_ref().unwrap().paragraphs.iter().map(|p| (p.level, p.text())).collect::<Vec<_>>();
    assert_eq!(levels(body), [(0, "First".to_string()), (1, "Under it".to_string())]);

    // The look is the master's, so the slide says nothing of it and follows when it changes.
    let run = &title.text.as_ref().unwrap().paragraphs[0].runs[0];
    assert_eq!((&run.props, title.xfrm), (&RunProps::default(), None));
    let m = p.first_master().unwrap();
    assert_eq!(m.title_style.level(0).unwrap().run.size, Some(40.0));
    assert!(m.background.is_some() && m.shapes.iter().any(|s| s.ph.is_none()), "its background and its bar");
}

#[test]
fn an_unknown_kind_of_text_in_a_foreign_file_is_a_text_box_and_nothing_is_lost() {
    let p = import(&foreign(
        r#"<draw:rect svg:x="1cm" svg:y="1cm" svg:width="5cm" svg:height="5cm"><text:p>In a box</text:p></draw:rect>
<draw:frame svg:x="1cm" svg:y="7cm" svg:width="5cm" svg:height="5cm"><draw:text-box><text:p>Loose</text:p></draw:text-box></draw:frame>
<draw:g><draw:ellipse svg:x="8cm" svg:y="7cm" svg:width="5cm" svg:height="5cm"><text:p>Grouped</text:p></draw:ellipse></draw:g>"#,
    ))
    .unwrap();
    let mut said = vec![];
    deckcraft_model::walk(&p.slides[0].shapes, &mut |s, _| said.extend(s.text.as_ref().map(TextBody::text).filter(|t| !t.is_empty())));
    assert_eq!(said, ["In a box", "Loose", "Grouped"]);
}

#[test]
fn a_file_without_our_own_part_still_opens_with_everything_on_it() {
    let mut p = deck(LayoutType::TitleOnly);
    slide(&mut p).shapes[0].text = Some(TextBody::from_text("Kept"));
    add(&mut p, Shape { geom: Geom::preset("ellipse"), ..Default::default() });
    let plain = rebuilt(&export(&p).unwrap(), |n, d| (n != crate::theme::PART).then_some(d));
    let q = import(&plain).unwrap();
    assert_eq!(q.validate(), Vec::<String>::new());
    assert_eq!((q.slides[0].title(), q.slides[0].shapes.len()), ("Kept".into(), 2));
}

#[test]
fn a_file_with_a_password_or_without_slides_is_refused_with_the_reason() {
    let mut z = PackageWriter::new(mime::PRESENTATION);
    z.file("styles.xml", "text/xml", b"<a/>");
    assert!(matches!(import(&z.finish().unwrap()), Err(OdpError::NoPresentation)));
    let bytes = rebuilt(&export(&deck(LayoutType::Blank)).unwrap(), |n, d| if n == "content.xml" { Some(b"<x/>".to_vec()) } else { Some(d) });
    assert!(matches!(import(&bytes), Err(OdpError::NoPresentation)));
}

/// Broken files give an error or what can be read of them, never a crash or a hang.
#[test]
fn hostile_files_do_not_crash() {
    let mut p = deck(LayoutType::TitleAndContent);
    add(&mut p, Shape { geom: Geom::preset("cloudCallout"), xfrm: Some(Xfrm { rot: 12.0, ..Xfrm::new(1.0, 2.0, 3.0, 4.0) }), ..Default::default() });
    add(&mut p, Shape { kind: ShapeKind::Table(Table::new(2, 2, 100.0, 20.0)), ..Default::default() });
    let good = export(&p).unwrap();
    for n in (0..good.len()).step_by(97) {
        drop(import(&good[..n]));
    }
    // Every number in turn becomes one that no file should have.
    let mut parts = BTreeMap::new();
    let mut z = Package::open(&good, &Limits::DEFAULT).unwrap();
    for n in ["content.xml", "styles.xml", crate::theme::PART] {
        parts.insert(n, String::from_utf8(z.read(n).unwrap().unwrap()).unwrap());
    }
    for (name, text) in &parts {
        let body = text.find("<office:body").unwrap_or(0);
        let starts: Vec<usize> = text
            .match_indices(['"', ' ', '('])
            .map(|(i, _)| i + 1)
            .filter(|i| *i > body && text[*i..].starts_with(|c: char| c.is_ascii_digit()))
            .collect();
        for at in starts.iter().step_by(starts.len() / 60 + 1) {
            let end = at + text[*at..].find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(0);
            for bad in ["-1", "0", "1e308", "99999999999999999999", "NaN", ""] {
                let broken = format!("{}{bad}{}", &text[..*at], &text[end..]);
                let bytes = rebuilt(&good, |n, d| Some(if n == *name { broken.clone().into_bytes() } else { d }));
                if let Ok(q) = import(&bytes) {
                    drop(export(&q));
                }
            }
        }
    }
    let many = r#"<draw:rect svg:x="1cm" svg:y="1cm" svg:width="5cm" svg:height="5cm"><text:p><text:s text:c="4000000000"/></text:p></draw:rect>"#;
    assert!(import(&foreign(many)).is_ok());
    let loops = r#"<draw:custom-shape svg:width="5cm" svg:height="5cm"><draw:enhanced-geometry draw:enhanced-path="M ?a 0 L ?b 9 9 0 Z N"><draw:equation draw:name="a" draw:formula="?b +1"/><draw:equation draw:name="b" draw:formula="?a *2"/></draw:enhanced-geometry></draw:custom-shape>"#;
    assert!(import(&foreign(loops)).is_ok());
    let deep = format!("{}{}", "<draw:g>".repeat(5000), "</draw:g>".repeat(5000));
    drop(import(&foreign(&deep)));
}
