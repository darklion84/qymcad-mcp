//! Feature, sketch, body and Part label edits through the app's rename door (`qymcad_ops::rename_item_request`, the tree's
//! F2): a sketch's timeline node and its record take the name in one step; a body's label is per node and slot.

use crate::error::Error;
use crate::error::Result;
use crate::session::{words, Session};
use crate::{BodyId, Id};
use qymcad_doc::{AnyId, ComponentKind, ItemRef, Name};
use serde::Serialize;
use serde_json::json;

/// Whether a name may not hold `c`: a control character, or one that reorders, breaks or hides text, which a label
/// shows as something other than what it holds (U+202E turns the text after it around; U+200B and U+FEFF show nothing).
/// The bidirectional controls U+061C, U+200E, U+200F, U+202A-U+202E and U+2066-U+2069; the line and paragraph
/// separators U+2028 and U+2029; the invisible U+00AD, U+115F, U+1160, U+200B, U+2060-U+2064, U+206A-U+206F (format
/// controls no longer in use), U+3164, U+FEFF, U+FFA0, U+FFF9-U+FFFB, U+E0001 and U+E0020-U+E007F. Three that show
/// nothing stay, because words are spelt with them: U+200C and U+200D (Persian, the Indic scripts, emoji) and U+180E
/// (Mongolian). The one rule of every name a tool is given (a name that comes from a file is not held to it, nor is a
/// call of the engine that does not come through a tool).
pub fn refused_in_name(c: char) -> bool {
    c.is_control()
        || matches!(
            u32::from(c),
            0xAD | 0x61C
                | 0x115F
                | 0x1160
                | 0x200B
                | 0x200E
                | 0x200F
                | 0x2028..=0x202E
                | 0x2060..=0x2064
                | 0x2066..=0x206F
                | 0x3164
                | 0xFEFF
                | 0xFFA0
                | 0xFFF9..=0xFFFB
                | 0xE0001
                | 0xE0020..=0xE007F
        )
}

#[derive(Clone, Copy, Debug)]
pub enum RenameTarget {
    Feature(Id),
    Sketch(Id),
    Body(BodyId),
    Part(Id),
    Joint(Id),
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RenamedTarget {
    pub kind: &'static str,
    pub id: BodyId,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RenameResult {
    pub target: RenamedTarget,
    pub previous_name: String,
    pub name: String,
    pub display_name: String,
    pub changed: bool,
    /// Other objects reading as the same label, each by its full address (a piece as `{node, slot}`).
    pub duplicates: Vec<BodyId>,
}

impl Session {
    /// Rename one label without rebuilding geometry. A same-name request changes nothing and takes no undo step.
    pub fn rename(&mut self, target: RenameTarget, raw_name: &str) -> Result<RenameResult> {
        if raw_name.chars().any(refused_in_name) {
            return Err(Error::Invalid(
                "object name must not contain Unicode control characters or characters that reorder or hide text".into(),
            ));
        }
        let name = raw_name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("object name must not be empty after trimming".into()));
        }
        if name.parse::<Id>().is_ok() {
            return Err(Error::Invalid(format!("object name `{name}` is interpreted as an id; choose a nonnumeric name")));
        }
        let (kind, id, item) = self.rename_item(target)?;
        let previous_name = self.item_name(item);
        let changed = previous_name != name;
        if changed {
            let request = {
                let read = self.native.read();
                qymcad_ops::rename_item_request(read.doc(), item, Name::Given(name.into()), &|shown| words().name(shown))
                    .ok_or_else(|| Error::Internal("QymCAD offers no rename of this object".into()))?
            };
            self.edit(&request, "rename", json!({"target": {kind: id}, "name": raw_name}))?;
            self.refresh_volumes();
        }
        let display_name = self.item_name(item);
        let mut duplicates = self.same_name(kind, &display_name);
        duplicates.retain(|other| *other != id && Some(*other) != self.sketch_record_raw(item).map(BodyId::from));
        duplicates.sort_unstable_by_key(address);
        duplicates.dedup();
        Ok(RenameResult { target: RenamedTarget { kind, id }, previous_name, name: name.into(), display_name, changed, duplicates })
    }

    /// A timeline node by id, or by a name only timeline nodes are looked up by: a body's label naming another feature's
    /// body does not stand for a feature.
    pub fn resolve_feature(&self, reference: &str) -> Result<Id> {
        let reference = reference.trim();
        if let Ok(id) = reference.parse::<Id>() {
            return Ok(id);
        }
        let nodes = self.native.read().doc().timeline().nodes().ids().collect::<Vec<_>>();
        let found: Vec<Id> = nodes.into_iter().filter(|node| self.native_node_name(*node) == reference).map(|node| node.raw()).collect();
        match found.as_slice() {
            [id] => Ok(*id),
            [] => Err(Error::NotFound(format!("no feature named `{reference}`"))),
            _ => Err(Error::Invalid(format!("several objects are named `{reference}` ({found:?}); use the id"))),
        }
    }

    fn rename_item(&self, target: RenameTarget) -> Result<(&'static str, BodyId, ItemRef)> {
        let read = self.native.read();
        let doc = read.doc();
        Ok(match target {
            RenameTarget::Feature(id) => {
                let node = doc
                    .timeline()
                    .nodes()
                    .ids()
                    .find(|n| n.raw() == id)
                    .ok_or_else(|| Error::NotFound(format!("no feature with id {id}")))?;
                ("feature", id.into(), ItemRef::Record(AnyId::Node(node)))
            }
            RenameTarget::Sketch(id) => {
                let sketch = self.sketch_id(id).map_err(|_| Error::Invalid(format!("object {id} is not a sketch")))?;
                let node = self.sketch_node(sketch)?;
                ("sketch", node.raw().into(), ItemRef::Record(AnyId::Node(node)))
            }
            RenameTarget::Body(body) => {
                let key = self.require_current_body(body).map_err(|e| match e {
                    Error::NotFound(_) => Error::Invalid(format!("object {body} is not a body")),
                    other => other,
                })?;
                ("body", key.into(), ItemRef::Body(key.into()))
            }
            RenameTarget::Part(id) => {
                let part = doc
                    .components()
                    .store()
                    .iter()
                    .find(|c| c.id.raw() == id && c.kind == ComponentKind::Part)
                    .ok_or_else(|| Error::NotFound(format!("no part with id {id}")))?;
                ("part", id.into(), ItemRef::Record(AnyId::Component(part.id)))
            }
            RenameTarget::Joint(_) => {
                return Err(Error::Invalid(
                    "renaming a joint is not available in QymCAD 0.2: the app keeps a joint's name from its creation".into(),
                ))
            }
        })
    }

    fn item_name(&self, item: ItemRef) -> String {
        match item {
            ItemRef::Record(id) => words().name(&qymcad_doc::display_name(&self.native.read().doc(), id)),
            ItemRef::Body(body) => self.body_name(body.into()),
        }
    }

    /// The record id of a sketch node's sketch, which carries the same name and is the same object.
    fn sketch_record_raw(&self, item: ItemRef) -> Option<Id> {
        let ItemRef::Record(AnyId::Node(node)) = item else { return None };
        match self.native.read().doc().node(node).map(|n| &n.kind) {
            Some(qymcad_doc::FeatureKind::Sketch(sketch)) => Some(sketch.raw()),
            _ => None,
        }
    }

    /// Other objects of the kind's namespace that read as `name`: Parts for a Part; nodes, sketches and bodies otherwise.
    fn same_name(&self, kind: &str, name: &str) -> Vec<BodyId> {
        let read = self.native.read();
        let doc = read.doc();
        if kind == "part" {
            return doc
                .components()
                .store()
                .iter()
                .filter(|c| c.kind == ComponentKind::Part && words().name(&qymcad_doc::display_name(&doc, AnyId::Component(c.id))) == name)
                .map(|c| BodyId::from(c.id.raw()))
                .collect();
        }
        let mut ids: Vec<BodyId> =
            doc.timeline().nodes().ids().filter(|n| self.native_node_name(*n) == name).map(|n| BodyId::from(n.raw())).collect();
        ids.extend(
            read.derived()
                .bodies()
                .iter()
                .filter(|(key, body)| body.consumed_by.is_none() && self.body_name(**key) == name)
                .map(|(key, _)| BodyId::from(*key)),
        );
        ids.sort_unstable_by_key(address);
        ids.dedup();
        ids
    }
}

/// The order of body addresses: by node, then slot.
fn address(id: &BodyId) -> (Id, u32) {
    match *id {
        BodyId::Node(node) => (node, 0),
        BodyId::Piece { node, slot } => (node, slot),
    }
}

#[cfg(test)]
mod name_tests {
    use super::{refused_in_name, RenameTarget};
    use crate::assembly::part_name;
    use crate::Session;

    /// Every character the rule lists is refused at both ends of its range and inside it, and so are the control
    /// characters; the zero width joiners of Persian, the Indic scripts and emoji, letters and emoji are not.
    #[test]
    fn a_name_may_not_hold_a_character_that_reorders_or_hides_text() {
        let listed = [
            (0xAD, 0xAD),
            (0x61C, 0x61C),
            (0x115F, 0x1160),
            (0x200B, 0x200B),
            (0x200E, 0x200F),
            (0x2028, 0x202E),
            (0x2060, 0x2064),
            (0x2066, 0x206F),
            (0x3164, 0x3164),
            (0xFEFF, 0xFEFF),
            (0xFFA0, 0xFFA0),
            (0xFFF9, 0xFFFB),
            (0xE0001, 0xE0001),
            (0xE0020, 0xE007F),
        ];
        for (first, last) in listed {
            for code in first..=last {
                let c = char::from_u32(code).unwrap();
                assert!(refused_in_name(c), "U+{code:04X}");
            }
            for code in [first - 1, last + 1] {
                let c = char::from_u32(code).unwrap();
                let inside = listed.iter().any(|&(a, b)| (a..=b).contains(&code));
                assert_eq!(refused_in_name(c), inside || c.is_control(), "U+{code:04X} beside a listed range");
            }
        }
        for c in ['\u{7}', '\n', '\u{85}'] {
            assert!(refused_in_name(c), "{c:?}");
        }
        for c in ['\u{200C}', '\u{200D}', '\u{180E}', 'a', 'Ж', '\u{0634}', '\u{0915}', '😀', ' ', '-'] {
            assert!(!refused_in_name(c), "{c:?}");
        }
    }

    /// The places that take a name from a caller (`rename`, the name of an import or a sketch, a Part's name) refuse such
    /// a character in the words they use for a control character, and take a joiner.
    #[test]
    fn rename_import_and_part_names_refuse_them() {
        let mut s = Session::new_part().unwrap();
        for name in ["a\u{202E}b", "a\u{200B}b", "\u{FEFF}a", "a\u{E0067}"] {
            let error = s.rename(RenameTarget::Feature(1), name).unwrap_err().to_string();
            assert!(error.contains("control characters or characters that reorder or hide text"), "rename {name:?}: {error}");
            let error = Session::given_name(Some(name)).unwrap_err().to_string();
            assert!(error.contains("control characters or characters that reorder or hide text"), "given_name {name:?}: {error}");
            let error = part_name(name).unwrap_err().to_string();
            assert!(error.contains("control characters or characters that reorder or hide text"), "part_name {name:?}: {error}");
        }
        assert_eq!(Session::given_name(Some("a\u{200D}b")).unwrap(), Some("a\u{200D}b"));
        assert_eq!(part_name("a\u{200C}b").unwrap(), "a\u{200C}b");
    }
}
