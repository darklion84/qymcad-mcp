//! The check of an SVG drawing before the app reads it. QymCAD 0.2 reads SVG through usvg 0.45.1
//! (`qymcad-io/src/drawing/svg_read.rs`): a compressed drawing is decompressed without a limit, the XML is parsed by
//! roxmltree 0.20 with the DTD allowed (entities expand without a bound on their number at the top level), and the
//! `href` of an `image` or `feImage` that is no `data:` URL is read as a file path, whole, relative to the server's
//! working folder (`usvg/src/parser/image.rs`, `default_string_resolver`); an SVG embedded as an image is parsed again
//! for every use of it. The server refuses such a drawing before the app sees it, and hands the app the decompressed
//! bytes it checked. usvg 0.45.1 opens no other file: `use` and the other links name elements of the same document,
//! `xml-stylesheet` is not read, and its font database is empty (`Options::default()`).
//!
//! The check builds no tree (S3-1): it reads the text once, as roxmltree 0.20 reads it (`tokenizer.rs`), keeping
//! nothing but counts and the names of declared entities, and refuses whatever it cannot read the same way. It accepts
//! only drawings whose markup reads the same before and after entities are expanded: an entity may hold no `<` and no `&`, so an
//! expansion makes neither elements nor attributes, and an `href` of an image may hold no `&`.

use crate::error::{Error, Result};
use crate::sketch_import::MAX_IMPORT_BYTES;
use std::io::Read;

/// The most `<` and `=` in a drawing: roxmltree reserves a node per `<` and an attribute per `=` of the whole text
/// before it reads it; usvg itself keeps at most 1 000 000 elements.
pub(crate) const MAX_SVG_MARKS: usize = 2_000_000;
/// The most references to declared entities, and the most bytes they may expand to together; an Illustrator drawing
/// declares a few namespace entities and refers to each once or twice.
pub(crate) const MAX_ENTITY_REFERENCES: usize = 1024;
pub(crate) const MAX_ENTITY_EXPANSION: usize = 1024 * 1024;
/// The most declared entities: roxmltree looks each reference up among all of them, one by one.
pub(crate) const MAX_ENTITY_DECLARATIONS: usize = 256;
/// The most CDATA sections: the XML reader joins adjacent ones by copying, which grows with their number squared.
pub(crate) const MAX_CDATA_SECTIONS: usize = 64;
/// The deepest an element may sit below the outermost one: the app's own limit (`Limits::MAX_DEPTH_SVG`), past which
/// its XML parser, which recurses once per level, would run out of stack.
pub(crate) const MAX_SVG_DEPTH: usize = qymcad_value::Limits::MAX_DEPTH_SVG;
/// The longest header (what stands before the first `,`) of a `data:` URL of an image: the `data-url` crate compares
/// each parameter of the type with every one before it, here and in usvg; an honest header is `data:image/png;base64`.
pub(crate) const MAX_DATA_URL_HEADER: usize = 256;
/// The most attributes of one element: the XML reader compares each attribute of an element with every one before it.
/// An element of a drawing has a few, an Inkscape or Illustrator element a few dozen.
pub(crate) const MAX_ELEMENT_ATTRIBUTES: usize = 256;
/// The most namespace declarations in a drawing (`xmlns`, `xmlns:p`, and any attribute whose local name is `xmlns`,
/// which the XML reader takes for one too): the reader compares the namespaces in scope pairwise at every element
/// that declares one, and looks a prefix up among them one by one. A drawing declares a dozen on its root.
pub(crate) const MAX_NAMESPACE_DECLARATIONS: usize = 256;

/// The most characters of an `href` a refusal shows.
const MAX_SHOWN_HREF: usize = 120;

const GZIP_MAGIC: &[u8] = &[0x1f, 0x8b];
/// The entities XML predefines: a reference to one expands to a single character.
const PREDEFINED: [&str; 5] = ["amp", "lt", "gt", "quot", "apos"];

/// The bytes of an SVG drawing to give the app: decompressed, and refused when they hold anything that would make the
/// app's reader read a file or expand past the limits above.
pub(crate) fn checked_svg(bytes: Vec<u8>) -> Result<Vec<u8>> {
    let data = decompressed(bytes)?;
    check_xml(&data)?;
    Ok(data)
}

/// `bytes` decompressed while they start as gzip (usvg decompresses at most twice: once in the app's reader, once
/// more in `Tree::from_data`), each time within [`MAX_IMPORT_BYTES`].
fn decompressed(mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    for _ in 0..2 {
        if !bytes.starts_with(GZIP_MAGIC) {
            return Ok(bytes);
        }
        let mut out = Vec::new();
        // The decoder of usvg (one gzip member); reading stops one byte past the limit.
        flate2::read::GzDecoder::new(bytes.as_slice())
            .take(MAX_IMPORT_BYTES + 1)
            .read_to_end(&mut out)
            .map_err(|e| Error::Invalid(format!("cannot parse SVG: the compressed drawing is not valid gzip ({e})")))?;
        if out.len() as u64 > MAX_IMPORT_BYTES {
            return Err(Error::Invalid(format!(
                "the compressed SVG drawing expands past {MAX_IMPORT_BYTES} bytes (16 MiB), the sketch import limit; nothing was read"
            )));
        }
        bytes = out;
    }
    if bytes.starts_with(GZIP_MAGIC) {
        return Err(Error::Invalid("the SVG drawing is compressed more than twice; nothing was read".into()));
    }
    Ok(bytes)
}

/// Read the drawing once, as roxmltree reads it, under the limits above, and refuse an image that names a file or
/// embeds a drawing. A drawing that is not UTF-8 is left to the app, whose reader refuses it before it reads anything.
fn check_xml(data: &[u8]) -> Result<()> {
    let Ok(text) = std::str::from_utf8(data) else { return Ok(()) };
    let b = text.as_bytes();
    let refused = |why: String| Err(Error::Invalid(format!("the SVG drawing {why}; nothing was read")));
    let (opens, equals) = b.iter().fold((0, 0), |(o, e), c| (o + usize::from(*c == b'<'), e + usize::from(*c == b'=')));
    if opens > MAX_SVG_MARKS {
        return refused(format!("has {opens} tags and other markup, more than {MAX_SVG_MARKS}"));
    }
    if equals > MAX_SVG_MARKS {
        return refused(format!("has {equals} attributes and `=` signs, more than {MAX_SVG_MARKS}"));
    }
    let cdata = text.matches("<![CDATA[").count();
    if cdata > MAX_CDATA_SECTIONS {
        return refused(format!("has {cdata} CDATA sections, more than {MAX_CDATA_SECTIONS}"));
    }
    let mut lexer = Lexer { b, at: 0, longest: 0, declared: 0, namespaces: 0 };
    lexer.document()?;
    let count = references(text);
    if lexer.declared > 0 && count > MAX_ENTITY_REFERENCES {
        return refused(format!("refers to declared entities {count} times, more than {MAX_ENTITY_REFERENCES}"));
    }
    if count.saturating_mul(lexer.longest) > MAX_ENTITY_EXPANSION {
        return refused(format!("could expand its entities past {MAX_ENTITY_EXPANSION} bytes"));
    }
    Ok(())
}

/// One pass over the text, as roxmltree 0.20 reads a document (`tokenizer.rs`, `parse`): an optional BOM and XML
/// declaration, comments, instructions and spaces, an optional doctype, one element with its content, comments,
/// instructions and spaces. No recursion: elements are only counted as they open and close.
struct Lexer<'a> {
    b: &'a [u8],
    at: usize,
    /// The longest value of a declared entity, and how many were declared.
    longest: usize,
    declared: usize,
    /// How many namespace declarations the drawing has so far.
    namespaces: usize,
}

impl<'a> Lexer<'a> {
    fn bad<T>(&self) -> Result<T> {
        Err(Error::Invalid(format!("the SVG drawing is not well-formed XML near byte {}; nothing was read", self.at)))
    }
    fn rest(&self) -> &'a [u8] {
        &self.b[self.at.min(self.b.len())..]
    }
    fn starts(&self, what: &[u8]) -> bool {
        self.rest().starts_with(what)
    }
    fn spaces(&mut self) -> usize {
        let from = self.at;
        while self.rest().first().is_some_and(|c| is_space(*c)) {
            self.at += 1;
        }
        self.at - from
    }
    /// Past the opening `open` (which stands here) and then past the first `end` after it, as roxmltree looks for the
    /// end only after the opening (S4-1: `<!-->` opens a comment, it does not close one).
    fn past(&mut self, open: &[u8], end: &[u8]) -> Result<()> {
        debug_assert!(self.starts(open));
        self.at += open.len();
        match self.rest().windows(end.len()).position(|w| w == end) {
            Some(k) => {
                self.at += k + end.len();
                Ok(())
            }
            None => self.bad(),
        }
    }
    /// A name, as far as a name goes (roxmltree refuses what it reads as no name char next); at most one `:`.
    fn name(&mut self) -> Result<&'a [u8]> {
        let from = self.at;
        while self.rest().first().is_some_and(|c| !is_space(*c) && !b"/>=<\"'&;[]%()|,?!".contains(c)) {
            self.at += 1;
        }
        let name = &self.b[from..self.at];
        if name.is_empty() || name.iter().filter(|c| **c == b':').count() > 1 || name[0] == b':' || name[0].is_ascii_digit() {
            return self.bad();
        }
        Ok(name)
    }
    /// A quoted literal; returns its inside.
    fn quoted(&mut self, no_lt: bool) -> Result<&'a [u8]> {
        let Some(&quote) = self.rest().first().filter(|q| **q == b'"' || **q == b'\'') else { return self.bad() };
        self.at += 1;
        let from = self.at;
        while let Some(&c) = self.rest().first() {
            if c == quote {
                self.at += 1;
                return Ok(&self.b[from..self.at - 1]);
            }
            if no_lt && c == b'<' {
                return self.bad();
            }
            self.at += 1;
        }
        self.bad()
    }
    /// A comment (`parse_comment`): its end is looked for after `<!--`. roxmltree also refuses `--` inside and a
    /// trailing `-`; that is left to it.
    fn comment(&mut self) -> Result<()> {
        self.past(b"<!--", b"-->")
    }
    /// An instruction (`parse_pi`): `<?`, a name, then its end looked for after the name.
    fn instruction(&mut self) -> Result<()> {
        self.at += 2;
        self.name()?;
        self.past(b"", b"?>")
    }
    /// Comments, instructions and spaces.
    fn misc(&mut self) -> Result<()> {
        loop {
            self.spaces();
            if self.starts(b"<!--") {
                self.comment()?;
            } else if self.starts(b"<?") {
                self.instruction()?;
            } else {
                return Ok(());
            }
        }
    }
    fn document(&mut self) -> Result<()> {
        if self.starts(&[0xEF, 0xBB, 0xBF]) {
            self.at += 3;
        }
        self.misc()?;
        if self.starts(b"<!DOCTYPE") {
            self.doctype()?;
            self.misc()?;
        }
        if self.starts(b"<") {
            self.element()?;
        }
        self.misc()?;
        if self.at < self.b.len() {
            return self.bad();
        }
        Ok(())
    }
    /// `<!DOCTYPE` S Name (S ExternalID)? S? ('[' subset ']' S?)? '>', the subset as roxmltree reads it.
    fn doctype(&mut self) -> Result<()> {
        self.at += b"<!DOCTYPE".len();
        if self.spaces() == 0 {
            return self.bad();
        }
        self.name()?;
        self.spaces();
        self.external_id()?;
        self.spaces();
        if self.starts(b">") {
            self.at += 1;
            return Ok(());
        }
        if !self.starts(b"[") {
            return self.bad();
        }
        self.at += 1;
        loop {
            self.spaces();
            if self.starts(b"<!ENTITY") {
                self.entity()?;
            } else if self.starts(b"<!--") {
                self.comment()?;
            } else if self.starts(b"<?") {
                self.instruction()?;
            } else if self.starts(b"]") {
                self.at += 1;
                self.spaces();
                if !self.starts(b">") {
                    return self.bad();
                }
                self.at += 1;
                return Ok(());
            } else if self.starts(b"<!ELEMENT") || self.starts(b"<!ATTLIST") || self.starts(b"<!NOTATION") {
                self.past(b"<!", b">")?; // roxmltree reads these to the first `>`, quotes or not
            } else {
                return self.bad();
            }
        }
    }
    /// `SYSTEM` S literal | `PUBLIC` S literal S literal, if there; whether it was.
    fn external_id(&mut self) -> Result<bool> {
        let public = self.starts(b"PUBLIC");
        if !public && !self.starts(b"SYSTEM") {
            return Ok(false);
        }
        self.at += 6;
        if self.spaces() == 0 {
            return self.bad();
        }
        self.quoted(false)?;
        if public {
            if self.spaces() == 0 {
                return self.bad();
            }
            self.quoted(false)?;
        }
        Ok(true)
    }
    /// An entity declaration. roxmltree keeps a parameter entity as if it were general (`&name;` expands it): refused.
    /// A value may hold no `<` (an expansion would make markup) and no `&`: no reference to another entity (nesting
    /// multiplies) and no character reference (one may stand for a `<`); an external entity has no value and expands to nothing.
    fn entity(&mut self) -> Result<()> {
        self.at += b"<!ENTITY".len();
        if self.spaces() == 0 {
            return self.bad();
        }
        if self.starts(b"%") {
            return Err(Error::Invalid("the SVG drawing declares a parameter entity; nothing was read".into()));
        }
        self.name()?;
        if self.spaces() == 0 {
            return self.bad();
        }
        self.declared += 1;
        if self.declared > MAX_ENTITY_DECLARATIONS {
            return Err(Error::Invalid(format!("the SVG drawing declares more than {MAX_ENTITY_DECLARATIONS} entities; nothing was read")));
        }
        if !self.external_id()? {
            let value = std::str::from_utf8(self.quoted(false)?).unwrap_or_default();
            if value.contains('<') {
                return Err(Error::Invalid("the SVG drawing declares an entity that holds markup (`<`); nothing was read".into()));
            }
            // Any `&`, a character reference included: `&#60;` in a value may stand for a `<` where it expands.
            if value.contains('&') {
                return Err(Error::Invalid(
                    "the SVG drawing declares an entity whose value refers to another entity or character (`&`); nothing was read".into(),
                ));
            }
            self.longest = self.longest.max(value.len());
        } else if self.spaces() > 0 && self.starts(b"NDATA") {
            self.at += 5;
            self.spaces();
            self.name()?;
        }
        self.spaces();
        if !self.starts(b">") {
            return self.bad();
        }
        self.at += 1;
        Ok(())
    }
    /// The root element and everything in it, without recursion: content is text, references (which make no markup:
    /// no entity holds `<`), comments, CDATA, instructions, elements and end tags, until the root's end tag.
    fn element(&mut self) -> Result<()> {
        if self.starts(b"</") || self.starts(b"<!") || self.starts(b"<?") {
            return self.bad(); // no root element where one must stand
        }
        let mut open = 0usize;
        loop {
            if self.starts(b"</") {
                self.at += 2;
                self.name()?;
                self.spaces();
                if !self.starts(b">") {
                    return self.bad();
                }
                self.at += 1;
                open = open.saturating_sub(1);
            } else if self.starts(b"<!--") {
                self.comment()?;
            } else if self.starts(b"<![CDATA[") {
                self.past(b"<![CDATA[", b"]]>")?;
            } else if self.starts(b"<!") {
                return self.bad();
            } else if self.starts(b"<?") {
                self.instruction()?;
            } else if self.starts(b"<") {
                let stays = self.tag()?;
                // S4-1: the app's own depth scan can be misled (it ends a comment as `<!-->` would), so the depth is
                // held here, as the app counts it: below the outermost element, an empty element (`<g/>`) included.
                if open > MAX_SVG_DEPTH {
                    return Err(Error::Invalid(format!("the SVG drawing nests deeper than {MAX_SVG_DEPTH} levels; nothing was read")));
                }
                open += usize::from(stays);
            } else if self.at >= self.b.len() {
                return self.bad(); // an element left open
            } else {
                // text, to the next `<`
                self.at += self.rest().iter().position(|c| *c == b'<').unwrap_or(self.rest().len());
                continue;
            }
            if open == 0 {
                return Ok(());
            }
        }
    }
    /// A start or empty tag with its attributes; whether it stays open. Checks the `href` of an `image` or `feImage`.
    fn tag(&mut self) -> Result<bool> {
        self.at += 1;
        let element = local(self.name()?);
        let image = element == b"image" || element == b"feImage";
        let mut attributes = 0usize;
        loop {
            let spaced = self.spaces() > 0;
            if self.starts(b"/>") {
                self.at += 2;
                return Ok(false);
            }
            if self.starts(b">") {
                self.at += 1;
                return Ok(true);
            }
            if !spaced {
                return self.bad();
            }
            let name = self.name()?;
            let attribute = local(name);
            if name == b"xmlns" || name.starts_with(b"xmlns:") || attribute == b"xmlns" {
                self.namespaces += 1;
                if self.namespaces > MAX_NAMESPACE_DECLARATIONS {
                    return Err(Error::Invalid(format!(
                        "the SVG drawing declares namespaces more than {MAX_NAMESPACE_DECLARATIONS} times; nothing was read \
                         (keep the declarations on the outermost element)"
                    )));
                }
            }
            self.spaces();
            if !self.starts(b"=") {
                return self.bad();
            }
            self.at += 1;
            self.spaces();
            let value = self.quoted(true)?;
            attributes += 1;
            if attributes > MAX_ELEMENT_ATTRIBUTES {
                return Err(Error::Invalid(format!(
                    "the SVG drawing has an element with more than {MAX_ELEMENT_ATTRIBUTES} attributes; nothing was read"
                )));
            }
            if image && attribute == b"href" {
                image_href(std::str::from_utf8(element).unwrap_or_default(), std::str::from_utf8(value).unwrap_or_default())?;
            }
        }
    }
}

/// The `href` of an `image` or `feImage`, any prefix (fail closed): usvg reads a file for anything but a `data:` URL
/// (an `feImage` naming an element by `#id` included: whether usvg keeps that element is not known here), and parses
/// a drawing embedded as one again for every use of it (the type `image/svg+xml`, and `text/plain`, the type of a URL
/// without one, unless the content is a raster image): both refused; any other type passes (usvg draws the raster
/// ones and leaves the rest out). A value with a reference (`&`) is refused, as its expansion is not read here.
/// Only the header (before the first `,`) decides the type: it is held to [`MAX_DATA_URL_HEADER`] bytes, normalised
/// as roxmltree normalises the attribute (tab, CR, LF and CRLF to a space) and given to `data-url` with the `,` alone;
/// the body is neither copied nor parsed.
fn image_href(tag: &str, value: &str) -> Result<()> {
    let file = || {
        // The value may be as long as the drawing: the refusal shows its start.
        let shown: String = value.chars().take(MAX_SHOWN_HREF).collect();
        let value = if shown.len() < value.len() { format!("{shown}…") } else { shown };
        Err(Error::Invalid(format!(
            "the SVG drawing has an <{tag}> that refers to the file `{value}`; files a drawing refers to are not read \
             (images are not imported anyway): remove the image from the drawing and import it again"
        )))
    };
    if value.contains('&') {
        return file();
    }
    // `data-url` takes what stands before the first `,` as the header; a `#` before it leaves the URL with no body.
    let Some(comma) = value.bytes().position(|c| c == b',' || c == b'#').filter(|at| value.as_bytes()[*at] == b',') else {
        return file();
    };
    let header = &value[..comma];
    if header.len() > MAX_DATA_URL_HEADER {
        let scheme = header.trim_start_matches(|c: char| c <= ' ').get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:"));
        if !scheme {
            return file();
        }
        return Err(Error::Invalid(format!(
            "the SVG drawing has an <{tag}> whose `data:` URL has a header longer than {MAX_DATA_URL_HEADER} bytes; \
             remove the image from the drawing and import it again"
        )));
    }
    let normalised = header.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ") + ",";
    let Ok(url) = data_url::DataUrl::process(&normalised) else { return file() };
    let mime = url.mime_type();
    if (mime.type_ == "image" && mime.subtype == "svg+xml") || (mime.type_ == "text" && mime.subtype == "plain") {
        return Err(Error::Invalid(format!(
            "the SVG drawing has an <{tag}> with an embedded drawing (a `data:` URL of type {}/{}); embedded drawings \
             are not read (images are not imported anyway): remove the image from the drawing and import it again",
            mime.type_, mime.subtype
        )));
    }
    Ok(())
}

/// The local part of a qualified name.
fn local(name: &[u8]) -> &[u8] {
    name.iter().position(|c| *c == b':').map_or(name, |k| &name[k + 1..])
}

/// The number of entity references in `text` other than character references and the predefined entities.
fn references(text: &str) -> usize {
    text.match_indices('&')
        .filter(|(at, _)| {
            let after = &text[at + 1..];
            !after.starts_with('#') && !PREDEFINED.iter().any(|name| after.strip_prefix(name).is_some_and(|r| r.starts_with(';')))
        })
        .count()
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    fn refused(bytes: Vec<u8>) -> String {
        match checked_svg(bytes) {
            Err(Error::Invalid(why)) => why,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    const RECT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm"><rect width="5" height="5"/></svg>"#;

    /// U5 F2: a small gzip that expands past 16 MiB is refused, and only the limit is read of it.
    #[test]
    fn a_gzip_bomb_is_refused_within_the_limit() {
        let mut bomb = Vec::new();
        {
            let mut encoder = flate2::write::GzEncoder::new(&mut bomb, flate2::Compression::best());
            let zeros = vec![b' '; 1024 * 1024];
            for _ in 0..64 {
                encoder.write_all(&zeros).unwrap();
            }
            encoder.finish().unwrap();
        }
        assert!(bomb.len() < 1024 * 1024, "the bomb is small: {}", bomb.len());
        let started = std::time::Instant::now();
        assert!(refused(bomb.clone()).contains("expands past 16777216 bytes"));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        // The same, compressed twice (usvg would decompress the inner one too).
        assert!(refused(gzip(&bomb)).contains("expands past"));
        // A compressed drawing within the limit is handed over decompressed.
        assert_eq!(checked_svg(gzip(RECT.as_bytes())).unwrap(), RECT.as_bytes());
        assert_eq!(checked_svg(gzip(&gzip(RECT.as_bytes()))).unwrap(), RECT.as_bytes());
    }

    /// U5 F3: entities that would expand without bound are refused before the XML is parsed; the entities of an
    /// Illustrator drawing and a plain DOCTYPE pass. S3-1: an entity holding `<`, and a parameter entity, are refused.
    #[test]
    fn entity_expansion_is_bounded_and_illustrator_entities_pass() {
        let laughs = format!(
            "<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY a \"{}\">]><svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>",
            "x".repeat(100),
            "&a;".repeat(100_000)
        );
        assert!(refused(laughs.into_bytes()).contains("more than 1024"));
        let nested = "<!DOCTYPE svg [<!ENTITY a \"xx\"><!ENTITY b \"&a;&a;\">]><svg xmlns=\"http://www.w3.org/2000/svg\">&b;</svg>";
        assert!(refused(nested.into()).contains("refers to another entity"));
        // A character reference in a value may stand for a `<` where the entity expands: refused as well.
        let charref =
            "<!DOCTYPE svg [<!ENTITY a \"&#60;image href='/dev/zero'/&#62;\">]><svg xmlns=\"http://www.w3.org/2000/svg\">&a;</svg>";
        assert!(refused(charref.into()).contains("refers to another entity or character"));
        let wide = format!(
            "<!DOCTYPE svg [<!ENTITY a '{}'>]><svg xmlns=\"http://www.w3.org/2000/svg\"><text>{}</text></svg>",
            "x".repeat(4096),
            "&a;".repeat(1000)
        );
        assert!(refused(wide.into_bytes()).contains("past 1048576 bytes"));
        let markup = "<!DOCTYPE svg [<!ENTITY g \"<g>\">]><svg xmlns=\"http://www.w3.org/2000/svg\">&g;</svg>";
        assert!(refused(markup.into()).contains("holds markup"));
        let parameter = "<!DOCTYPE svg [<!ENTITY % p \"x\">]><svg xmlns=\"http://www.w3.org/2000/svg\">&p;</svg>";
        assert!(refused(parameter.into()).contains("parameter entity"));
        let cdata = format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><style>{}</style></svg>", "<![CDATA[x]]>".repeat(1_000_000));
        assert!(refused(cdata.into_bytes()).contains("CDATA sections"));
        let illustrator = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generator: Adobe Illustrator 27.0.0, SVG Export Plug-In . SVG Version: 6.00 Build 0)  -->
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
	<!ENTITY ns_extend "http://ns.adobe.com/Extensibility/1.0/">
	<!ENTITY ns_ai "http://ns.adobe.com/AdobeIllustrator/10.0/">
	<!ENTITY ns_svg "http://www.w3.org/2000/svg">
	<!ENTITY ns_xlink "http://www.w3.org/1999/xlink">
]>
<svg version="1.1" xmlns:x="&ns_extend;" xmlns:i="&ns_ai;" xmlns="&ns_svg;" xmlns:xlink="&ns_xlink;" width="10mm" height="10mm"><style><![CDATA[.a{fill:none}]]></style><rect class="a" width="5" height="5"/></svg>"#;
        assert_eq!(checked_svg(illustrator.into()).unwrap(), illustrator.as_bytes());
    }

    /// U5 F4: an image or feImage that names a file is refused, whatever the prefixes of the element and of its `href`
    /// (fail closed); a `data:` image passes. S3-1: an `href` holding a reference (`&`) is refused, as is one naming an
    /// element of the drawing by `#id`.
    #[test]
    fn an_image_that_names_a_file_is_refused() {
        for href in ["/dev/zero", "picture.png", "file:///etc/hosts", "data", "#r", "&#100;ata:image/png;base64,AAAA"] {
            for (element, attribute) in [("image", "href"), ("image", "xlink:href"), ("feImage", "href"), ("x:image", "x:href")] {
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:x="urn:x"><defs><rect id="r" width="5" height="5"/><filter id="f"><{element} {attribute}="{href}"/></filter></defs><rect width="5" height="5"/></svg>"#
                );
                let why = refused(svg.into_bytes());
                assert!(why.contains("refers to the file") && why.contains("remove the image"), "{element} {attribute} {href}: {why}");
            }
        }
        let data = r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="data:image/png;base64,iVBORw0KGgo=" width="1" height="1"/><rect width="5" height="5"/></svg>"#;
        assert!(checked_svg(data.into()).is_ok());
    }

    /// R11-1, S3-1: markup the reader would reserve for or compare past the limits is refused by the pass: more `<`
    /// or `=` than 2 000 000, an element with more than 256 attributes (its own attributes, counted as read).
    #[test]
    fn markup_past_the_limits_is_refused_before_parsing() {
        let attributes: String = (0..100_000).map(|i| format!(" a{i}=\"\"")).collect();
        let wide = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><g{attributes}/></svg>"#);
        assert!(refused(wide.into_bytes()).contains("more than 256 attributes"));
        let tags = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{}</svg>"#, "<g/>".repeat(2_000_000));
        assert!(refused(tags.into_bytes()).contains("tags and other markup, more than 2000000"));
        let signs = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><text>{}</text></svg>"#, "=".repeat(2_000_000));
        assert!(refused(signs.into_bytes()).contains("`=` signs, more than 2000000"));
        // 256 attributes with `=` and `>` in their values pass; so do 1000 ordinary elements.
        let full: String = (0..256).map(|i| format!(" a{i}=\"=>\"")).collect();
        let quoted = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><g{full}/>{}</svg>"#, RECT_BODY.repeat(1000));
        assert!(checked_svg(quoted.into_bytes()).is_ok());
    }

    const RECT_BODY: &str = r#"<rect x="1" y="1" width="5" height="5" fill="none" stroke="black"/>"#;

    /// R11-2: an SVG embedded as an image is refused whole: usvg parses it again for every `use` of it. So is one
    /// typed `text/plain` (the type of a `data:` URL without one), which usvg also parses as SVG; raster images pass.
    #[test]
    fn an_embedded_drawing_is_refused_whole() {
        let inner = base64(RECT.as_bytes());
        let uses: String = (0..1000).map(|_| r##"<use href="#pic"/>"##).collect();
        for url in
            [format!("data:image/svg+xml;base64,{inner}"), format!("data:text/plain;base64,{inner}"), format!("data:;base64,{inner}")]
        {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><image id="pic" href="{url}" width="5" height="5"/></defs>{uses}</svg>"#
            );
            let why = refused(svg.into_bytes());
            assert!(why.contains("embedded drawing") && why.contains("remove the image"), "{url}: {why}");
        }
        let fe = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><filter id="f"><feImage href="data:image/svg+xml;base64,{inner}"/></filter></svg>"#
        );
        assert!(refused(fe.into_bytes()).contains("<feImage> with an embedded drawing"));
        for mime in ["image/png", "image/jpeg", "image/gif", "image/webp"] {
            let raster = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="data:{mime};base64,iVBORw0KGgo=" width="1" height="1"/></svg>"#
            );
            assert!(checked_svg(raster.into_bytes()).is_ok(), "{mime}");
        }
    }

    /// S3-1 (R12-1): an `feImage` naming an element by `#id` is refused, also when the element stands where usvg drops
    /// it (a `rect` inside `text`, after which usvg reads the file `#r`).
    #[test]
    fn fe_image_naming_an_element_is_refused() {
        let under_text = r##"<svg xmlns="http://www.w3.org/2000/svg"><text><rect id="r" width="5" height="5"/>A</text><filter id="f"><feImage href="#r"/></filter><rect width="5" height="5" filter="url(#f)"/></svg>"##;
        assert!(refused(under_text.into()).contains("refers to the file `#r`"));
        let plain = r##"<svg xmlns="http://www.w3.org/2000/svg"><rect id="r" width="5" height="5"/><filter id="f"><feImage href="#r"/></filter></svg>"##;
        assert!(refused(plain.into()).contains("refers to the file `#r`"));
    }

    /// S3-1: what only looks like a tag (in a comment, CDATA, an instruction or the doctype, with odd quotes) is no tag:
    /// alone it passes, and a real wide tag or a real image after it is still refused. What the pass cannot read as
    /// XML is refused, not left to the app.
    #[test]
    fn the_pass_reads_markup_where_the_xml_reader_does() {
        let wide: String = (0..300).map(|i| format!(" a{i}=\"\"")).collect();
        let decoys = [
            r#"<!-- <g a=" <image href="/dev/zero"/> -->"#.to_string(),
            r#"<style><![CDATA[ <g a=' <image href="/dev/zero"/> ]]></style>"#.to_string(),
            r#"<?pi <g a=" <image href="/dev/zero"/> ?>"#.to_string(),
        ];
        let doctype = r#"<!DOCTYPE svg [<!-- " --><!ENTITY e "a'b"><?pi " ?>]>"#;
        for decoy in &decoys {
            let svg = |rest: &str| format!(r#"{doctype}<svg xmlns="http://www.w3.org/2000/svg">{decoy}{rest}</svg>"#);
            assert!(checked_svg(svg("").into_bytes()).is_ok(), "{decoy}");
            assert!(refused(svg(&format!("<g{wide}/>")).into_bytes()).contains("more than 256 attributes"), "{decoy}");
            assert!(refused(svg(r#"<image href="/dev/zero"/>"#).into_bytes()).contains("refers to the file"), "{decoy}");
        }
        for bad in [
            r#"<svg xmlns="http://www.w3.org/2000/svg"><g a=b/></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg"><g a="b/></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg"><!-- open</svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg">< g/></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg"><g a="<"/></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg"><g a="1"b="2"/></svg>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg"><g>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg"/><svg/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg"><!X></svg>"#,
        ] {
            assert!(refused(bad.into()).contains("not well-formed XML near byte"), "{bad}");
        }
    }

    /// S3-1: honest drawings pass: Inkscape with a raster image (its base64 broken over lines) and `sodipodi:` and
    /// `inkscape:` attributes, a long path, text with `&lt;` and `&amp;`.
    #[test]
    fn honest_drawings_pass() {
        let d: String = (0..20_000).map(|i| format!("L{} {} ", i % 97, i % 89)).collect();
        let inkscape = format!(
            r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<svg xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" sodipodi:docname="part.svg" inkscape:version="1.3">
  <sodipodi:namedview id="nv" pagecolor="#ffffff" inkscape:zoom="1"/>
  <g inkscape:label="Layer 1" inkscape:groupmode="layer" id="layer1">
    <image width="10" height="10" preserveAspectRatio="none" xlink:href="data:image/png;base64,iVBORw0KGgo
AAAANSUhEUg==" id="img"/>
    <path d="M0 0 {d}Z" style="fill:none;stroke:#000000"/>
    <text x="1" y="1">a &lt; b &amp; c</text>
  </g>
</svg>
"##
        );
        checked_svg(inkscape.into_bytes()).unwrap();
    }

    /// S3-1: the pass is linear: 16 MiB of the inputs worst for it each take well under 2 s in a debug build.
    #[test]
    fn the_pass_is_linear() {
        let fill = |unit: &str, head: &str, tail: &str| {
            let mut s = String::from(head);
            while s.len() + unit.len() + tail.len() <= 16 * 1024 * 1024 {
                s += unit;
            }
            s + tail
        };
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg">"#;
        for input in [
            fill(r#"<g a=""/>"#, svg, "</svg>"),
            fill("&amp;", svg, "</svg>"),
            fill("x", &format!(r#"{svg}<g a=""#), r#""/></svg>"#),
            fill("<!-- -->", svg, "</svg>"),
        ] {
            let started = std::time::Instant::now();
            let _ = checked_svg(input.into_bytes());
            assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
        }
    }

    /// S4-1: a comment ends at the first `-->` after `<!--`, as roxmltree reads it: `<!-->` opens one. Read the other
    /// way, `<?x ` after it would hide what follows the comment's real end inside a false instruction.
    #[test]
    fn a_comment_ends_where_the_xml_reader_ends_it() {
        let wide: String = (0..300).map(|i| format!(" a{i}=\"\"")).collect();
        let svg = |hidden: &str| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><!--><?x --><rect width="5" height="5"/>{hidden}<!-- ?>--></svg>"#)
        };
        assert!(refused(svg(r#"<image href="/dev/zero"/>"#).into_bytes()).contains("refers to the file `/dev/zero`"));
        assert!(refused(svg(&format!("<g{wide}/>")).into_bytes()).contains("more than 256 attributes"));
        assert!(checked_svg(svg("").into_bytes()).is_ok());
        // The same in the prolog and in the doctype.
        let prolog = r#"<!--><?x --><!DOCTYPE svg [<!--><?x --><!ENTITY e "<g>"><!-- ?>-->]><svg xmlns="http://www.w3.org/2000/svg"/>"#;
        assert!(refused(prolog.into()).contains("holds markup"));
        // As roxmltree 0.20 reads them (`parse_comment`, `parse_pi`, `parse_cdata`): `<!---->` is an empty comment,
        // `<!--->x-->` a comment `->x`, `<![CDATA[]]>` an empty section, all accepted; `<?>` has no target, refused.
        for (part, accepted) in [("<!---->", true), ("<!--->x-->", true), ("<![CDATA[]]>", true), ("<?>", false), ("<?x?>", true)] {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{part}<rect width="5" height="5"/></svg>"#);
            assert_eq!(checked_svg(svg.into_bytes()).is_ok(), accepted, "{part}");
        }
    }

    /// Namespace declarations are held over the whole drawing, in each form the XML reader takes for one: a dozen on
    /// the root and one on each of 200 elements pass, the 257th is refused.
    #[test]
    fn namespace_declarations_are_held_over_the_drawing() {
        let ns = r#"xmlns="http://www.w3.org/2000/svg""#;
        let root: String = (0..12).map(|i| format!(" xmlns:n{i}=\"urn:n{i}\"")).collect();
        let honest = format!("<svg {ns}{root}>{}</svg>", format!("<g {ns}><rect n0:a=\"1\" width=\"5\" height=\"5\"/></g>").repeat(200));
        assert!(checked_svg(honest.into_bytes()).is_ok());
        for declaration in ["xmlns=\"urn:x\"", "xmlns:p=\"urn:x\"", "p:xmlns=\"urn:x\""] {
            let many = format!("<svg {ns} xmlns:p=\"urn:p\">{}</svg>", format!("<g {declaration}/>").repeat(255));
            assert!(refused(many.into_bytes()).contains("declares namespaces more than 256 times"), "{declaration}");
            let few = format!("<svg {ns} xmlns:p=\"urn:p\">{}</svg>", format!("<g {declaration}/>").repeat(254));
            assert!(checked_svg(few.into_bytes()).is_ok(), "{declaration}");
        }
    }

    /// S4-1: the depth is held here, as the app counts it (below the outermost element), whatever comments say.
    #[test]
    fn nesting_is_held_to_the_app_depth() {
        let nested =
            |levels: usize| format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#, "<g>".repeat(levels), "</g>".repeat(levels));
        assert!(checked_svg(nested(1024).into_bytes()).is_ok());
        assert!(refused(nested(1025).into_bytes()).contains("nests deeper than 1024 levels"));
        // An empty element counts as one that stays open would: 1024 levels and a leaf below them is one too deep.
        let leaf = |levels: usize| nested(levels).replacen("</g>", "<g/></g>", 1);
        assert!(checked_svg(leaf(1023).into_bytes()).is_ok());
        assert!(refused(leaf(1024).into_bytes()).contains("nests deeper than 1024 levels"));
        // A refusal shows the start of a long `href`, not all of it.
        let long = format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="{}"/></svg>"#, "a".repeat(100_000));
        assert!(refused(long.into_bytes()).len() < 1000);
        let block = format!("{}<!-->{}-->", "<g>".repeat(100), "</g>".repeat(100));
        let trick = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{}{}</svg>"#, block.repeat(11), "</g>".repeat(1100));
        assert!(refused(trick.into_bytes()).contains("nests deeper than 1024 levels"));
    }

    /// S4-2: the header of a `data:` URL is held to 256 bytes before `data-url` parses it, and the body is not copied:
    /// 16 MiB of parameters are refused and 16 MiB of base64 pass, each well within a second. Any type but
    /// `image/svg+xml` and `text/plain` passes; a tab or a line break in the header is read as the space it becomes.
    #[test]
    fn a_data_url_header_is_bounded_and_the_body_is_not_read() {
        let svg = |href: &str| format!(r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="{href}" width="1" height="1"/></svg>"#);
        let timed = |bytes: Vec<u8>| {
            let started = std::time::Instant::now();
            let result = checked_svg(bytes);
            assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
            result
        };
        // Distinct names: `data-url` compares each with those it kept, so repeated ones would cost it little.
        let names: String = (0..1_400_000).map(|i| format!(";p{i:07}=v")).collect();
        let parameters = format!("data:image/png{names},AAAA");
        match timed(svg(&parameters).into_bytes()) {
            Err(Error::Invalid(why)) => assert!(why.contains("header longer than 256 bytes"), "{why}"),
            other => panic!("expected a refusal, got {other:?}"),
        }
        let body = format!("data:image/png;base64,{}", "A".repeat(16 * 1024 * 1024));
        assert!(timed(svg(&body).into_bytes()).is_ok());
        let path = format!("/{}", "a".repeat(1000)) + ",x";
        assert!(refused(svg(&path).into_bytes()).contains("refers to the file"));
        assert!(checked_svg(svg("data:application/octet-stream,hello").into_bytes()).is_ok());
        assert!(refused(svg("data:image/svg+xml\t;base64,AAAA").into_bytes()).contains("embedded drawing"));
        assert!(refused(svg("data:#x,AAAA").into_bytes()).contains("refers to the file"));
    }

    fn base64(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..4 {
                out.push(if i <= chunk.len() { TABLE[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        out
    }
}
