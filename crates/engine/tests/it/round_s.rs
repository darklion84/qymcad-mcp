//! Round S (security audit): what a drawing, a mesh or a document file may make the server do before the app reads
//! it. Each test refuses an input the app's own reader would take without a limit, and shows the honest input still
//! comes in as before.

use qymcad_engine::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn xy() -> PlaneRef {
    PlaneRef::Base(BaseName::XY)
}
fn file(name: &str, bytes: &[u8]) -> PathBuf {
    let path = crate::scratch::path(name);
    std::fs::write(&path, bytes).unwrap();
    path
}
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}
fn import(s: &mut Session, path: &Path) -> Result<SketchImportResult> {
    s.sketch_import(path, Some(SketchImportFormat::Svg), &xy(), None, &Num::Value(1.0))
}
/// Refused with these words, and nothing was added to the document.
fn refused(s: &mut Session, path: &Path, words: &str) {
    let before = s.info().sketches.len();
    let error = import(s, path).unwrap_err().to_string();
    assert!(error.contains(words), "{words}: {error}");
    assert_eq!(s.info().sketches.len(), before, "a refusal adds nothing");
}

const RECT: &str = r#"<rect x="0" y="0" width="10" height="10"/>"#;
fn svg(head: &str, body: &str) -> String {
    format!(
        r#"{head}<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20mm" height="20mm" viewBox="0 0 20 20">{RECT}{body}</svg>"#
    )
}

/// U5 F2 / U2 1: a small `.svg` that is gzip expanding past 16 MiB is refused at the limit, before the app's reader
/// would decompress it whole; a compressed drawing within the limit comes in as the plain one does.
#[test]
fn a_compressed_drawing_is_decompressed_within_the_limit() {
    let mut s = Session::new_part().unwrap();
    let mut bomb = gzip(&vec![b' '; 64 * 1024 * 1024]);
    bomb.shrink_to_fit();
    assert!(bomb.len() < 1024 * 1024);
    let path = file("bomb.svg", &bomb);
    let started = Instant::now();
    refused(&mut s, &path, "expands past 16777216 bytes");
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    let plain = import(&mut s, &file("plain.svg", svg("", "").as_bytes())).unwrap();
    let packed = import(&mut s, &file("packed.svg", &gzip(svg("", "").as_bytes()))).unwrap();
    assert_eq!(packed.entities, plain.entities);
    assert_eq!(packed.contours.len(), plain.contours.len());
}

/// U5 F4: an `image` naming a file is refused before the app's reader opens it: a FIFO is never opened (the call does
/// not wait for its writer), and a relative path is refused as well. A `data:` image still comes in (counted as left
/// out, as before).
#[test]
fn an_image_naming_a_file_is_refused_without_opening_it() {
    let mut s = Session::new_part().unwrap();
    let fifo = crate::scratch::path("round-s-image.png");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    // Should a reader open the FIFO, a writer that comes after 3 s releases it, and every later reader too.
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = {
        let (fifo, done) = (fifo.clone(), done.clone());
        std::thread::spawn(move || {
            use std::os::unix::fs::OpenOptionsExt;
            let started = Instant::now();
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                if started.elapsed() >= Duration::from_secs(3) {
                    let _ = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&fifo);
                }
            }
        })
    };
    let path = file("fifo-image.svg", svg("", &format!(r#"<image href="{}" width="5" height="5"/>"#, fifo.display())).as_bytes());
    let started = Instant::now();
    let result = import(&mut s, &path).map(|_| ()).map_err(|e| e.to_string());
    let waited = started.elapsed();
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    writer.join().unwrap();
    assert!(waited < Duration::from_secs(2), "the call waited {waited:?} on the FIFO");
    assert!(result.as_ref().is_err_and(|e| e.contains("refers to the file")), "{result:?}");
    let relative = svg("", r#"<image xlink:href="picture.png" width="5" height="5"/>"#);
    refused(&mut s, &file("relative-image.svg", relative.as_bytes()), "remove the image from the drawing");
    let data = svg("", r#"<image href="data:image/png;base64,iVBORw0KGgo=" width="5" height="5"/>"#);
    let r = import(&mut s, &file("data-image.svg", data.as_bytes())).unwrap();
    assert_eq!(r.entities.values().sum::<usize>(), 4, "{r:?}");
}

/// U5 F3: references to declared entities past the limit are refused before the XML is parsed; a drawing with a
/// DOCTYPE and the namespace entities Illustrator writes comes in.
#[test]
fn entity_references_are_bounded_and_a_doctype_passes() {
    let mut s = Session::new_part().unwrap();
    let laughs = svg(r#"<!DOCTYPE svg [<!ENTITY a "<g/>">]>"#, &"&a;".repeat(2000));
    refused(&mut s, &file("laughs.svg", laughs.as_bytes()), "more than 1024");
    let illustrator = svg(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
	<!ENTITY ns_extend "http://ns.adobe.com/Extensibility/1.0/">
	<!ENTITY ns_ai "http://ns.adobe.com/AdobeIllustrator/10.0/">
]>"#,
        r#"<g xmlns:x="&ns_extend;" xmlns:i="&ns_ai;"/>"#,
    );
    let r = import(&mut s, &file("illustrator.svg", illustrator.as_bytes())).unwrap();
    assert_eq!(r.entities.values().sum::<usize>(), 4, "{r:?}");
}

/// U5 F9: the drawing itself is read as the other imports read: a symbolic link in its place is not followed.
#[test]
fn a_drawing_behind_a_symbolic_link_is_refused() {
    let mut s = Session::new_part().unwrap();
    let target = file("link-target.svg", svg("", "").as_bytes());
    let link = crate::scratch::path("link.svg");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    refused(&mut s, &link, "is a symbolic link");
}

/// U5 F1 (AMF): the app's reader spends its triangle cap once per object, however often a constellation places it;
/// the server holds the placed pieces to the cap together. 4 placements of 50 001 triangles read as 200 004.
#[test]
fn placed_amf_triangles_are_held_to_the_cap_together() {
    let (triangles, placements) = (50_001, 4);
    let mut text = String::from("<amf unit=\"millimeter\" version=\"1.1\"><object id=\"1\"><mesh><vertices>");
    for i in 0..triangles + 2 {
        text += &format!("<vertex><coordinates><x>{}</x><y>{}</y><z>0</z></coordinates></vertex>", i / 2, i % 2);
    }
    text += "</vertices><volume>";
    for i in 0..triangles {
        text += &format!("<triangle><v1>{i}</v1><v2>{}</v2><v3>{}</v3></triangle>", i + 1, i + 2);
    }
    text += "</volume></mesh></object><constellation id=\"2\">";
    for k in 0..placements {
        text += &format!("<instance objectid=\"1\"><deltaz>{k}</deltaz></instance>");
    }
    text += "</constellation></amf>";
    assert!(text.len() < 16 * 1024 * 1024);
    let path = file("placed.amf", text.as_bytes());
    let mut s = Session::new_part().unwrap();
    let error = s.import_mesh(&path, None, None, 1.0, None).unwrap_err().to_string();
    assert!(error.contains("mesh triangle limit is 200000, measured 200004"), "{error}");
    assert!(s.info().bodies.is_empty());
}

/// U5 F6: a glTF naming one buffer file many times is charged for each time, as the reader keeps each copy: 20
/// buffers of the same 1 MiB file pass the 16 MiB a mesh may read with its side files.
#[test]
fn a_side_file_named_again_is_charged_again() {
    let folder = crate::scratch::path("round-s-buffers");
    std::fs::create_dir_all(&folder).unwrap();
    let mut bin: Vec<u8> = [[0f32, 0., 0.], [1., 2., 3.], [0., 2., 0.]].iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
    bin.resize(1024 * 1024, 0);
    std::fs::write(folder.join("a.bin"), &bin).unwrap();
    let gltf = |copies: usize| {
        let buffers = vec![r#"{"uri":"a.bin","byteLength":1048576}"#; copies].join(",");
        format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{buffers}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"nodes":[{{"mesh":0}}],"scenes":[{{"nodes":[0]}}],"scene":0}}"#
        )
    };
    let mut s = Session::new_part().unwrap();
    std::fs::write(folder.join("many.gltf"), gltf(20)).unwrap();
    let error = s.import_mesh(&folder.join("many.gltf"), None, None, 1.0, None).unwrap_err().to_string();
    assert!(error.contains("each time they are named"), "{error}");
    assert!(s.info().bodies.is_empty());
    std::fs::write(folder.join("two.gltf"), gltf(2)).unwrap();
    let made = s.import_mesh(&folder.join("two.gltf"), None, None, 1.0, None).unwrap();
    assert_eq!(made.side_files, ["a.bin"]);
}

/// A document saved by the server, packed again with `extra` entries added after its own.
fn repacked(name: &str, extra: impl FnOnce(&mut zip::ZipWriter<std::fs::File>)) -> PathBuf {
    let saved = crate::scratch::path(&format!("{name}-saved.qcad"));
    let mut s = Session::new_part().unwrap();
    s.save_with_overwrite(Some(&saved), false, false).unwrap();
    let mut source = zip::ZipArchive::new(std::fs::File::open(&saved).unwrap()).unwrap();
    let path = crate::scratch::path(&format!("{name}.qcad"));
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for index in 0..source.len() {
        out.raw_copy_file(source.by_index_raw(index).unwrap()).unwrap();
    }
    extra(&mut out);
    out.finish().unwrap();
    path
}
/// `bytes` zero bytes deflated into the entry `name`.
fn zeros(out: &mut zip::ZipWriter<std::fs::File>, name: &str, bytes: usize) {
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    out.start_file(name, options).unwrap();
    let chunk = vec![0u8; 1024 * 1024];
    for _ in 0..bytes / chunk.len() {
        out.write_all(&chunk).unwrap();
    }
}
fn open_refused(path: &Path, words: &str) {
    let started = Instant::now();
    let error = Session::open(path).map(|_| ()).unwrap_err().to_string();
    assert!(error.contains(words) && error.contains("the file was not opened"), "{words}: {error}");
    assert!(started.elapsed() < Duration::from_secs(60), "{:?}", started.elapsed());
}

/// U3 F1: a document whose cache entry unpacks past 256 MiB is refused before it is kept anywhere (the app's reader
/// drops a cache entry it cannot read instead of refusing, so its 4 GiB entry limit is all there was).
#[test]
fn a_document_entry_unpacking_past_the_limit_is_refused() {
    let path = repacked("big-entry", |out| zeros(out, "cache/brep/1.brep", 257 * 1024 * 1024));
    assert!(std::fs::metadata(&path).unwrap().len() < 2 * 1024 * 1024);
    open_refused(&path, "unpacks past 268435456 bytes (256 MiB)");
    // The document as saved opens.
    Session::open(&crate::scratch::path("big-entry-saved.qcad")).unwrap();
}

/// U3 F1: the entries are held to 2 GiB together and to 65 536 in number.
#[test]
fn a_document_unpacking_past_the_total_or_with_too_many_entries_is_refused() {
    let one = repacked("one-entry", |out| zeros(out, "cache/brep/1.brep", 250 * 1024 * 1024));
    let path = repacked("total", |out| {
        let mut source = zip::ZipArchive::new(std::fs::File::open(&one).unwrap()).unwrap();
        let index = source.index_for_name("cache/brep/1.brep").unwrap();
        for k in 2..11 {
            out.raw_copy_file_rename(source.by_index_raw(index).unwrap(), format!("cache/brep/{k}.brep")).unwrap();
        }
    });
    open_refused(&path, "unpacks past 2147483648 bytes (2 GiB) in all");
    let many = repacked("many", |out| {
        for k in 0..65_537 {
            out.start_file(format!("extra/{k}"), zip::write::SimpleFileOptions::default()).unwrap();
        }
    });
    open_refused(&many, "more than the 65536 a document may have");
}
