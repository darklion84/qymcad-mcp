//! The check of an SVG drawing before the app reads it. QymCAD 0.2 reads SVG through usvg 0.45.1
//! (`qymcad-io/src/drawing/svg_read.rs`): a compressed drawing is decompressed without a limit, the XML is parsed by
//! roxmltree 0.20 with the DTD allowed (entities expand without a bound on their number at the top level), and the
//! `href` of an `image` or `feImage` that is no `data:` URL is read as a file path, whole, relative to the server's
//! working folder (`usvg/src/parser/image.rs`, `default_string_resolver`). The server refuses such a drawing before
//! the app sees it, and hands the app the decompressed bytes it checked. usvg 0.45.1 opens no other file: `use` and
//! the other links name elements of the same document, `xml-stylesheet` is not read, and its font database is empty
//! (`Options::default()`).

use crate::error::{Error, Result};
use crate::sketch_import::MAX_IMPORT_BYTES;
use std::io::Read;

/// The most XML nodes (elements, texts, comments) of a drawing; usvg itself keeps at most 1 000 000 elements.
pub(crate) const MAX_SVG_NODES: u32 = 2_000_000;
/// The most references to declared entities, and the most bytes they may expand to together; an Illustrator drawing
/// declares a few namespace entities and refers to each once or twice.
pub(crate) const MAX_ENTITY_REFERENCES: usize = 1024;
pub(crate) const MAX_ENTITY_EXPANSION: usize = 1024 * 1024;
/// The most CDATA sections: the XML reader joins adjacent ones by copying, which grows with their number squared.
pub(crate) const MAX_CDATA_SECTIONS: usize = 64;

const GZIP_MAGIC: &[u8] = &[0x1f, 0x8b];
/// The entities XML predefines: a reference to one expands to a single character.
const PREDEFINED: [&str; 5] = ["amp", "lt", "gt", "quot", "apos"];

/// The bytes of an SVG drawing to give the app: decompressed, and refused when they hold anything that would make the
/// app's reader read a file or expand past the limits above.
pub(crate) fn checked_svg(bytes: Vec<u8>) -> Result<Vec<u8>> {
    let data = decompressed(bytes)?;
    check_xml(&data, true)?;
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

/// Parse the drawing as usvg does (roxmltree 0.20 with the DTD allowed) under the limits above, and refuse an image
/// that names a file. A drawing that is not UTF-8 or not XML is left to the app, whose reader refuses it in its words
/// before it reads anything. `images` is false inside an SVG embedded as an image, where usvg reads no image.
fn check_xml(data: &[u8], images: bool) -> Result<()> {
    let Ok(text) = std::str::from_utf8(data) else { return Ok(()) };
    bound_expansion(text)?;
    let options = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: MAX_SVG_NODES };
    let doc = match roxmltree::Document::parse_with_options(text, options) {
        Ok(doc) => doc,
        Err(roxmltree::Error::NodesLimitReached) => {
            return Err(Error::Invalid(format!("the SVG drawing has more than {MAX_SVG_NODES} XML nodes; nothing was read")))
        }
        Err(_) => return Ok(()),
    };
    if !images {
        return Ok(());
    }
    for node in doc.descendants().filter(|node| matches!(node.tag_name().name(), "image" | "feImage")) {
        for href in node.attributes().filter(|attribute| attribute.name() == "href") {
            let Ok(url) = data_url::DataUrl::process(href.value()) else {
                return Err(Error::Invalid(format!(
                    "the SVG drawing has an <{}> that refers to the file `{}`; files a drawing refers to are not read \
                     (images are not imported anyway): remove the image from the drawing and import it again",
                    node.tag_name().name(),
                    href.value()
                )));
            };
            // An SVG embedded as an image is parsed by usvg in turn: the same limits hold for it.
            let mime = url.mime_type();
            if (mime.type_ == "image" && mime.subtype == "svg+xml") || (mime.type_ == "text" && mime.subtype == "plain") {
                if let Ok((embedded, _)) = url.decode_to_vec() {
                    let embedded = decompressed(embedded)?;
                    check_xml(&embedded, false)?;
                }
            }
        }
    }
    Ok(())
}

/// Refuse a drawing whose declared entities could expand past the limits, before the XML reader expands them. Fails
/// closed: every `<!ENTITY` in the text counts as a declaration, wherever it stands; every `&name;` that is not
/// predefined counts as a reference; an entity whose value refers to another is refused (nesting multiplies).
fn bound_expansion(text: &str) -> Result<()> {
    let refused = |why: String| Err(Error::Invalid(format!("the SVG drawing {why}; nothing was read")));
    let cdata = text.matches("<![CDATA[").count();
    if cdata > MAX_CDATA_SECTIONS {
        return refused(format!("has {cdata} CDATA sections, more than {MAX_CDATA_SECTIONS}"));
    }
    if !text.contains("<!ENTITY") {
        return Ok(()); // with nothing declared, a reference is an error of the reader, not an expansion
    }
    let mut longest = 0;
    for (at, _) in text.match_indices("<!ENTITY") {
        let rest = text[at + "<!ENTITY".len()..].trim_start_matches(is_xml_space);
        let rest = rest.strip_prefix('%').unwrap_or(rest).trim_start_matches(is_xml_space);
        let rest = rest.trim_start_matches(|c: char| !is_xml_space(c) && c != '"' && c != '\'');
        let rest = rest.trim_start_matches(is_xml_space);
        let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue }; // external: no value
        let Some(end) = rest[1..].find(quote) else { return refused("has an entity declaration without its end".into()) };
        let value = &rest[1..1 + end];
        if references(value) > 0 {
            return refused("declares an entity whose value refers to another entity".into());
        }
        longest = longest.max(value.len());
    }
    let count = references(text);
    if count > MAX_ENTITY_REFERENCES {
        return refused(format!("refers to declared entities {count} times, more than {MAX_ENTITY_REFERENCES}"));
    }
    if count.saturating_mul(longest) > MAX_ENTITY_EXPANSION {
        return refused(format!("could expand its entities past {MAX_ENTITY_EXPANSION} bytes"));
    }
    Ok(())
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

fn is_xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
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
    /// Illustrator drawing and a plain DOCTYPE pass.
    #[test]
    fn entity_expansion_is_bounded_and_illustrator_entities_pass() {
        let laughs = format!(
            "<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY a \"{}\">]><svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>",
            "<g/>".repeat(25_000),
            "&a;".repeat(100_000)
        );
        let started = std::time::Instant::now();
        assert!(refused(laughs.into_bytes()).contains("more than 1024"));
        let nested = "<!DOCTYPE svg [<!ENTITY a \"xx\"><!ENTITY b \"&a;&a;\">]><svg xmlns=\"http://www.w3.org/2000/svg\">&b;</svg>";
        assert!(refused(nested.into()).contains("refers to another entity"));
        let wide = format!(
            "<!DOCTYPE svg [<!ENTITY a '{}'>]><svg xmlns=\"http://www.w3.org/2000/svg\"><text>{}</text></svg>",
            "x".repeat(4096),
            "&a;".repeat(1000)
        );
        assert!(refused(wide.into_bytes()).contains("past 1048576 bytes"));
        let cdata = format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><style>{}</style></svg>", "<![CDATA[x]]>".repeat(1_000_000));
        assert!(refused(cdata.into_bytes()).contains("CDATA sections"));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        let illustrator = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
	<!ENTITY ns_extend "http://ns.adobe.com/Extensibility/1.0/">
	<!ENTITY ns_ai "http://ns.adobe.com/AdobeIllustrator/10.0/">
	<!ENTITY ns_svg "http://www.w3.org/2000/svg">
	<!ENTITY ns_xlink "http://www.w3.org/1999/xlink">
]>
<svg version="1.1" xmlns:x="&ns_extend;" xmlns:i="&ns_ai;" xmlns="&ns_svg;" xmlns:xlink="&ns_xlink;" width="10mm" height="10mm"><style><![CDATA[.a{fill:none}]]></style><rect class="a" width="5" height="5"/></svg>"#;
        assert_eq!(checked_svg(illustrator.into()).unwrap(), illustrator.as_bytes());
    }

    /// U5 F4: an image or feImage that names a file is refused, whatever its namespace prefix; a `data:` image passes,
    /// and an SVG embedded as one is held to the same limits.
    #[test]
    fn an_image_that_names_a_file_is_refused() {
        for href in ["/dev/zero", "picture.png", "file:///etc/hosts", "data"] {
            for (element, attribute) in [("image", "href"), ("image", "xlink:href"), ("feImage", "href"), ("x:image", "x:href")] {
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:x="urn:x"><defs><filter id="f"><{element} {attribute}="{href}"/></filter></defs><rect width="5" height="5"/></svg>"#
                );
                let why = refused(svg.into_bytes());
                assert!(why.contains("refers to the file") && why.contains("remove the image"), "{element} {attribute} {href}: {why}");
            }
        }
        let data = r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="data:image/png;base64,iVBORw0KGgo=" width="1" height="1"/><rect width="5" height="5"/></svg>"#;
        assert!(checked_svg(data.into()).is_ok());
        let laughs = format!("<!DOCTYPE svg [<!ENTITY a \"<g/>\">]><svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>", "&a;".repeat(5000));
        let embedded = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="data:image/svg+xml;base64,{}"/></svg>"#,
            base64(laughs.as_bytes())
        );
        assert!(refused(embedded.into_bytes()).contains("more than 1024"));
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
