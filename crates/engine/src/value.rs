//! `Num`: a number or an expression over the document's parameters.

use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// Number (mm or degrees) or parameter expression, e.g. `"w/2"` (keeps the part parametric).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Num {
    Value(f64),
    Expr(String),
}

impl Num {
    /// The expression as stored in the document: trimmed; names keep their case (QymCAD matches them exactly). `None` for numbers.
    pub fn expr(&self) -> Option<String> {
        match self {
            Num::Value(_) => None,
            Num::Expr(s) => Some(normalize_expr(s)),
        }
    }
}

impl From<f64> for Num {
    fn from(v: f64) -> Self {
        Num::Value(v)
    }
}

impl From<&str> for Num {
    fn from(s: &str) -> Self {
        Num::Expr(s.to_string())
    }
}

pub(crate) fn normalize_expr(s: &str) -> String {
    s.trim().to_string()
}

impl Num {
    pub(crate) fn input(&self) -> crate::error::Result<qymcad_doc::ValueInput> {
        use qymcad_doc::ValueInput;
        match self {
            Self::Value(n) if n.is_finite() => Ok(ValueInput::Literal(*n)),
            Self::Value(n) => Err(crate::Error::Expr(format!("number {n} is not finite"))),
            Self::Expr(text) => ValueInput::of_text(text.trim())
                .map_err(|error| crate::Error::Expr(crate::session::words().say(&qymcad_phrase::Said::phrase(&error)))),
        }
    }

    pub(crate) fn negated(&self) -> Self {
        match self {
            Self::Value(n) => Self::Value(-n),
            Self::Expr(text) => Self::Expr(format!("-({text})")),
        }
    }
}

impl crate::Session {
    pub(crate) fn eval_num(&self, value: &Num) -> crate::error::Result<f64> {
        value
            .input()?
            .number(self.native.read().head().evaluation.as_ref())
            .map_err(|error| crate::Error::Expr(crate::session::words().say(&qymcad_phrase::Said::phrase(&error))))
    }
}
