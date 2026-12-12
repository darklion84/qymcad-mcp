//! Comparing saved `.qcad` archives entry by entry.
//!
//! QymCAD 0.2 stamps the document revision into `cache/derived.bin` (`rev:N`, a cache of the rebuild, not the
//! model). Undo and the rollback of a refused call restore the document but advance the revision, so this stamp is
//! the one byte range that may differ; every other byte of every entry must match.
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

/// `bytes` with the digits of every `rev:N` stamp taken out.
fn unstamped(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"rev:") {
            out.extend_from_slice(b"rev:");
            i += 4;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// The same entries, each byte-identical, except the revision stamp of `cache/derived.bin`.
pub(crate) fn same_but_revision(actual: &BTreeMap<String, Vec<u8>>, expected: &BTreeMap<String, Vec<u8>>) {
    assert_eq!(actual.keys().collect::<Vec<_>>(), expected.keys().collect::<Vec<_>>(), "archive entry names");
    for (name, bytes) in expected {
        let same = if name == "cache/derived.bin" { unstamped(&actual[name]) == unstamped(bytes) } else { actual[name] == *bytes };
        assert!(same, "archive entry {name} differs beyond the revision stamp ({} vs {} bytes)", actual[name].len(), bytes.len());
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
