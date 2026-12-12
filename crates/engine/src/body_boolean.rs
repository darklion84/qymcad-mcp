use crate::error::Error;
use crate::error::Result;
use crate::session::BodyInfo;
use crate::session::Rebuild;
use crate::session::Session;
use crate::Id;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BooleanOp {
    Cut,
    Union,
    Intersect,
}

impl BooleanOp {
    pub fn native(self) -> u8 {
        match self {
            Self::Cut => 0,
            Self::Union => 1,
            Self::Intersect => 2,
        }
    }
}

impl Serialize for BooleanOp {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::Cut => "cut",
            Self::Union => "union",
            Self::Intersect => "intersect",
        })
    }
}

#[derive(Clone, Debug)]
pub struct BodyBooleanOptions {
    pub a: Id,
    pub b: Id,
    pub op: BooleanOp,
    pub name: Option<String>,
    pub piece_names: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct BodyBooleanResult {
    pub feature: Id,
    pub body: Id,
    pub name: String,
    pub op: BooleanOp,
    pub consumed: [Id; 2],
    pub pieces: Vec<BodyInfo>,
    pub rebuild: Rebuild,
}

#[allow(unused_variables)]
impl Session {
    // PORT-STUB
    pub fn body_boolean(&mut self, options: &BodyBooleanOptions) -> Result<BodyBooleanResult> {
        Err(Error::NotPorted("body_boolean"))
    }
}
