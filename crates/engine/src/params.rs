//! Document parameters, stored and evaluated by the native session.

use crate::error::{Error, Result};
use crate::session::{words, Rebuild, Session};
use crate::value::Num;
use qymcad_doc::{AnyId, Id, ParamRec, ValueInput, ValueKey};
use qymcad_ops::{NewParam, OpRequest, SetValue, ValueOp};
use qymcad_phrase::Said;
use qymcad_value::{Formula, Ident, IdentError};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ParamInfo {
    pub name: String,
    pub expr: String,
    /// A faulty formula has no native evaluated number.
    pub value: Option<f64>,
}

impl Session {
    pub(crate) fn param_id(&self, name: &str) -> Option<Id<ParamRec>> {
        self.native.read().doc().params().iter().find(|param| param.name.as_str() == name).map(|param| param.id)
    }

    /// The holder of the stored value `key`, as refusals name a formula that reads a name.
    pub(crate) fn formula_user(&self, key: &ValueKey) -> String {
        let read = self.native.read();
        let doc = read.doc();
        match (key, qymcad_doc::value_record(key)) {
            // A sketch pattern addresses its numbers by its own id (`sketch_pattern`, `dimension_set`), as before.
            (ValueKey::SketchItem(qymcad_doc::SketchItemValue { item: qymcad_doc::SketchItem::Pattern(number), .. }), Some(sketch)) => {
                format!("feature {} `{}`", number.pattern.raw(), words().name(&qymcad_doc::display_name(&doc, sketch)))
            }
            (ValueKey::Param(id), _) => format!("parameter `{}`", words().name(&qymcad_doc::display_name(&doc, AnyId::Param(*id)))),
            (_, record) => match record {
                Some(AnyId::Param(id)) => format!("parameter `{}`", words().name(&qymcad_doc::display_name(&doc, AnyId::Param(id)))),
                Some(AnyId::Node(id)) => format!("feature {} `{}`", id.raw(), self.native_node_name(id)),
                Some(id) => format!("`{}`", words().name(&qymcad_doc::display_name(&doc, id))),
                None => "another expression".into(),
            },
        }
    }

    /// Delete a parameter, refusing while a stored expression reads it.
    pub fn param_delete(&mut self, name: &str) -> Result<()> {
        let name = name.trim();
        let read = self.native.read();
        let doc = read.doc();
        let param = doc.params().iter().find(|param| param.name.as_str() == name).ok_or_else(|| {
            let hint = doc
                .params()
                .iter()
                .find(|param| param.name.as_str().to_lowercase() == name.to_lowercase())
                .map(|param| format!("; names are case-sensitive: did you mean `{}`?", param.name.as_str()))
                .unwrap_or_default();
            Error::NotFound(format!("parameter `{name}`{hint}"))
        })?;
        let id = param.id;
        let users: std::collections::BTreeSet<_> = qymcad_doc::value_keys(&doc)
            .filter(|entry| {
                entry.key != ValueKey::Param(id)
                    && matches!(entry.value.input(), ValueInput::Formula(formula) if formula.mentions(&param.name))
            })
            .map(|entry| self.formula_user(&entry.key))
            .collect();
        if !users.is_empty() {
            return Err(Error::Invalid(format!(
                "parameter `{name}` is used by {}; change those first",
                users.into_iter().collect::<Vec<_>>().join(", ")
            )));
        }
        self.edit(&OpRequest::Value(ValueOp::RemoveParam(id)), "param_delete", serde_json::json!({"name": name}))?;
        self.refresh_volumes();
        Ok(())
    }

    /// Create or change a case-sensitive parameter and rebuild its dependents.
    pub fn param_set(&mut self, name: &str, value: &Num) -> Result<Rebuild> {
        let name = name.trim();
        let ident = Ident::new(name).map_err(|error| {
            Error::Invalid(match error {
                IdentError::Constant { .. } => format!("`{name}` is a built-in constant in expressions; choose another parameter name"),
                error => words().say(&error.phrase()),
            })
        })?;
        let input = match value {
            Num::Value(number) if number.is_finite() => ValueInput::Literal(*number),
            Num::Value(number) => return Err(Error::Expr(format!("number {number} is not finite"))),
            Num::Expr(text) => ValueInput::Formula(Formula::parse(text.trim()).map_err(|error| Error::Expr(words().say(&error.phrase())))?),
        };
        let request = match self.param_id(ident.as_str()) {
            Some(id) => ValueOp::SetValue(SetValue { key: ValueKey::Param(id), input }),
            None => {
                let read = self.native.read();
                let doc = read.doc();
                if doc.names().given().iter().any(|given| given.name == ident) {
                    return Err(Error::Invalid(format!(
                        "`{name}` is a named dimension of a sketch, not a parameter; choose another name for the parameter"
                    )));
                }
                let lower = name.to_lowercase();
                if let Some(twin) = doc.params().iter().map(|param| param.name.as_str()).find(|twin| twin.to_lowercase() == lower) {
                    return Err(Error::Invalid(format!(
                        "parameter `{twin}` already exists and `{name}` differs from it only by letter case; names are case-sensitive, so use `{twin}` to change it, or choose a clearly different name"
                    )));
                }
                if let Some(twin) = doc.names().given().iter().map(|given| given.name.as_str()).find(|twin| twin.to_lowercase() == lower) {
                    return Err(Error::Invalid(format!(
                        "named dimension `{twin}` already exists and `{name}` differs from it only by letter case; names are case-sensitive, so choose a clearly different name"
                    )));
                }
                ValueOp::AddParam(NewParam { name: ident, value: input })
            }
        };
        self.edit(&OpRequest::Value(request), "param_set", serde_json::json!({"name": name, "value": value}))?;
        self.refresh_volumes();
        Ok(self.current_rebuild())
    }

    pub fn params(&self) -> Vec<ParamInfo> {
        let read = self.native.read();
        read.doc()
            .params()
            .iter()
            .map(|param| ParamInfo {
                name: param.name.as_str().into(),
                expr: match param.value.input() {
                    ValueInput::Literal(number) => number.to_string(),
                    ValueInput::Formula(formula) => formula.text().into(),
                },
                value: read.head().evaluation.number(&ValueKey::Param(param.id)).ok(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app compares names by their bytes (`Ident` is compared as its text, and a formula reads a name under its own
    /// spelling), so `h` and `H` are two parameters there. The server's refusal of a new case twin is a guard of its own
    /// against a mistyped name (ADR 0021), and it compares by lowercase mapping: a pair that has no common lowercase
    /// (`ss` and `ß`, `σ` and `ς`) is not guarded, and the app holds it as two names, as it holds the twins.
    #[test]
    fn the_app_holds_names_of_other_case_apart_and_the_server_guards_only_lowercase_twins() {
        let mut s = Session::new_part().unwrap();
        s.param_set("h", &1.0.into()).unwrap();
        assert!(s.param_set("H", &10.0.into()).unwrap_err().to_string().contains("differs from it only by letter case"));
        let twin = NewParam { name: Ident::new("H").unwrap(), value: ValueInput::Literal(10.0) };
        s.edit(&OpRequest::Value(ValueOp::AddParam(twin)), "test", serde_json::json!(null)).unwrap();
        s.param_set("both", &crate::value::Num::Expr("h + H".into())).unwrap();
        let value = |s: &Session, name: &str| s.params().into_iter().find(|param| param.name == name).and_then(|param| param.value);
        assert_eq!((value(&s, "h"), value(&s, "H"), value(&s, "both")), (Some(1.0), Some(10.0), Some(11.0)));
        for (a, b) in [("ss", "ß"), ("σ", "ς")] {
            s.param_set(a, &1.0.into()).unwrap();
            s.param_set(b, &2.0.into()).unwrap();
            assert_eq!((value(&s, a), value(&s, b)), (Some(1.0), Some(2.0)), "{a} {b}");
        }
    }
}
