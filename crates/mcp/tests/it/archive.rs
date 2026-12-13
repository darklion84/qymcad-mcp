//! Comparing saved `.qcad` archives entry by entry.
//!
//! QymCAD 0.2 stamps the document revision into `cache/derived.bin` (`rev:N`, a cache of the rebuild, not the
//! model). Undo and the rollback of a refused call restore the document but advance the revision, so this stamp is
//! the one byte range [`same_but_revision`] lets differ; every other byte of every entry must match.
//!
//! [`same_after_rollback`] is for a refused call whose rollback rebuilt the model (a refused rebuild) or took back a
//! node it had made (a batch failing after a creation). Besides the stamp it lets differ exactly three fields, each
//! proven harmless (`docs/port-0.2/STAGE4A-FIXES-REPORT.md`, item 5); every other byte must match.
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

/// Every entry of the archive at `path`, by name.
pub(crate) fn entries(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|index| {
            let mut entry = zip.by_index(index).unwrap();
            let name = entry.name().to_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

/// Split fields or list entries of the compact RON written by QymCAD, respecting nested values and strings.
fn items(text: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    let mut depth = 0;
    let mut string = false;
    let mut escaped = false;
    text.char_indices().chain([(text.len(), ',')]).filter_map(move |(at, ch)| {
        if string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                string = false;
            }
        } else {
            match ch {
                '"' => string = true,
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    let part = text[start..at].trim();
                    start = at + 1;
                    return (!part.is_empty()).then_some(part);
                }
                _ => {}
            }
        }
        None
    })
}

fn field<'a>(record: &'a str, name: &str) -> Option<&'a str> {
    items(record.trim().strip_prefix('(')?.strip_suffix(')')?)
        .filter_map(|item| item.split_once(':'))
        .find_map(|(key, value)| (key.trim() == name).then_some(value.trim()))
}

fn cache_body(text: &str) -> &str {
    // The full cache is two RON records separated by a newline (qymcad-rebuild/src/cache.rs).
    text.split_once('\n').map_or(text, |(_, body)| body)
}

fn unstamped(bytes: &[u8]) -> String {
    let text = std::str::from_utf8(bytes).expect("derived.bin is RON text");
    let Some(rev) = field(cache_body(text), "rev") else { return text.to_owned() };
    rev.parse::<u64>().expect("derived cache revision is an integer");
    let start = rev.as_ptr() as usize - text.as_ptr() as usize;
    format!("{}{}", &text[..start], &text[start + rev.len()..])
}

fn validate_blobs(archive: &BTreeMap<String, Vec<u8>>) {
    for (name, blob) in archive.iter().filter(|(name, _)| name.starts_with("cache/brep/")) {
        brep::check_sum(blob).unwrap_or_else(|why| panic!("archive entry {name}: {why}"));
    }
    // Round D3 (D3-15): an archive with exact shapes must carry the cache that names them; two archives that both
    // lost `cache/derived.bin` are not "the same".
    let shapes: Vec<&String> = archive.keys().filter(|name| name.starts_with("cache/brep/")).collect();
    let Some(cache) = archive.get("cache/derived.bin") else {
        assert!(shapes.is_empty(), "exact shapes {shapes:?} without cache/derived.bin");
        return;
    };
    let text = std::str::from_utf8(cache).expect("derived.bin is RON text");
    let mut named = std::collections::BTreeSet::new();
    if let Some(bodies) = field(cache_body(text), "bodies") {
        for body in items(bodies.strip_prefix('[').and_then(|b| b.strip_suffix(']')).expect("cached body list")) {
            if field(body, "shape").expect("cached body shape") != "Exact" {
                continue;
            }
            let key = field(body, "key").expect("cached body key");
            let number = |record, name| {
                field(record, name)
                    .unwrap_or_else(|| panic!("missing {name} in key field {record}"))
                    .parse::<u64>()
                    .expect("valid key number")
            };
            let node: u64 = field(key, "node").expect("key node").parse().expect("numeric key node");
            let slot = number(field(key, "slot").expect("key slot"), "index");
            let name = format!("cache/brep/{}.brep", (node << 16) | slot);
            assert!(archive.contains_key(&name), "missing exact body blob {name}");
            named.insert(name);
        }
    }
    for shape in shapes {
        assert!(named.contains(shape), "exact shape {shape} named by no exact body of cache/derived.bin");
    }
}

/// The same entries, each byte-identical, except the revision stamp of `cache/derived.bin`.
pub(crate) fn same_but_revision(actual: &BTreeMap<String, Vec<u8>>, expected: &BTreeMap<String, Vec<u8>>) {
    validate_blobs(actual);
    validate_blobs(expected);
    assert_eq!(actual.keys().collect::<Vec<_>>(), expected.keys().collect::<Vec<_>>(), "archive entry names");
    for (name, bytes) in expected {
        let same = if name == "cache/derived.bin" { unstamped(&actual[name]) == unstamped(bytes) } else { actual[name] == *bytes };
        assert!(same, "archive entry {name} differs beyond the revision stamp ({} vs {} bytes)", actual[name].len(), bytes.len());
    }
}

/// The digits of the `<field>N` stamp at the first `field`, taken out; `None` when the text has no such field.
fn without_number(text: &str, field: &str) -> Option<(String, u64)> {
    let at = text.find(field)? + field.len();
    let digits = text[at..].bytes().take_while(u8::is_ascii_digit).count();
    let number = text[at..at + digits].parse().ok()?;
    Some((format!("{}{}", &text[..at], &text[at + digits..]), number))
}

/// The span of the bracketed value that opens right after the first `marker` (which ends with its opening bracket).
fn bracketed(text: &str, marker: &str) -> std::ops::Range<usize> {
    let start = text.find(marker).unwrap_or_else(|| panic!("no `{marker}`")) + marker.len();
    let mut depth = 1;
    for (i, c) in text[start..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    return start..start + i;
                }
            }
            _ => {}
        }
    }
    panic!("unclosed `{marker}`")
}

/// The entries `(hash:H):(...)` of one map of the names table, by their hash.
fn name_entries(map: &str) -> BTreeMap<String, String> {
    let mut entries = BTreeMap::new();
    let (mut depth, mut from) = (0, 0);
    for (i, c) in map.char_indices().chain([(map.len(), ',')]) {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                let entry = &map[from..i];
                if !entry.is_empty() {
                    let (key, body) = entry.split_once("):").expect("a names entry");
                    entries.insert(key.trim_start_matches("(hash:").to_owned(), body.to_owned());
                }
                from = i + 1;
            }
            _ => {}
        }
    }
    entries
}

/// `cache/derived.bin` of a rollback: the same but the `rev:` stamp and the names that the call taken back gave its own
/// elements. QymCAD's table of topological names "only grows while a rebuild runs. An id is the hash of its name, so
/// it can never come to mean another name" (`qymcad-doc/src/records/topo/table.rs:1-10`): a face name of a node whose
/// id is at or past `first_new` (the allocator of the expected document, never handed out again,
/// `qymcad-doc/src/id.rs:1-4`) names an element of no node of the document, and so do the edges between such faces and
/// the vertices at such edges, and the record that such a name was absorbed into another (`absorbed`, keyed by the
/// absorbed name). Nothing else of the table, nor any other byte, may differ.
fn same_derived_after_rollback(actual: &[u8], expected: &[u8], first_new: u64) {
    let (actual, expected) = (unstamped(actual), unstamped(expected));
    let (names_a, names_e) = (bracketed(&actual, "names:("), bracketed(&expected, "names:("));
    let outside = |text: &str, names: std::ops::Range<usize>| format!("{}{}", &text[..names.start], &text[names.end..]);
    assert!(outside(&actual, names_a.clone()) == outside(&expected, names_e.clone()), "cache/derived.bin differs outside its names table");
    let (names_a, names_e) = (&actual[names_a], &expected[names_e]);
    let mut new_names = std::collections::BTreeSet::new();
    for map in ["faces:{", "edges:{", "vertices:{", "absorbed:{"] {
        let (a, e) = (name_entries(&names_a[bracketed(names_a, map)]), name_entries(&names_e[bracketed(names_e, map)]));
        for (hash, body) in &e {
            assert_eq!(a.get(hash), Some(body), "names table: {map} entry {hash} changed or went");
        }
        for (hash, body) in a.iter().filter(|(hash, _)| !e.contains_key(*hash)) {
            let made_by_the_call = match map {
                "faces:{" => without_number(body, "node:(bits:").is_some_and(|(_, node)| node >= first_new),
                "edges:{" | "vertices:{" => new_names.iter().any(|name: &String| body.contains(&format!("(hash:{name})"))),
                // a name of the call taken back recorded as absorbed into another
                "absorbed:{" => new_names.contains(hash),
                _ => false,
            };
            assert!(made_by_the_call, "names table: {map} gained {hash}:{body}, not a name of the call taken back");
            new_names.insert(hash.clone());
        }
    }
}

/// `document.ron` of a rollback: the same but `next_id`, which may only have grown. QymCAD's ids "grow monotonically
/// across undo and redo, so an id is never handed out twice in one document's life" (`qymcad-doc/src/id.rs:1-4`);
/// taking a step back does not lower the allocator (STAGE0 P1.5, not reachable through the public API), and a document
/// opened from the file allocates past both the stored number and every id in it (`id.rs:92`). The expected
/// `next_id` is returned: the first id the call taken back could have made.
fn same_document_after_rollback(actual: &[u8], expected: &[u8]) -> u64 {
    let text = |bytes: &[u8]| std::str::from_utf8(bytes).expect("document.ron is RON text").to_owned();
    let (actual, a) = without_number(&text(actual), "next_id: ").expect("document.ron has next_id");
    let (expected, e) = without_number(&text(expected), "next_id: ").expect("document.ron has next_id");
    assert!(actual == expected, "document.ron differs beyond next_id");
    assert!(a >= e, "next_id went back from {e} to {a}");
    e
}

/// The archive of a document a refused call left as it found it: every entry byte-identical except the fields named
/// here, each proven harmless (`docs/port-0.2/STAGE4A-FIXES-REPORT.md`, item 5):
/// - `cache/derived.bin`: the `rev:` stamp, and names of the elements of nodes the call made and took back
///   ([`same_derived_after_rollback`]);
/// - `document.ron`: `next_id`, which may only grow ([`same_document_after_rollback`]);
/// - `cache/brep/<body>.brep`: the order OCCT writes a rebuilt body in ([`brep::same_shape`]);
/// - `cache/derived.bin`: `absorbed` records of names of the call taken back (step 4b fixes, item 2).
pub(crate) fn same_after_rollback(actual: &BTreeMap<String, Vec<u8>>, expected: &BTreeMap<String, Vec<u8>>) {
    validate_blobs(actual);
    validate_blobs(expected);
    assert_eq!(actual.keys().collect::<Vec<_>>(), expected.keys().collect::<Vec<_>>(), "archive entry names");
    let first_new = same_document_after_rollback(&actual["document.ron"], &expected["document.ron"]);
    for (name, bytes) in expected {
        if name == "cache/derived.bin" {
            same_derived_after_rollback(&actual[name], bytes, first_new);
        } else if name.starts_with("cache/brep/") && actual[name] != *bytes {
            brep::same_shape(&actual[name], bytes).unwrap_or_else(|why| panic!("archive entry {name}: {why}"));
        } else if name != "document.ron" {
            assert!(actual[name] == *bytes, "archive entry {name} differs ({} vs {} bytes)", actual[name].len(), bytes.len());
        }
    }
}

/// The body blobs QymCAD writes to `cache/brep/` (`qymcad-occt/cpp/blob.cpp:12-15`: `QYMB`, version 2, the length of an
/// OCCT `BinTools` stream, the stream without triangulation, the label rows of faces and edges by their place in the
/// shape, a sum), read just far enough to tell whether two of them hold the same shape.
///
/// OCCT writes a rebuilt body in an order that is not a function of the document: four fresh builds of one document in
/// one process gave two different blobs (the chamfer of `stage_a2`). Two fields differ, and only these are let differ:
/// - the order of the curve representations of an edge (its curve on each of its faces), and with it the order of the
///   table of 2D curves they index (`BinTools_ShapeSet.cxx:303-345, 673-729`). OCCT finds the curve of an edge on a
///   face by the face's surface and location (`BRep_Tool.cxx:361-397`), so the order is not read; each pair of surface
///   and location must therefore stay unique within the edge, and is checked;
/// - a face tolerance at or below `Precision::Confusion()` (1e-7), which `BRep_Tool::Tolerance` reads as 1e-7
///   (`BRep_Tool.cxx:171-184`): stored as 0 in one build and 1e-7 in another;
/// - the order of the two faces of an edge's regularity record, which OCCT matches either way
///   (`BRep_CurveOn2Surfaces.cxx:58-65`): a batch rolled back after a fillet wrote them swapped (step 4b fixes).
///
/// Everything else must match byte for byte: the header, the locations, the 3D curves and surfaces in their order,
/// every shape in its order with its flags and sub-shapes, the label rows. A record kind not met in these tests is
/// refused, so a difference there fails the comparison instead of passing unread.
/// Format: `BinTools_ShapeSet::Write`, `BinTools_ShapeSet::WriteShape`, `BinTools_CurveSet`, `BinTools_Curve2dSet`,
/// `BinTools_SurfaceSet` of the OCCT tree QymCAD 0.2 builds on.
pub(crate) mod brep {
    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
    }

    type Parsed<T> = Result<T, String>;

    impl Reader<'_> {
        fn take(&mut self, n: usize) -> Parsed<&[u8]> {
            let slice = self.bytes.get(self.at..self.at + n).ok_or("the stream ends early")?;
            self.at += n;
            Ok(slice)
        }
        fn u8(&mut self) -> Parsed<u8> {
            Ok(self.take(1)?[0])
        }
        fn i32(&mut self) -> Parsed<i32> {
            Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
        }
        fn f64(&mut self) -> Parsed<f64> {
            Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
        }
        /// The count of the table titled `title` (`title N\\n`, after a line end or none), which starts here; the
        /// reader goes past the title.
        fn table(&mut self, title: &str) -> Parsed<usize> {
            if self.bytes.get(self.at) == Some(&b'\n') {
                self.at += 1;
            }
            let head = format!("{title} ");
            if !self.bytes[self.at..].starts_with(head.as_bytes()) {
                return Err(format!("no {title} where the table is due"));
            }
            self.at += head.len();
            let end = self.bytes[self.at..].iter().position(|b| *b == b'\n').ok_or("no line end")?;
            let count = std::str::from_utf8(&self.bytes[self.at..self.at + end]).map_err(|e| e.to_string())?;
            self.at += end + 1;
            count.parse().map_err(|_| format!("{title} count {count}"))
        }
        /// The bytes of one record of a geometry table: `kind` maps a record type to its count of reals, a trimmed
        /// curve (type 8) is two reals and its basis curve.
        fn record(&mut self, kind: fn(u8) -> Option<usize>, trims: bool) -> Parsed<Vec<u8>> {
            let start = self.at;
            let mut kinds = Vec::new();
            loop {
                let t = self.u8()?;
                kinds.push(t);
                if trims && t == 8 {
                    self.take(16)?;
                    continue;
                }
                let reals = kind(t).ok_or(format!("geometry record type {t} is not read here"))?;
                self.take(8 * reals)?;
                break;
            }
            Ok(self.bytes[start..self.at].to_vec())
        }
    }

    /// Reals of a 2D curve record: line, circle, ellipse.
    fn curve2d(t: u8) -> Option<usize> {
        [(1, 4), (2, 7), (3, 8)].into_iter().find(|(k, _)| *k == t).map(|(_, n)| n)
    }
    /// Reals of a 3D curve record: line, circle, ellipse.
    fn curve3d(t: u8) -> Option<usize> {
        [(1, 6), (2, 13), (3, 14)].into_iter().find(|(k, _)| *k == t).map(|(_, n)| n)
    }
    /// Reals of a surface record: plane, cylinder, cone, sphere, torus.
    fn surface(t: u8) -> Option<usize> {
        [(1, 12), (2, 13), (3, 14), (4, 13), (5, 14)].into_iter().find(|(k, _)| *k == t).map(|(_, n)| n)
    }

    /// One shape of the `TShapes` table with its 2D curves read through their table, every other index as written.
    #[derive(Debug, PartialEq)]
    struct Shape {
        kind: u8,
        geometry: Vec<u8>,
        /// Curve representations in stream order, with only runs of p-curves normalized.
        curves: Vec<Vec<u8>>,
        flags: Vec<u8>,
        subs: Vec<(u8, i32, i32)>,
    }

    #[derive(Debug, PartialEq)]
    struct Blob {
        header: Vec<u8>,
        curves: Vec<Vec<u8>>,
        surfaces: Vec<Vec<u8>>,
        curves2d: usize,
        shapes: Vec<Shape>,
        root: (u8, i32, i32),
        labels: Vec<u8>,
    }

    pub(super) fn check_sum(blob: &[u8]) -> Parsed<()> {
        let (bytes, sum) = blob.split_last_chunk::<8>().ok_or("missing QYMB checksum")?;
        let computed =
            bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3));
        if computed != u64::from_le_bytes(*sum) {
            return Err("invalid QYMB checksum".into());
        }
        Ok(())
    }

    fn parse(blob: &[u8]) -> Parsed<Blob> {
        check_sum(blob)?;
        if blob.get(..8) != Some(b"QYMB\x02\x00\x00\x00".as_slice()) {
            return Err("not a version 2 QYMB blob".into());
        }
        let length = u64::from_le_bytes(blob.get(8..16).and_then(|bytes| bytes.try_into().ok()).ok_or("missing stream length")?);
        let end = usize::try_from(length).ok().and_then(|length| length.checked_add(16)).ok_or("invalid stream length")?;
        let stream = blob.get(16..end).ok_or("the stream is cut short")?;
        // The version line and the locations, up to the 2D curves, as written.
        let pcurves_at = stream.windows(9).position(|w| w == b"Curve2ds ").ok_or("no Curve2ds")?;
        let header = stream[..pcurves_at].to_vec();
        let mut r = Reader { bytes: stream, at: pcurves_at };
        let n = r.table("Curve2ds")?;
        let curves2d = (0..n).map(|_| r.record(curve2d, true)).collect::<Parsed<Vec<_>>>()?;
        let n = r.table("Curves")?;
        let curves = (0..n).map(|_| r.record(curve3d, true)).collect::<Parsed<Vec<_>>>()?;
        for empty in ["Polygon3D", "PolygonOnTriangulations"] {
            if r.table(empty)? != 0 {
                return Err(format!("{empty} is not read here"));
            }
        }
        let n = r.table("Surfaces")?;
        let surfaces = (0..n).map(|_| r.record(surface, false)).collect::<Parsed<Vec<_>>>()?;
        if r.table("Triangulations")? != 0 {
            return Err("triangulations are not read here".into());
        }
        let pcurve = |i: i32| -> Parsed<Vec<u8>> {
            usize::try_from(i - 1).ok().and_then(|i| curves2d.get(i)).cloned().ok_or(format!("2D curve {i} is not in its table"))
        };
        let n = r.table("TShapes")?;
        let mut shapes = Vec::with_capacity(n);
        for _ in 0..n {
            let kind = r.u8()?;
            let (mut geometry, mut curves) = (Vec::new(), Vec::new());
            match kind {
                // A vertex: tolerance, point, then its point representations, each closed by its location.
                7 => {
                    geometry.extend_from_slice(r.take(32)?);
                    loop {
                        let mut rep = vec![r.u8()?];
                        match rep[0] {
                            0 => break,
                            1 => rep.extend_from_slice(r.take(12)?),
                            2 => {
                                rep.extend_from_slice(r.take(8)?);
                                rep.extend(pcurve(r.i32()?)?);
                                rep.extend_from_slice(r.take(4)?);
                            }
                            3 => rep.extend_from_slice(r.take(20)?),
                            other => return Err(format!("vertex representation {other} is not read here")),
                        }
                        rep.extend_from_slice(r.take(4)?);
                        curves.push(rep);
                    }
                }
                // An edge: tolerance, three flags, then its curve representations.
                6 => {
                    geometry.extend_from_slice(r.take(11)?);
                    let mut faces = std::collections::BTreeSet::new();
                    loop {
                        let mut rep = vec![r.u8()?];
                        match rep[0] {
                            0 => break,
                            1 => rep.extend_from_slice(r.take(24)?),
                            2 | 3 => {
                                rep.extend(pcurve(r.i32()?)?);
                                if rep[0] == 3 {
                                    rep.extend(pcurve(r.i32()?)?);
                                    rep.push(r.u8()?);
                                }
                                let (surface, location) = (r.i32()?, r.i32()?);
                                if !faces.insert((surface, location)) {
                                    return Err(format!("an edge has two curves on surface {surface} at location {location}"));
                                }
                                rep.extend(surface.to_le_bytes());
                                rep.extend(location.to_le_bytes());
                                rep.extend_from_slice(r.take(16)?);
                            }
                            // Regularity: continuity, then two (surface, location) pairs in either order - OCCT
                            // matches the pair both ways (`BRep_CurveOn2Surfaces.cxx:58-65`, written by
                            // `BinTools_ShapeSet.cxx:730-739`), so the pairs are sorted.
                            4 => {
                                rep.push(r.u8()?);
                                let mut pair = [(r.i32()?, r.i32()?), (r.i32()?, r.i32()?)];
                                pair.sort();
                                for (surface, location) in pair {
                                    rep.extend(surface.to_le_bytes());
                                    rep.extend(location.to_le_bytes());
                                }
                            }
                            other => return Err(format!("edge representation {other} is not read here")),
                        }
                        curves.push(rep);
                    }
                    for group in curves.chunk_by_mut(|a, b| matches!(a[0], 2 | 3) && matches!(b[0], 2 | 3)) {
                        group.sort();
                    }
                }
                // A face: natural restriction, tolerance (read as BRep_Tool reads it), surface, location, triangulation.
                4 => {
                    geometry.push(r.u8()?);
                    geometry.extend(r.f64()?.max(1e-7).to_le_bytes());
                    geometry.extend_from_slice(r.take(9)?);
                }
                _ => {}
            }
            let flags = r.take(7)?.to_vec();
            let mut subs = Vec::new();
            loop {
                let orientation = r.u8()?;
                if orientation == b'*' {
                    break;
                }
                subs.push((orientation, r.i32()?, r.i32()?));
            }
            shapes.push(Shape { kind, geometry, curves, flags, subs });
        }
        let root = (r.u8()?, r.i32()?, r.i32()?);
        if r.at != stream.len() {
            return Err(format!("{} bytes after the shape", stream.len() - r.at));
        }
        let labels = blob.get(end..blob.len() - 8).ok_or("labels overlap the checksum")?.to_vec();
        Ok(Blob { header, curves, surfaces, curves2d: curves2d.len(), shapes, root, labels })
    }

    /// Whether two blobs hold the same shape, written in another order (see the module text); why not, otherwise.
    pub(crate) fn same_shape(actual: &[u8], expected: &[u8]) -> Result<(), String> {
        let (a, e) = (parse(actual)?, parse(expected)?);
        if a.header != e.header || a.curves != e.curves || a.surfaces != e.surfaces || a.curves2d != e.curves2d {
            return Err("the locations, 3D curves or surfaces differ".into());
        }
        if a.labels != e.labels || a.root != e.root || a.shapes.len() != e.shapes.len() {
            return Err("the labels or the shape table differ".into());
        }
        match a.shapes.iter().zip(&e.shapes).position(|(a, e)| a != e) {
            Some(i) => Err(format!("shape {} differs: {:?} vs {:?}", i + 1, a.shapes[i], e.shapes[i])),
            None => Ok(()),
        }
    }
}

#[test]
fn only_the_revision_digits_are_ignored() {
    let archive = |derived: &[u8], doc: &[u8]| {
        BTreeMap::from([("cache/derived.bin".to_owned(), derived.to_vec()), ("document.ron".to_owned(), doc.to_vec())])
    };
    same_but_revision(&archive(b"(rev:12,x:1)", b"d"), &archive(b"(rev:9,x:1)", b"d"));
    for (actual, expected) in [
        (archive(b"(rev:12,x:2)", b"d"), archive(b"(rev:9,x:1)", b"d")),
        (archive(b"(rev:9,x:1)", b"e"), archive(b"(rev:9,x:1)", b"d")),
        (archive(b"(rev:9,x:1)rev", b"d"), archive(b"(rev:9,x:1)", b"d")),
    ] {
        assert!(std::panic::catch_unwind(|| same_but_revision(&actual, &expected)).is_err(), "{actual:?}");
    }
}

#[test]
fn a_rollback_may_leave_only_a_grown_allocator_and_the_names_of_what_it_took_back() {
    let names_absorbed = |faces: &str, edges: &str, absorbed: &str| {
        format!("(rev:7,nodes:[],names:(faces:{{{faces}}},edges:{{{edges}}},vertices:{{}},absorbed:{{{absorbed}}}),witnesses:[])")
    };
    let names = |faces: &str, edges: &str| names_absorbed(faces, edges, "");
    let old_face = "(hash:1):(node:(bits:32),role:Wall,source:None,piece:0,cut:None)";
    let new_face = "(hash:2):(node:(bits:47),role:Hole,source:None,piece:0,cut:None)";
    let new_edge = "(hash:9):(faces:(low:(hash:2),high:(hash:2)),ends:(first:None,second:None),index:0)";
    let old_edge = "(hash:8):(faces:(low:(hash:1),high:(hash:1)),ends:(first:None,second:None),index:0)";
    let archive = |derived: String, next_id: u64| {
        BTreeMap::from([
            ("cache/derived.bin".to_owned(), derived.into_bytes()),
            ("document.ron".to_owned(), format!("(next_id: {next_id},\n x: 1)").into_bytes()),
        ])
    };
    let expected = archive(names(old_face, ""), 47);
    same_after_rollback(&archive(names(old_face, ""), 47), &expected);
    same_after_rollback(&archive(names(&format!("{old_face},{new_face}"), new_edge).replace("rev:7", "rev:9"), 48), &expected);
    // the record that a name of the call was absorbed into an old one
    same_after_rollback(&archive(names_absorbed(&format!("{old_face},{new_face}"), "", "(hash:2):(hash:1)"), 48), &expected);
    for actual in [
        // a name of a node the expected document may hold, or an edge between old faces
        archive(names(&format!("{old_face},{}", new_face.replace("bits:47", "bits:46")), ""), 48),
        archive(names(old_face, old_edge), 48),
        // an old name recorded as absorbed
        archive(names_absorbed(&format!("{old_face},{new_face}"), "", "(hash:1):(hash:2)"), 48),
        // a changed name, an allocator gone back, any other byte
        archive(names(&old_face.replace("Wall", "Hole"), ""), 47),
        archive(names(old_face, ""), 46),
        archive(names(old_face, "").replace("nodes:[]", "nodes:[1]"), 47),
    ] {
        assert!(std::panic::catch_unwind(|| same_after_rollback(&actual, &expected)).is_err(), "{actual:?}");
    }
}

#[test]
fn rollback_comparison_refuses_a_bad_sum_even_when_both_archives_match() {
    let derived = b"(rev:1,names:(faces:{},edges:{},vertices:{},absorbed:{}))";
    let invalid = BTreeMap::from([
        ("cache/derived.bin".into(), derived.to_vec()),
        ("document.ron".into(), b"(next_id: 1)".to_vec()),
        ("cache/brep/65536.brep".into(), vec![0; 8]),
    ]);
    assert!(std::panic::catch_unwind(|| same_after_rollback(&invalid, &invalid)).is_err());
}

#[test]
fn rollback_comparison_refuses_a_missing_exact_blob_in_both_archives() {
    let derived = b"(rev:1,bodies:[(key:(node:1,slot:(index:0)),shape:Exact)],names:(faces:{},edges:{},vertices:{},absorbed:{}))";
    let invalid = BTreeMap::from([("cache/derived.bin".into(), derived.to_vec()), ("document.ron".into(), b"(next_id: 2)".to_vec())]);
    assert!(std::panic::catch_unwind(|| same_after_rollback(&invalid, &invalid)).is_err());
}

/// Round D3 (D3-15): both archives without `cache/derived.bin` while an exact shape is stored: refused, by both
/// comparisons.
#[test]
fn archive_comparison_refuses_exact_shapes_without_the_cache_in_both() {
    let shape = vec![0; 8];
    let lost = BTreeMap::from([("document.ron".into(), b"(next_id: 2)".to_vec()), ("cache/brep/65536.brep".into(), shape)]);
    assert!(std::panic::catch_unwind(|| same_after_rollback(&lost, &lost)).is_err());
    assert!(std::panic::catch_unwind(|| same_but_revision(&lost, &lost)).is_err());
}

#[test]
fn topology_and_select_report_an_ambiguous_cached_face_id() {
    use serde_json::{json, Value};
    use std::io::Write;
    let call = |r: &mut qymcad_mcp::tools::Registry, tool, args| -> Value {
        let c = r.call(tool, args).unwrap().unwrap_or_else(|e| panic!("{tool}: {e}"));
        serde_json::from_str(c[0]["text"].as_str().unwrap()).unwrap()
    };
    let mut r = qymcad_mcp::tools::Registry::new();
    call(&mut r, "doc_new", json!({}));
    let body = call(&mut r, "primitive", json!({"kind":"box","dx":4,"dy":5,"dz":6}))["body"].clone();
    let topo = call(&mut r, "topology", json!({"body":body}));
    let face = topo["faces"][0]["id"].clone();
    let selected = call(&mut r, "select", json!({"body":body,"faces":[face]}));
    assert_eq!(selected["count"], 1);
    assert_eq!(selected["faces"][0]["id"], face);
    let path = crate::scratch::path("review2-ambiguous-source.qcad");
    call(&mut r, "doc_save", json!({"path":path}));

    // Duplicate the name of a cached face without changing the model or the mesh.
    let mut archive = entries(&path);
    let cache = archive.get_mut("cache/derived.bin").unwrap();
    let text = std::str::from_utf8(cache).unwrap();
    let list = |value: &str| value.len() - 2;
    let bodies = field(cache_body(text), "bodies").unwrap();
    let cached_body = items(&bodies[1..=list(bodies)]).next().unwrap();
    let faces = field(cached_body, "faces").unwrap();
    let mut rows = items(&faces[1..=list(faces)]);
    let first = rows.next().unwrap();
    let second = rows.next().unwrap();
    drop(rows);
    let first_name = field(first, "name").unwrap();
    let second_name = field(second, "name").unwrap();
    let start = second_name.as_ptr() as usize - text.as_ptr() as usize;
    *cache = format!("{}{}{}", &text[..start], first_name, &text[start + second_name.len()..]).into_bytes();

    let rewritten = crate::scratch::path("review2-ambiguous.qcad");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&rewritten).unwrap());
    for (name, data) in archive {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap();
    call(&mut r, "doc_open", json!({"path":rewritten}));
    let topo = call(&mut r, "topology", json!({"body":body}));
    let ambiguous: Vec<_> = topo["faces"].as_array().unwrap().iter().filter(|row| row["ambiguous_id"] == true).collect();
    assert_eq!(ambiguous.len(), 2, "{topo}");
    assert_eq!(ambiguous[0]["id"], ambiguous[1]["id"]);
    let error = r.call("select", json!({"body":body,"faces":[ambiguous[0]["id"]]})).unwrap().unwrap_err();
    assert!(error.contains("ambiguous"), "{error}");
}
