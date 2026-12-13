//! Edit and discover native sketch, feature and sketch-item driving dimensions.
//!
//! Every number is a native [`ValueKey`]; the server's selectors (a sketch constraint index, a feature or item id with
//! a key) are a table onto those keys. Values go through `ValueOp::SetValue`, names through `NameValue`/`UnnameValue`.

use crate::error::Error;
use crate::error::Result;
use crate::session::{Rebuild, Session};
use crate::sketch::patterns::{layout_patterns, pattern_keys, step_direction};
use crate::value::Num;
use crate::Id;
use qymcad_doc::{
    Axis3, ConstraintKind, DatumNumber, DatumRec, DimMode, DimensionValue, EntityKind, FeatureField, FeatureKind, FeatureValue,
    FigureShape, RoundSize, SketchItem, SketchItemValue, SketchRec, ValueInput, ValueKey,
};
use qymcad_ops::{GiveName, OpRequest, SetValue, ValueOp};
use qymcad_value::Ident;
use serde::Serialize;

/// A dimension selected by its current sketch constraint index or native feature/item key.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(untagged)]
pub enum DimensionTarget {
    /// A dimensional constraint from `sketch_detail` (zero-based index).
    Sketch {
        /// Sketch id.
        sketch: Id,
        /// Current constraint index; persistence uses the native reference ids.
        constraint: usize,
    },
    /// A native numeric field of a feature or sketch item.
    Feature {
        /// Timeline node id, or the centre/item id for sketch item values.
        feature: Id,
        /// Native key such as `height`, `sides`, `w`, `h` or `turn` (ellipse axes are full sizes).
        key: String,
    },
}

/// A discoverable native named dimension, including its current value and sketch freedom.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DimensionInfo {
    /// Current selector, absent only for a stale or ambiguous imported sketch target.
    pub target: Option<DimensionTarget>,
    /// Stable native references, retained even for a stale imported dimension.
    pub references: Vec<Id>,
    /// Its case-sensitive name, empty for an unnamed dimension.
    pub name: String,
    /// Evaluated numeric value, absent when an imported target is gone.
    pub value: Option<f64>,
    /// Retained expression, absent for a literal sketch dimension.
    pub expression: Option<String>,
    /// Remaining degrees of freedom and redundant constraints of the owning sketch.
    pub dof: Option<(i32, i32)>,
    /// Chamfer branch for dist/d2 targets; d2 is effective only in asymmetric modes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Unit of a chamfer numeric target: mm, or deg for DistAngle d2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Orientation of a sketch pattern step, separate from its spacing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<&'static str>,
}

/// The edited dimension and the dependent geometry rebuilt atomically with it.
#[derive(Clone, Debug, Serialize)]
pub struct DimensionEdit {
    /// Current dimension state.
    pub dimension: DimensionInfo,
    /// Dependent bodies and diagnostics.
    pub rebuild: Rebuild,
}

/// The keys `dimension_set` takes on one feature or sketch item, each with its native value.
type Keys = Vec<(String, ValueKey)>;

impl Session {
    /// Resolve a feature or sketch-item reference for `dimension_set`; sketch items have ids but no names.
    pub fn dimension_feature_resolve(&self, reference: &str) -> Result<Id> {
        if let Ok(id) = reference.trim().parse::<Id>() {
            let doc = self.native.read().doc();
            let item = doc.sketches().iter().any(|s| {
                s.points.ids().any(|p| p.raw() == id)
                    || s.patterns.ids().any(|p| p.raw() == id)
                    || s.texts.ids().any(|t| t.raw() == id)
                    || s.figures.ids().any(|f| f.raw() == id)
                    || s.entities.ids().any(|e| e.raw() == id)
            });
            if item {
                return Ok(id);
            }
        }
        self.resolve(reference)
    }

    /// Every named dimension of the document, in the order the names were given.
    pub fn named_dimensions(&self) -> Vec<DimensionInfo> {
        let keys: Vec<ValueKey> = self.native.read().doc().names().given().iter().map(|given| given.key.clone()).collect();
        keys.iter().map(|key| self.dimension_info(key)).collect()
    }

    /// Set or name a dimension through the app's value doors. Errors restore the document; an empty name removes its
    /// name.
    pub fn dimension_set(&mut self, target: &DimensionTarget, value: Option<&Num>, name: Option<&str>) -> Result<DimensionEdit> {
        if value.is_none() && name.is_none() {
            return Err(Error::Invalid("dimension_set needs value or name (an empty name clears the name)".into()));
        }
        let (key, label) = self.native_dimension_target(target)?;
        let request = match value {
            Some(value) => {
                let input = self.checked_dimension_input(&key, &label, value)?;
                Some(match self.signed_step_request(&key, value)? {
                    Some(request) => request,
                    None => OpRequest::Value(ValueOp::SetValue(SetValue { key: key.clone(), input })),
                })
            }
            None => None,
        };
        let name_op = match name.map(str::trim) {
            Some("") => self.native.read().doc().names().name_of(&key).cloned().map(ValueOp::UnnameValue),
            Some(name) => self.free_name_for(&key, name)?.map(|name| ValueOp::NameValue(GiveName { key: key.clone(), name })),
            None => None,
        };
        let args = serde_json::json!({"target": target, "value": value, "name": name});
        self.edit_group("dimension_set", args, |s| {
            if let Some(op) = name_op {
                s.edit(&OpRequest::Value(op), "dimension_set", serde_json::Value::Null)?;
            }
            if let Some(request) = request {
                s.edit(&request, "dimension_set", serde_json::Value::Null)?;
            }
            s.refresh_volumes();
            Ok(())
        })?;
        Ok(DimensionEdit { dimension: self.dimension_info(&key), rebuild: self.current_rebuild() })
    }

    /// The native key of a selector, and the old server's name of the number (for its checks and texts).
    fn native_dimension_target(&self, target: &DimensionTarget) -> Result<(ValueKey, String)> {
        match target {
            DimensionTarget::Sketch { sketch, constraint } => {
                let id = self.sketch_id(*sketch)?;
                let doc = self.native.read().doc();
                let rec = doc.sketch(id).expect("resolved sketch");
                let c = rec
                    .constraints
                    .iter()
                    .nth(*constraint)
                    .ok_or_else(|| Error::NotFound(format!("constraint {constraint} in sketch {sketch}")))?;
                let dimension =
                    c.dimension().ok_or_else(|| Error::Invalid(format!("constraint {constraint} is not a dimensional constraint")))?;
                if dimension.mode != DimMode::Driving {
                    return Err(Error::Invalid("a reference measurement is not a driving dimension".into()));
                }
                let label = match c.kind {
                    ConstraintKind::Diameter { size: RoundSize::Diameter, .. } => "diameter",
                    ConstraintKind::Diameter { size: RoundSize::Radius, .. } => "radius",
                    ConstraintKind::ArcLength { .. } => "arc length",
                    _ => "",
                };
                Ok((ValueKey::Dimension(DimensionValue { sketch: id, constraint: c.id }), label.into()))
            }
            DimensionTarget::Feature { feature, key } => {
                if key == "__explicit" {
                    return Err(Error::Invalid(format!(
                        "`{key}` is the server's marker of an axis made on purpose by datum_axis, not a dimension"
                    )));
                }
                if key.starts_with("datum_dist_")
                    || key.starts_with("datum_tilt_y_")
                    || key.starts_with("datum_turn_")
                    || key.starts_with("__")
                {
                    return Err(Error::Invalid(format!(
                        "`{key}` is a label of the old server, not a dimension; QymCAD 0.2 keeps a datum's dependency in the datum's own formula"
                    )));
                }
                let keys = self.dimension_keys(*feature)?;
                let found = keys.iter().find(|(name, _)| name == key);
                found
                    .map(|(_, native)| (native.clone(), key.clone()))
                    .ok_or_else(|| Error::NotFound(format!("no numeric dimension `{key}` on feature or sketch item {feature}")))
            }
        }
    }

    /// The keys of a timeline node or a sketch item (a pattern, a text, a polygon, an ellipse, or the centre point of a
    /// polygon or an ellipse), each with a stored value.
    fn dimension_keys(&self, raw: Id) -> Result<Keys> {
        let read = self.native.read();
        let doc = read.doc();
        let keys = if let Some(node) = doc.timeline().nodes().iter().find(|node| node.id.raw() == raw) {
            let field = |field| ValueKey::Feature(FeatureValue { node: node.id, field });
            let fields = |pairs: &[(&str, FeatureField)]| pairs.iter().map(|(name, key)| (name.to_string(), field(*key))).collect();
            match &node.kind {
                FeatureKind::Revolve(_) => fields(&[("angle", FeatureField::Angle)]),
                FeatureKind::Chamfer(_) => fields(&[("dist", FeatureField::ChamferDistance), ("d2", FeatureField::ChamferSecond)]),
                FeatureKind::Shell(_) | FeatureKind::Thicken(_) => fields(&[("thickness", FeatureField::Thickness)]),
                FeatureKind::Draft(_) => fields(&[("angle", FeatureField::Angle)]),
                FeatureKind::PushFace(_) => fields(&[("dist", FeatureField::Distance)]),
                FeatureKind::OffsetSurface(_) => fields(&[("dist", FeatureField::OffsetDistance)]),
                FeatureKind::Stitch(_) => fields(&[("tol", FeatureField::StitchTolerance)]),
                FeatureKind::MeshRecognised(_) => fields(&[
                    ("tol", FeatureField::RecogniseTolerance),
                    ("sharp", FeatureField::SharpAngle),
                    ("simplify", FeatureField::Simplify),
                ]),
                FeatureKind::MeshSolid(_) => fields(&[("simplify", FeatureField::Simplify)]),
                FeatureKind::SplitFace(_) => fields(&[("offset", FeatureField::SplitOffset)]),
                FeatureKind::Thread(spec) => {
                    let stored = crate::thread::thread_values(spec);
                    crate::thread::THREAD_KEYS
                        .iter()
                        .filter(|(key, _)| stored.iter().any(|(stored, _)| key == stored))
                        .map(|(key, native)| (key.to_string(), field(*native)))
                        .collect()
                }
                FeatureKind::Hole(_) => fields(&[
                    ("diameter", FeatureField::Diameter),
                    ("depth", FeatureField::HoleDepth),
                    ("dia2", FeatureField::SecondDiameter),
                    ("depth2", FeatureField::SecondDepth),
                    ("off_u", FeatureField::ShiftU),
                    ("off_v", FeatureField::ShiftV),
                ]),
                FeatureKind::Primitive(spec) => fields(crate::primitive::primitive_fields(&spec.shape).1),
                FeatureKind::Prism(_) => {
                    vec![("height".into(), field(FeatureField::Distance)), ("down".into(), field(FeatureField::SecondDistance))]
                }
                FeatureKind::Fillet(_) => vec![("radius".into(), field(FeatureField::Radius)), ("r".into(), field(FeatureField::Radius))],
                FeatureKind::LinearArray(_) | FeatureKind::CircularArray(_) | FeatureKind::Move(_) | FeatureKind::SplitBody(_) => {
                    crate::copies_keys::copy_keys(&node.kind).into_iter().map(|(name, key)| (name, field(key))).collect()
                }
                kind => match DatumRec::held_by(kind) {
                    Some(datum @ DatumRec::Plane(_)) => [
                        ("dist", DatumNumber::Offset),
                        ("tilt_x", DatumNumber::TiltX),
                        ("tilt_y", DatumNumber::TiltY),
                        ("turn", DatumNumber::Turn),
                    ]
                    .into_iter()
                    .map(|(name, number)| (name.to_string(), datum.key(number)))
                    .collect(),
                    Some(DatumRec::Point(point))
                        if doc.point(point).is_some_and(|rec| matches!(rec.def, qymcad_doc::PointDef::AtVertex { .. })) =>
                    {
                        return Err(Error::Invalid(format!(
                            "datum point {raw} stands on a body vertex; it holds no coordinates of its own, QymCAD 0.2 places it at the vertex (F-174). Make a new point with `at`, or move the body's geometry"
                        )));
                    }
                    Some(datum @ DatumRec::Point(_)) => [("x", Axis3::X), ("y", Axis3::Y), ("z", Axis3::Z)]
                        .into_iter()
                        .map(|(name, axis)| (name.into(), datum.key(DatumNumber::At(axis))))
                        .collect(),
                    // A manual axis holds its point and direction as QymCAD 0.2 values (`DatumNumber::At`,
                    // `DatumNumber::Direction`); an axis on points, an edge or a face holds no numbers.
                    Some(datum @ DatumRec::Axis(axis))
                        if doc.axis(axis).is_some_and(|rec| matches!(rec.def, qymcad_doc::AxisDef::Manual { .. })) =>
                    {
                        [("x", Axis3::X), ("y", Axis3::Y), ("z", Axis3::Z)]
                            .into_iter()
                            .flat_map(|(name, axis)| {
                                [
                                    (format!("o{name}"), datum.key(DatumNumber::At(axis))),
                                    (format!("d{name}"), datum.key(DatumNumber::Direction(axis))),
                                ]
                            })
                            .collect()
                    }
                    Some(DatumRec::Axis(_)) => {
                        return Err(Error::Invalid(format!(
                            "datum axis {raw} follows two datum points, an edge or a face and holds no numbers of its own: edit the datum points' x, y, z, or make a new axis"
                        )));
                    }
                    _ => {
                        return Err(Error::Invalid(format!(
                            "dimension_set does not reach the numbers of {} features in the QymCAD 0.2 port yet (feature {raw})",
                            crate::info::timeline_kind(kind)
                        )))
                    }
                },
            }
        } else {
            doc.sketches().iter().flat_map(|rec| item_keys(rec, raw)).collect()
        };
        let mut seen = std::collections::BTreeSet::new();
        for (name, _) in &keys {
            if !seen.insert(name) && !doc.timeline().nodes().ids().any(|n| n.raw() == raw) {
                let items = keys.iter().filter(|(n, _)| n == name).count();
                return Err(Error::Invalid(format!(
                    "sketch item {raw} is the centre of {items} curves with a `{name}`; give the curve id (sketch_info) instead"
                )));
            }
        }
        Ok(keys.into_iter().filter(|(_, key)| qymcad_doc::stored_value(&doc, key).is_some()).collect())
    }

    /// The input a value stands for, checked by the old server's rules that do not depend on QymCAD.
    fn checked_dimension_input(&self, key: &ValueKey, label: &str, value: &Num) -> Result<ValueInput> {
        let input = value.input()?;
        let evaluated = self.eval_num(value)?;
        match key {
            ValueKey::SketchItem(SketchItemValue { item: SketchItem::PolygonSides(_), .. })
                if evaluated.fract() != 0.0 || !(3.0..=64.0).contains(&evaluated) =>
            {
                return Err(Error::Invalid(format!("a polygon needs an integral side count in 3..=64, got {evaluated}")));
            }
            ValueKey::SketchItem(SketchItemValue {
                sketch,
                item: SketchItem::EllipseWidth(entity) | SketchItem::EllipseHeight(entity) | SketchItem::EllipseTurn(entity),
            }) if self.is_elliptical_arc(*sketch, *entity) => {
                return Err(Error::Invalid(format!(
                    "QymCAD 0.2 does not hold the end angles of an elliptical arc: a new `{label}` would move its ends along the curve; remove and recreate the arc"
                )));
            }
            ValueKey::SketchItem(SketchItemValue { item: SketchItem::Pattern(_), .. }) => {
                self.check_pattern_count(key, label, evaluated)?;
            }
            ValueKey::Datum(datum) => match datum.record() {
                DatumRec::Point(_) | DatumRec::Axis(_) => {
                    crate::datum_point::check_coordinate(label, evaluated)?;
                    if let qymcad_doc::DatumValue::Axis { datum, field: DatumNumber::Direction(edited) } = *datum {
                        // As at creation: the other two components as they evaluate now, with the new one.
                        let read = self.native.read();
                        let length: f64 = [Axis3::X, Axis3::Y, Axis3::Z]
                            .into_iter()
                            .map(|axis| {
                                let key = DatumRec::Axis(datum).key(DatumNumber::Direction(axis));
                                if axis == edited {
                                    evaluated.abs()
                                } else {
                                    read.head().evaluation.number(&key).map_or(0.0, f64::abs)
                                }
                            })
                            .sum();
                        if length < 1e-9 {
                            return Err(Error::Invalid("axis direction has no length".into()));
                        }
                    }
                }
                _ => crate::native_features::check_datum_value(label, evaluated)?,
            },
            ValueKey::Feature(value) => self.check_feature_input(value, evaluated, label)?,
            _ => {}
        }
        if ["diameter", "radius", "arc length"].contains(&label) && evaluated <= 0.0 {
            return Err(Error::Invalid(format!("{label} must be positive, got {evaluated}")));
        }
        // A prism's `height` is QymCAD's signed distance, against the sketch normal when negative: written, reported and
        // read by other formulas as the same number (QymCAD 0.2 has no side flag on a one-sided prism).
        Ok(input)
    }

    /// Whether the curve is an elliptical arc, whose end angles QymCAD 0.2 does not hold.
    fn is_elliptical_arc(&self, sketch: qymcad_doc::Id<SketchRec>, entity: qymcad_doc::Id<qymcad_doc::EntityRec>) -> bool {
        let doc = self.native.read().doc();
        doc.sketch(sketch)
            .and_then(|rec| rec.entities.get(entity))
            .is_some_and(|row| matches!(row.kind, EntityKind::Ellipse { span: Some(_), .. }))
    }

    fn check_feature_input(&self, value: &FeatureValue, evaluated: f64, label: &str) -> Result<()> {
        use FeatureField::*;
        let read = self.native.read();
        let doc = read.doc();
        let Some(node) = doc.node(value.node) else {
            return Ok(());
        };
        let number = |field| read.head().evaluation.number(&ValueKey::Feature(FeatureValue { node: value.node, field })).ok();
        match (&node.kind, value.field) {
            (FeatureKind::Prism(_), SecondDistance) => {
                crate::native_features::extrude_down(evaluated, false)?;
            }
            // A reversed revolve holds QymCAD's signed angle, like a reversed prism its signed distance.
            (FeatureKind::Revolve(_), Angle) if !(evaluated.abs() > 0.0 && evaluated.abs() <= 360.0) => {
                return Err(Error::Invalid(format!("angle must be in (0, 360] (negative: against the direction), got {evaluated}")));
            }
            (FeatureKind::Chamfer(spec), ChamferSecond) if matches!(spec.size, qymcad_doc::ChamferSize::DistanceAngle { .. }) => {
                crate::native_finish::chamfer_angle(evaluated)?;
            }
            (FeatureKind::Chamfer(_), ChamferDistance | ChamferSecond) if evaluated <= 0.0 => {
                let key = if value.field == ChamferDistance { "distance" } else { "d2" };
                return Err(Error::Invalid(format!("chamfer {key} must be positive, got {evaluated}")));
            }
            (FeatureKind::Draft(_), Angle) => {
                crate::face_edits::draft_angle(evaluated)?;
            }
            (FeatureKind::Thicken(spec), Thickness) if self.thickens_a_sheet(spec) => {
                crate::face_edits::sheet_thickness(evaluated)?;
            }
            (FeatureKind::Thicken(_), Thickness) => {
                crate::face_edits::thicken_thickness(evaluated)?;
            }
            (FeatureKind::OffsetSurface(_), OffsetDistance) => {
                crate::surfaces::offset_distance(evaluated)?;
            }
            (FeatureKind::Stitch(_), StitchTolerance) => {
                crate::surfaces::stitch_tolerance(evaluated)?;
            }
            (FeatureKind::MeshRecognised(_) | FeatureKind::MeshSolid(_), RecogniseTolerance | SharpAngle | Simplify) => {
                let key = match value.field {
                    RecogniseTolerance => "tol",
                    SharpAngle => "sharp",
                    _ => "simplify",
                };
                crate::mesh_recognise::check_value(key, evaluated)?;
            }
            (FeatureKind::SplitFace(_), SplitOffset) if !evaluated.is_finite() => {
                return Err(Error::Invalid(format!("split_face offset must be a finite number, got {evaluated}")));
            }
            (FeatureKind::PushFace(_), Distance) if evaluated == 0.0 => {
                return Err(Error::Invalid("push distance must not be zero".into()));
            }
            (FeatureKind::Thread(_), field) => {
                if let Some((key, _)) = crate::thread::THREAD_KEYS.iter().find(|(_, f)| *f == field) {
                    crate::thread::validate(key, evaluated)?;
                }
            }
            (FeatureKind::Shell(_), Thickness) if evaluated <= 0.0 => {
                return Err(Error::Invalid(format!("shell thickness must be positive, got {evaluated}")));
            }
            (FeatureKind::Hole(_), Diameter | HoleDepth | SecondDiameter | SecondDepth) if evaluated <= 0.0 => {
                return Err(Error::Invalid(format!("{label} must be positive, got {evaluated}")));
            }
            (FeatureKind::LinearArray(_) | FeatureKind::CircularArray(_), Count(_) | Angle) => {
                crate::copies_keys::check_copy_input(&node.kind, value.field, evaluated, &number)?;
            }
            (FeatureKind::Primitive(spec), _) => {
                let (kind, fields) = crate::primitive::primitive_fields(&spec.shape);
                let current = |key: &str| fields.iter().find(|(name, _)| *name == key).and_then(|(_, field)| number(*field));
                // Only refuse newly introduced violations on imported bodies already outside the old limits.
                let before = crate::primitive::primitive_faults(kind, &current);
                let after = crate::primitive::primitive_faults(kind, &|key| if key == label { Some(evaluated) } else { current(key) });
                if let Some(error) = after.into_iter().find(|error| !before.contains(error)) {
                    return Err(error);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A name for `key`: `None` when it already has it. Refuses an invalid name and one another value or a parameter
    /// holds, letter case ignored.
    fn free_name_for(&self, key: &ValueKey, name: &str) -> Result<Option<Ident>> {
        let ident = Ident::new(name).map_err(|e| Error::Invalid(format!("invalid dimension name `{name}`: {e:?}")))?;
        let doc = self.native.read().doc();
        if doc.names().name_of(key) == Some(&ident) {
            return Ok(None);
        }
        let lower = name.to_lowercase();
        let params = doc.params().iter().map(|p| ("parameter", p.name.as_str().to_string()));
        let named = doc.names().given().iter().filter(|g| g.key != *key).map(|g| ("named dimension", g.name.as_str().to_string()));
        if let Some((kind, existing)) = params.chain(named).find(|(_, existing)| existing.to_lowercase() == lower) {
            return Err(Error::Invalid(format!(
                "dimension name `{name}` collides with existing {kind} `{existing}` (names differing only by letter case are refused)"
            )));
        }
        Ok(Some(ident))
    }

    /// The selector, value, formula, name and sketch freedom of a native value.
    fn dimension_info(&self, key: &ValueKey) -> DimensionInfo {
        let (target, references, sketch) = self.dimension_selector(key);
        let read = self.native.read();
        let doc = read.doc();
        let expression = qymcad_doc::stored_value(&doc, key).and_then(|value| match value.input() {
            ValueInput::Formula(formula) => Some(formula.text().into()),
            ValueInput::Literal(_) => None,
        });
        let value = read.head().evaluation.number(key).ok();
        let (mode, unit) = match key {
            ValueKey::Feature(FeatureValue { node, field })
                if matches!(field, FeatureField::ChamferDistance | FeatureField::ChamferSecond) =>
            {
                if let Some(FeatureKind::Chamfer(spec)) = doc.node(*node).map(|node| &node.kind) {
                    let (mode, second_unit) = crate::native_finish::chamfer_mode(&spec.size);
                    (Some(mode.into()), Some(if *field == FeatureField::ChamferSecond { second_unit } else { "mm" }.into()))
                } else {
                    (None, None)
                }
            }
            _ => (None, None),
        };
        DimensionInfo {
            target,
            references,
            name: doc.names().name_of(key).map(|n| n.as_str().to_string()).unwrap_or_default(),
            value,
            expression,
            dof: sketch.and_then(|node| self.sketch_detail(node).ok()).map(|detail| detail.summary.dof),
            mode,
            unit,
            direction: step_direction(&doc, key),
        }
    }

    /// The server's selector of a native value, its references and the node of the sketch that holds it.
    fn dimension_selector(&self, key: &ValueKey) -> (Option<DimensionTarget>, Vec<Id>, Option<Id>) {
        let doc = self.native.read().doc();
        let sketch_node = |sketch| self.sketch_node(sketch).ok().map(qymcad_doc::Id::raw);
        let owner = match key {
            ValueKey::Dimension(DimensionValue { sketch, constraint }) => {
                let node = sketch_node(*sketch);
                let index = doc.sketch(*sketch).and_then(|rec| rec.constraints.ids().position(|c| c == *constraint));
                let target = node.zip(index).map(|(sketch, constraint)| DimensionTarget::Sketch { sketch, constraint });
                return (target, vec![constraint.raw()], node);
            }
            ValueKey::Feature(value) => Some(value.node.raw()),
            ValueKey::Datum(value) => {
                doc.timeline().nodes().iter().find(|node| DatumRec::held_by(&node.kind) == Some(value.record())).map(|node| node.id.raw())
            }
            ValueKey::SketchItem(SketchItemValue { item, .. }) => Some(match item {
                SketchItem::Pattern(number) => number.pattern.raw(),
                SketchItem::TextHeight(text) => text.raw(),
                SketchItem::PolygonSides(figure) | SketchItem::PolygonTurn(figure) => figure.raw(),
                SketchItem::EllipseWidth(entity) | SketchItem::EllipseHeight(entity) | SketchItem::EllipseTurn(entity) => entity.raw(),
            }),
            _ => None,
        };
        let sketch = match key {
            ValueKey::SketchItem(value) => sketch_node(value.sketch),
            _ => None,
        };
        let target = owner.and_then(|feature| {
            let keys = self.dimension_keys(feature).ok()?;
            keys.into_iter().find(|(_, k)| k == key).map(|(key, _)| DimensionTarget::Feature { feature, key })
        });
        (target, Vec::new(), sketch)
    }
}

/// The keys of the sketch item `raw` of one sketch: a pattern, a text, a polygon (its figure), an ellipse (its curve),
/// or a point that is the centre of polygons and ellipses.
fn item_keys(rec: &SketchRec, raw: Id) -> Keys {
    let item = |item| ValueKey::SketchItem(SketchItemValue { sketch: rec.id, item });
    let mut keys = Keys::new();
    if let Some(pattern) = layout_patterns(rec).find(|p| p.id.raw() == raw) {
        keys.extend(pattern_keys(rec.id, pattern));
    }
    if let Some(text) = rec.texts.ids().find(|t| t.raw() == raw) {
        keys.push(("height".into(), item(SketchItem::TextHeight(text))));
    }
    let point = rec.points.ids().find(|p| p.raw() == raw);
    let centre = |entity: qymcad_doc::Id<qymcad_doc::EntityRec>| {
        rec.entities.get(entity).and_then(|e| e.kind.points().first().copied()).filter(|c| Some(*c) == point)
    };
    for figure in rec.figures.iter() {
        if let FigureShape::Polygon(frame) = &figure.shape {
            if figure.id.raw() == raw || centre(frame.circle).is_some() {
                keys.push(("sides".into(), item(SketchItem::PolygonSides(figure.id))));
                keys.push(("turn".into(), item(SketchItem::PolygonTurn(figure.id))));
            }
        }
    }
    for entity in rec.entities.iter().filter(|e| matches!(e.kind, EntityKind::Ellipse { .. })) {
        if entity.id.raw() == raw || centre(entity.id).is_some() {
            keys.push(("w".into(), item(SketchItem::EllipseWidth(entity.id))));
            keys.push(("h".into(), item(SketchItem::EllipseHeight(entity.id))));
            keys.push(("turn".into(), item(SketchItem::EllipseTurn(entity.id))));
        }
    }
    keys
}

impl Session {
    /// Whether a thicken's source is a sheet. A built source says it itself: a profile cut through a sheet is a Prism
    /// node whose body is a sheet (R7-8). A source past the rollback marker is not built (round D3, D3-10): the record
    /// of the node that makes it answers; a profile operation on another body answers by that body, and an unknown one
    /// by the sheet's wider rule, which the call boundary narrows to the solid's once the source is built.
    pub(crate) fn thickens_a_sheet(&self, spec: &qymcad_doc::ThickenFeature) -> bool {
        use qymcad_doc::{Combine, Target};
        let read = self.native.read();
        let doc = read.doc();
        let mut body = qymcad_rebuild::BodyKey::from(spec.source);
        // Down a chain of operations, each on the body of the one before it in the timeline.
        for _ in 0..doc.timeline().order().len() + 1 {
            if let Some(built) = read.derived().body(body) {
                return built.sheet == qymcad_rebuild::Sheetness::Sheet;
            }
            let combine = match doc.timeline().node(body.node).map(|node| &node.kind) {
                Some(FeatureKind::FaceCopy(_) | FeatureKind::OffsetSurface(_) | FeatureKind::Patch(_) | FeatureKind::Trim(_)) => {
                    return true
                }
                Some(FeatureKind::Loft(loft)) => return loft.result == qymcad_doc::LoftResult::Surface,
                Some(FeatureKind::Prism(spec)) => &spec.combine,
                Some(FeatureKind::Revolve(spec)) => &spec.combine,
                Some(FeatureKind::Sweep(spec)) => &spec.combine,
                Some(FeatureKind::Primitive(spec)) => &spec.combine,
                Some(
                    FeatureKind::Fillet(_)
                    | FeatureKind::Chamfer(_)
                    | FeatureKind::Shell(_)
                    | FeatureKind::Draft(_)
                    | FeatureKind::Hole(_)
                    | FeatureKind::Thread(_)
                    | FeatureKind::PushFace(_)
                    | FeatureKind::Thicken(_)
                    | FeatureKind::BodyBoolean(_),
                ) => return false,
                _ => return true,
            };
            body = match combine {
                Combine::NewBody => return false,
                // A profile operation keeps the kind of the body it works on: a cut through a sheet leaves a sheet.
                Combine::Add(Target::Piece(on)) | Combine::Cut(Target::Piece(on)) | Combine::Intersect(Target::Piece(on)) => (*on).into(),
                _ => return true,
            };
        }
        true
    }
}
