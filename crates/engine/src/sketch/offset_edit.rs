//! Native associative sketch offsets and their persisted formula-bearing distances.

use crate::error::Error;
use crate::error::Result;
use crate::session::Session;
use crate::sketch::EditedSketch;
use crate::sketch::SketchCurveSel;
use crate::value::Num;
use crate::Id;
use qymcad_doc::{CurveSide, DimensionValue, ValueKey};
use qymcad_math::Point2;
use qymcad_ops::{GiveName, OffsetItems, OffsetTie, OpRequest, SketchOp, ValueOp};
use qymcad_value::Ident;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

/// Offset native sketch curves to the side selected by a one-time geometric hint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchOffsetSpec {
    /// Source chain, loop or individual native curves; construction chains are unsupported upstream.
    pub curves: SketchCurveSel,
    /// Nonzero distance in mm or a driving formula; a negative value reverses the selected side.
    pub distance: Num,
    /// One-time side-selection point in sketch coordinates, not a replayed driver.
    pub toward: [Num; 2],
    /// Name the created native distance only when the offset has exactly one driving dimension.
    #[serde(default)]
    pub dimension_name: Option<String>,
}

impl Session {
    /// Copy native curves at a formula-driven offset (the app's tied offset), on the side the app's own preview
    /// finds nearer `toward`; a negative distance lays the copies on the other side, as in the app.
    pub fn sketch_offset(&mut self, sketch: Id, spec: &SketchOffsetSpec) -> Result<EditedSketch> {
        let id = self.sketch_id(sketch)?;
        let entities = self.some_curves(id, &spec.curves)?;
        let distance = self.eval_num(&spec.distance)?;
        if !distance.is_finite() || distance.abs() <= 1e-9 {
            return Err(Error::Invalid("offset distance must have magnitude greater than 1e-9 mm".into()));
        }
        let toward = self.xy(&spec.toward[0], &spec.toward[1])?;
        let name = spec.dimension_name.as_deref().map(|name| self.free_dimension_name(name)).transpose()?;
        let mut op = OffsetItems { sketch: id, entities, distance: spec.distance.input()?, side: CurveSide::Left, tie: OffsetTie::Tied };
        op.side = {
            let read = self.native.read();
            let rec = read.doc().sketch(id).expect("resolved sketch");
            let side = qymcad_ops::offset_side(read.doc(), rec, &op, toward)
                .ok_or_else(|| Error::Invalid("native offset has no surviving curves at this distance".into()))?;
            // QymCAD 0.2 takes Left on a tie; 0.1.1 refused a hint equally near both copies. Same comparison as
            // 0.1.1: the app's preview lines, a lone circle by its exact radius.
            if let (Some(left), Some(right)) = (
                side_gap(read.doc(), rec, &op, distance, toward, CurveSide::Left),
                side_gap(read.doc(), rec, &op, distance, toward, CurveSide::Right),
            ) {
                if (left - right).abs() <= 1e-7 * (1.0 + distance.abs()) {
                    return Err(Error::Invalid("offset side is ambiguous; move `toward` towards the desired copy".into()));
                }
            }
            side
        };
        self.report_sketch_edit(sketch, |s, sketch| {
            let before = s.sketch_record(sketch);
            s.sketch_op(SketchOp::Offset(op), "sketch_edit")?;
            let drivers = Self::new_driving_dimensions(&before, &s.sketch_record(sketch));
            if drivers.is_empty() {
                return Err(Error::Invalid("native offset made no associative driving distance; this topology is unsupported".into()));
            }
            if let Some(name) = name {
                let [constraint] = drivers[..] else {
                    return Err(Error::Invalid(format!(
                        "dimension_name requires exactly one native offset driver; this offset has {} (use dimension_set on the reported indices)",
                        drivers.len()
                    )));
                };
                let key = ValueKey::Dimension(DimensionValue { sketch, constraint });
                s.edit(&OpRequest::Value(ValueOp::NameValue(GiveName { key, name })), "sketch_edit", serde_json::Value::Null)?;
            }
            Ok(drivers)
        })
    }

    /// A name no parameter or named value of the document holds, letter case ignored.
    fn free_dimension_name(&self, name: &str) -> Result<Ident> {
        let ident = Ident::new(name).map_err(|e| Error::Invalid(format!("invalid dimension name `{name}`: {e:?}")))?;
        let read = self.native.read();
        let doc = read.doc();
        let lower = ident.as_str().to_lowercase();
        if doc.params().iter().any(|p| p.name.as_str().to_lowercase() == lower)
            || doc.names().given().iter().any(|given| given.name.as_str().to_lowercase() == lower)
        {
            return Err(Error::Invalid(format!("dimension name `{name}` collides with an existing parameter or dimension")));
        }
        Ok(ident)
    }
}

/// How near `toward` the copies of `op` laid to `side` pass, by the app's preview lines (`qymcad_ops::offset_lines`); a
/// lone circle by its exact copy radius, whichever side lays it. `None` where that side lays no copy.
fn side_gap(
    view: qymcad_doc::DocView<'_>,
    rec: &qymcad_doc::SketchRec,
    op: &OffsetItems,
    distance: f64,
    toward: Point2,
    side: CurveSide,
) -> Option<f64> {
    if let [entity] = op.entities[..] {
        if let Some(qymcad_doc::EntityKind::Circle { centre, radius }) = rec.entities.get(entity).map(|e| &e.kind) {
            let centre = rec.point_at(*centre)?;
            let copy = radius.mm + if side == CurveSide::Left { distance.abs() } else { -distance.abs() };
            return (copy > 0.05).then(|| ((toward - centre).length() - copy).abs());
        }
    }
    let asked = OffsetItems { side, distance: qymcad_doc::ValueInput::Literal(distance.abs()), ..op.clone() };
    qymcad_ops::offset_lines(view, rec, &asked)
        .iter()
        .flat_map(|line| line.points.windows(2))
        .map(|pair| segment_distance(toward, pair[0], pair[1]))
        .reduce(f64::min)
}

fn segment_distance(p: Point2, a: Point2, b: Point2) -> f64 {
    let (x, y) = (b.x - a.x, b.y - a.y);
    let den = x * x + y * y;
    let t = if den > 0.0 { ((p.x - a.x) * x + (p.y - a.y) * y) / den } else { 0.0 }.clamp(0.0, 1.0);
    (p.x - a.x - t * x).hypot(p.y - a.y - t * y)
}
