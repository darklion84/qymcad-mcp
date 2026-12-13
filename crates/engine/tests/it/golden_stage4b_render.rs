//! `render` through QymCAD 0.2's own CPU renderer (`qymcad_raster`): the PNG decodes with the app's own reader, has the
//! asked size, shows body and background, every view differs and puts the world axes where its caption says, and a
//! hidden body is not drawn.

use super::golden_stage4b_copies::{extrude, rect};
use qymcad_engine::*;
use qymcad_raster::{Picture, PixelAt, Rgba8};

/// A 10×10×10 block `a` at the origin, a 4×4×4 block `b` at x = 20 and a 4×4×4 block `c` at y = 20.
fn three_blocks() -> (Session, BodyId, BodyId, BodyId) {
    let mut s = Session::new_part().unwrap();
    let a = rect(&mut s, 0., 0., 10., 10.);
    let a = extrude(&mut s, a, 10., "new_body");
    let b = rect(&mut s, 20., 0., 4., 4.);
    let b = extrude(&mut s, b, 4., "new_body");
    let c = rect(&mut s, 0., 20., 4., 4.);
    let c = extrude(&mut s, c, 4., "new_body");
    assert_eq!(s.result_bodies().len(), 3);
    (s, a.into(), b.into(), c.into())
}

fn picture(r: &Rendered) -> Picture {
    let picture = Picture::from_png(&r.png).expect("QymCAD reads the PNG back");
    assert_eq!((picture.size().width, picture.size().height), (r.width, r.height));
    picture
}

/// Whether the pixel is the model (anything but the background).
fn model(p: Rgba8) -> bool {
    let [r, g, b] = render_background();
    (p.r, p.g, p.b, p.a) != (r, g, b, u8::MAX)
}

/// The runs of columns (`across`) or rows holding model pixels, each `(first, length)`, in screen order.
fn runs(picture: &Picture, across: bool) -> Vec<(u32, u32)> {
    let size = picture.size();
    let (lines, along) = if across { (size.width, size.height) } else { (size.height, size.width) };
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for line in 0..lines {
        let hit = (0..along).any(|k| {
            let at = if across { PixelAt { column: line, row: k } } else { PixelAt { column: k, row: line } };
            picture.at(at).is_some_and(model)
        });
        match runs.last_mut() {
            Some((first, length)) if hit && *first + *length == line => *length += 1,
            _ if hit => runs.push((line, 1)),
            _ => {}
        }
    }
    runs
}

#[test]
fn a_render_is_the_apps_picture_at_the_asked_size_with_body_and_background() {
    let (s, a, b, c) = three_blocks();
    let started = std::time::Instant::now();
    let r = s.render_visible(View::Top, 200, 120, None, false).unwrap();
    eprintln!("render 200x120 top: {:?}, {} PNG bytes", started.elapsed(), r.png.len());
    assert_eq!((r.width, r.height, r.view), (200, 120, View::Top));
    assert_eq!(r.bodies, vec![a, b, c]);
    assert!(r.skipped_hidden.is_empty());
    for (got, want) in r.bbox.into_iter().zip([-5., -5., 0., 22., 22., 10.]) {
        assert!((got - want).abs() < 1e-6, "{:?}", r.bbox);
    }
    let picture = picture(&r);
    let drawn = picture.pixels().iter().filter(|p| model(**p)).count();
    let all = picture.pixels().len();
    assert!(drawn > all / 100 && drawn < all * 9 / 10, "model pixels {drawn} of {all}");
    assert!(picture.pixels().iter().all(|p| p.a == u8::MAX), "an opaque picture");
    // The same document renders byte-identically again.
    assert_eq!(s.render_visible(View::Top, 200, 120, None, false).unwrap().png, r.png);
    for (w, h, what) in [(63, 100, "width"), (100, 2049, "height")] {
        let error = s.render_visible(View::Top, w, h, None, false).unwrap_err().to_string();
        assert!(error.contains(&format!("{what} must be 64..=2048 pixels")), "{error}");
    }
    let started = std::time::Instant::now();
    let big = s.render_visible(View::Iso, 2048, 2048, None, false).unwrap();
    eprintln!("render 2048x2048 iso: {:?}, {} PNG bytes", started.elapsed(), big.png.len());
    let picture = Picture::from_png(&big.png).unwrap();
    assert_eq!((picture.size().width, picture.size().height), (2048, 2048));
}

#[test]
fn every_view_differs_and_shows_the_axes_its_caption_names() {
    let (s, a, b, c) = three_blocks();
    let views = [View::Iso, View::Top, View::Bottom, View::Front, View::Back, View::Left, View::Right];
    let rendered: Vec<Rendered> = views.iter().map(|v| s.render_visible(*v, 160, 160, None, false).unwrap()).collect();
    for (i, x) in rendered.iter().enumerate() {
        for y in &rendered[i + 1..] {
            assert_ne!(x.png, y.png, "{:?} and {:?} must differ", x.view, y.view);
        }
    }
    // The 10 mm block `a` gives a long run of columns or rows, the 4 mm blocks `b` (+X) and `c` (+Y) short ones.
    let short_side = |r: &Rendered, across: bool| -> &'static str {
        let runs = runs(&picture(r), across);
        assert_eq!(runs.len(), 2, "{:?} {across}: {runs:?}", r.view);
        if runs[0].1 < runs[1].1 {
            "first"
        } else {
            "last"
        }
    };
    let by = |v: View| rendered.iter().find(|r| r.view == v).unwrap();
    // Columns run left to right, rows top to bottom.
    assert_eq!(short_side(by(View::Top), true), "last", "top: +X right");
    assert_eq!(short_side(by(View::Top), false), "first", "top: +Y up");
    assert_eq!(short_side(by(View::Bottom), true), "first", "bottom: -X right");
    assert_eq!(short_side(by(View::Bottom), false), "first", "bottom: +Y up");
    assert_eq!(short_side(by(View::Front), true), "last", "front: +X right");
    assert_eq!(short_side(by(View::Back), true), "first", "back: -X right");
    assert_eq!(short_side(by(View::Left), true), "first", "left: -Y right");
    assert_eq!(short_side(by(View::Right), true), "last", "right: +Y right");
    // Iso: the small block stands right of `a` either way; +X goes down the screen, +Y up it.
    for (small, lower) in [(b, true), (c, false)] {
        let pair = picture(&s.render_visible(View::Iso, 160, 160, Some(&[a, small]), false).unwrap());
        let columns = runs(&pair, true);
        assert_eq!(columns.len(), 2, "{columns:?}");
        let lowest = |(first, length): (u32, u32)| {
            (0..pair.size().height)
                .rev()
                .find(|row| (first..first + length).any(|column| pair.at(PixelAt { column, row: *row }).is_some_and(model)))
                .unwrap()
        };
        assert_eq!(lowest(columns[1]) > lowest(columns[0]), lower, "iso: +X to the lower right, +Y to the upper right");
    }
    for v in [View::Front, View::Back, View::Left, View::Right] {
        // +Z up: every block stands on z = 0, so the bottom rows hold model pixels and the top 10 mm block reaches highest.
        let rows = runs(&picture(by(v)), false);
        assert_eq!(rows.len(), 1, "{v:?}: {rows:?}");
    }
}

#[test]
fn a_hidden_body_is_not_drawn_and_the_document_is_unchanged() {
    let (mut s, a, b, c) = three_blocks();
    let all = s.render_visible(View::Top, 160, 160, None, false).unwrap();
    s.appearance(b, Some(false), None).unwrap();
    let before = format!("{:?}", s.info());
    let error = s.render_visible(View::Top, 160, 160, None, false).unwrap_err().to_string();
    assert!(error.contains("rendering hidden bodies is not available in QymCAD 0.2"), "{error}");
    let error = s.render_visible(View::Top, 160, 160, Some(&[b]), true).unwrap_err().to_string();
    assert!(error.contains("is hidden"), "{error}");
    let error = s.render_visible(View::Top, 160, 160, Some(&[a, b]), false).unwrap_err().to_string();
    assert!(error.contains("rendering hidden bodies is not available in QymCAD 0.2"), "{error}");
    let visible = s.render_visible(View::Top, 160, 160, None, true).unwrap();
    assert_eq!(visible.bodies, vec![a, c]);
    assert_eq!(visible.skipped_hidden, vec![b]);
    assert_ne!(visible.png, all.png);
    // `b` stood right of `a`: without it one run of columns is left.
    assert_eq!(runs(&picture(&visible), true).len(), 1);
    let listed = s.render_visible(View::Top, 160, 160, Some(&[a, c]), true).unwrap();
    assert_eq!(listed.png, visible.png, "the same bodies give the same picture");
    // A shown body left out of the list is not drawn either.
    let only_a = s.render_visible(View::Top, 160, 160, Some(&[a]), false).unwrap();
    assert_eq!(runs(&picture(&only_a), false).len(), 1);
    assert_eq!(only_a.bodies, vec![a]);
    assert_eq!(format!("{:?}", s.info()), before, "rendering changes nothing");
}

#[test]
fn a_render_shows_the_parts_colour() {
    let (mut s, a, ..) = three_blocks();
    let reddish = |r: &Rendered| picture(r).pixels().iter().filter(|p| p.r > 150 && p.g < 80 && p.b < 80).count();
    let before = s.render_visible(View::Top, 160, 160, None, false).unwrap();
    assert_eq!(reddish(&before), 0);
    s.appearance(a, None, Some(Some([200, 30, 30]))).unwrap();
    let after = s.render_visible(View::Top, 160, 160, None, false).unwrap();
    assert!(reddish(&after) > 500, "the Part's colour is drawn: {}", reddish(&after));
}
