//! Native sketch requests and shared reads for sketch-based features.

use super::outlines::ContourOutlineReader;
use super::{BaseName, PlaneRef};
use crate::error::Result;
use crate::{Error, Id, Num, Rebuild, Session};
use qymcad_doc::{
    AnyId, BasePlane, ComponentRec, ContourClosure, DimLabel, DimMode, DistanceAxis, EntityUse, Id as NativeId, LabelAlong, LabelStand,
    LaidCurves, Name, SketchPointRec, SketchRec, ValueInput,
};
use qymcad_math::Point2;
use qymcad_ops::{
    AddConstraint, AddDimension, DrawShape, FaceRef, HeldSize, HeldTie, NewSketch, OpRequest, Shape, SketchOp, SketchSeat, Spot, Ties,
};
use qymcad_rebuild::SketchSettled;

use super::Added;
use qymcad_doc::ConstraintKind as Tie;

pub(super) type SketchId = NativeId<SketchRec>;
pub(super) type PointId = NativeId<SketchPointRec>;

impl Session {
    /// The sketch record behind a sketch's external id: the id of its timeline node, the one the app's tree,
    /// `feature_delete`, history and `batch.created` show. The record id stays internal.
    pub(crate) fn sketch_id(&self, id: Id) -> Result<SketchId> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .nodes()
            .iter()
            .find_map(|node| match node.kind {
                qymcad_doc::FeatureKind::Sketch(sketch) if node.id.raw() == id => Some(sketch),
                _ => None,
            })
            .ok_or_else(|| Error::NotFound(format!("sketch {id}")))
    }

    /// The external id of a sketch record: its timeline node.
    pub(crate) fn sketch_node(&self, sketch: SketchId) -> Result<NativeId<qymcad_doc::Node>> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .nodes()
            .iter()
            .find_map(|node| matches!(node.kind, qymcad_doc::FeatureKind::Sketch(id) if id == sketch).then_some(node.id))
            .ok_or_else(|| Error::Internal(format!("sketch record {} has no timeline node", sketch.raw())))
    }

    pub(crate) fn plane_id(&self, raw: Id) -> Result<NativeId<qymcad_doc::PlaneRec>> {
        let read = self.native.read();
        let doc = read.doc();
        doc.planes()
            .ids()
            .find(|plane| plane.raw() == raw)
            .or_else(|| {
                doc.timeline().nodes().iter().find(|node| node.id.raw() == raw).and_then(|node| {
                    if let qymcad_doc::FeatureKind::Plane(id) = node.kind {
                        Some(id)
                    } else {
                        None
                    }
                })
            })
            .ok_or_else(|| Error::NotFound(format!("datum plane {raw}")))
    }

    pub(crate) fn native_sketch_owner(&self, sketch: SketchId) -> Result<NativeId<ComponentRec>> {
        let read = self.native.read();
        let doc = read.doc();
        doc.timeline()
            .in_order()
            .find_map(|node| match node.kind {
                qymcad_doc::FeatureKind::Sketch(id) if id == sketch => Some(node.part),
                _ => None,
            })
            .ok_or_else(|| Error::NotFound(format!("owner of sketch {}", sketch.raw())))
    }

    /// The part and the native seat of a sketch on `plane`: the active part, or the owner of a face's body.
    pub(crate) fn sketch_seat(&self, plane: &PlaneRef) -> Result<(NativeId<ComponentRec>, SketchSeat)> {
        let read = self.native.read();
        let active = read.context().active().ok_or_else(|| Error::Invalid("there is no active part".into()))?;
        Ok(match *plane {
            PlaneRef::Base(base) => (
                active,
                SketchSeat::World(match base {
                    BaseName::XY => BasePlane::Xy,
                    BaseName::XZ => BasePlane::Xz,
                    BaseName::YZ => BasePlane::Yz,
                }),
            ),
            PlaneRef::Plane(raw) => {
                let plane = self.plane_id(raw)?;
                (active, SketchSeat::Datum(plane))
            }
            PlaneRef::Face { body, face } => {
                let key = self.body_key(body)?;
                let derived = read.derived().body(key).expect("resolved body");
                (derived.owner, SketchSeat::Face(FaceRef { body: key.into(), face: crate::topology::one_pick(face) }))
            }
        })
    }

    pub(super) fn create_sketch(&mut self, plane: &PlaneRef, name: Option<&str>) -> Result<Id> {
        // The old server's rule (`check_object_name`): blank is the default; a name that reads as an id (the lookup
        // would take it for one) or with leading or trailing whitespace is refused.
        let name = Self::given_name(name)?;
        let (part, seat) = self.sketch_seat(plane)?;
        self.edit_group("sketch_create", serde_json::json!({"plane": plane, "name": name}), |s| {
            let made = s.sketch_op(SketchOp::Create(NewSketch { seat, part, origin: Point2::ORIGIN }), "sketch_create")?;
            let id = made
                .iter()
                .find_map(|id| if let AnyId::Sketch(id) = id { Some(*id) } else { None })
                .ok_or_else(|| Error::Internal("QymCAD did not create a sketch".into()))?;
            let node = s.sketch_node(id)?;
            if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
                s.rename_sketch(node, name)?;
            }
            Ok(node.raw())
        })
    }

    /// The app's rename of a sketch row: the node and its record take the name in one step.
    pub(crate) fn rename_sketch(&mut self, node: NativeId<qymcad_doc::Node>, name: &str) -> Result<()> {
        let request = {
            let read = self.native.read();
            qymcad_ops::rename_request(read.doc(), AnyId::Node(node), Name::Given(name.into()), &|shown| {
                crate::session::words().name(shown)
            })
            .ok_or_else(|| Error::Internal("QymCAD offers no rename of the new sketch".into()))?
        };
        self.edit(&request, "sketch_create", serde_json::Value::Null)?;
        Ok(())
    }

    pub(super) fn edit_sketch<T>(&mut self, sketch: Id, action: impl FnOnce(&mut Self) -> Result<T>) -> Result<(T, Option<Rebuild>)> {
        let id = self.sketch_id(sketch)?;
        self.edit_group("sketch_add", serde_json::json!({"sketch": sketch}), |s| {
            let value = action(s)?;
            let read = s.native.read();
            let doc = read.doc();
            let used = doc
                .timeline()
                .in_order()
                .any(|node| qymcad_doc::sketches_read(doc, &node.kind, qymcad_doc::SketchReads::Any).contains(&id));
            s.refresh_volumes();
            Ok((value, used.then(|| s.current_rebuild())))
        })
    }

    pub(super) fn sketch_op(&mut self, op: SketchOp, tool: &str) -> Result<Vec<AnyId>> {
        self.edit(&OpRequest::Sketch(op), tool, serde_json::Value::Null)
    }

    pub(super) fn xy(&self, x: &Num, y: &Num) -> Result<Point2> {
        Ok(Point2 { x: self.eval_num(x)?, y: self.eval_num(y)? })
    }

    pub(super) fn spot(&self, sketch: SketchId, point: Point2) -> Spot {
        let read = self.native.read();
        let doc = read.doc();
        doc.sketch(sketch)
            .and_then(|rec| rec.points.iter().find(|p| !rec.frame.holds(p.id) && (p.at - point).length() <= 1e-6))
            .map_or(Spot::At(point), |p| Spot::On(p.id))
    }

    pub(super) fn draw(&mut self, sketch: SketchId, shape: Shape, construction: bool) -> Result<Vec<AnyId>> {
        let usage = if construction { EntityUse::Construction } else { EntityUse::Geometry };
        let ties = if matches!(shape, Shape::Circle(qymcad_ops::CircleBy::Touching { .. })) { Ties::Auto } else { Ties::None };
        self.sketch_op(SketchOp::Draw(DrawShape { sketch, shape, usage, ties }), "sketch_add")
    }

    pub(super) fn dimension(
        &mut self,
        sketch: SketchId,
        kind: Tie,
        value: ValueInput,
        mode: DimMode,
        if_held: HeldSize,
    ) -> Result<Vec<AnyId>> {
        // QymCAD 0.2 has no zero dimension; its own refusal does not say which formula is at fault.
        let zero_formula = match &value {
            ValueInput::Formula(formula) => {
                let zero = value.number(self.native.read().head().evaluation.as_ref()).is_ok_and(|at| at == 0.0);
                zero.then(|| formula.text().to_owned())
            }
            _ => None,
        };
        let done = self.sketch_op(
            SketchOp::Dimension(AddDimension {
                sketch,
                kind,
                value,
                mode,
                label: DimLabel { stand: LabelStand::Default, along: LabelAlong::Default },
                name: None,
                if_held,
            }),
            "sketch_constrain",
        );
        match (done, zero_formula) {
            (Err(error), Some(formula)) => Err(Error::Invalid(format!(
                "formula `{formula}` is 0 here and QymCAD 0.2 has no zero dimension ({error}): pass the number 0, or a formula that is not zero and keeps its sign when parameters change"
            ))),
            (done, _) => done,
        }
    }

    pub(super) fn locate(&mut self, sketch: SketchId, point: PointId, x: &Num, y: &Num) -> Result<()> {
        let read = self.native.read();
        let origin = read.doc().sketch(sketch).expect("resolved sketch").frame.anchor;
        for (value, axis) in [(x, DistanceAxis::Horizontal), (y, DistanceAxis::Vertical)] {
            let at = self.eval_num(value)?;
            let (first, second) = if at < 0.0 { (point, origin) } else { (origin, point) };
            let kind = Tie::Distance { first, second, axis };
            let input = if at < 0.0 { value.negated().input()? } else { value.input()? };
            if at == 0.0 && matches!(input, ValueInput::Literal(_)) {
                let kind = match axis {
                    DistanceAxis::Horizontal => Tie::Vertical { first, second },
                    _ => Tie::Horizontal { first, second },
                };
                self.sketch_op(SketchOp::Constrain(AddConstraint { sketch, kind, if_held: HeldTie::LeftOut }), "sketch_add")?;
            } else {
                self.dimension(sketch, kind, input, DimMode::Driving, HeldSize::Reference)?;
            }
        }
        Ok(())
    }

    pub(super) fn added(&self, sketch: SketchId, made: &[AnyId]) -> Added {
        let entities: Vec<_> = made.iter().filter_map(|id| if let AnyId::Entity(id) = id { Some(*id) } else { None }).collect();
        let read = self.native.read();
        let doc = read.doc();
        let rec = doc.sketch(sketch).expect("resolved sketch");
        let mut points = Vec::new();
        for point in entities.iter().filter_map(|id| rec.entities.get(*id)).flat_map(|entity| entity.kind.points()) {
            if !points.contains(&point.raw()) {
                points.push(point.raw());
            }
        }
        Added { entities: entities.into_iter().map(NativeId::raw).collect(), points }
    }

    pub(super) fn locate_new(&mut self, sketch: SketchId, made: &[AnyId], point: Id, x: &Num, y: &Num) -> Result<()> {
        if let Some(id) = made.iter().find_map(|id| match id {
            AnyId::SketchPoint(id) if id.raw() == point => Some(*id),
            _ => None,
        }) {
            self.locate(sketch, id, x, y)?;
        }
        Ok(())
    }

    pub(super) fn click_contours(&self, sketch: Id, points: &[[Num; 2]]) -> Result<Vec<Id>> {
        if points.is_empty() {
            return Err(Error::Invalid("profiles_at must contain at least one point".into()));
        }
        let id = self.sketch_id(sketch)?;
        let read = self.native.read();
        let doc = read.doc();
        let rec = doc.sketch(id).expect("resolved sketch");
        let derived = read.derived().sketch(id);
        let rec = settled_sketch(rec, derived);
        let laid = LaidCurves::from(derived.map(|d| &d.projected));
        let mut outline_reader = ContourOutlineReader::new(rec, laid);
        let outlines: Vec<_> = rec
            .contours
            .iter()
            .filter(|contour| contour.closure == ContourClosure::Closed)
            .filter_map(|contour| outline_reader.outline(contour).map(|outline| (contour.id.raw(), outline)))
            .collect();
        let mut result = Vec::new();
        for [x, y] in points {
            let point = self.xy(x, y)?;
            if outlines
                .iter()
                .any(|(_, outline)| outline.nearest_station(point).is_some_and(|station| (station.at.point - point).length() <= 1e-6))
            {
                return Err(Error::Invalid(format!(
                    "point {:?} lies on a contour's edge; pick a point inside the region",
                    [point.x, point.y]
                )));
            }
            let picked = outlines
                .iter()
                .filter(|(_, outline)| outline.contains(point))
                .min_by(|(_, a), (_, b)| a.signed_area().abs().total_cmp(&b.signed_area().abs()))
                .map(|(id, _)| *id)
                .ok_or_else(|| Error::Invalid(format!("point {:?} lies in no closed contour of sketch {sketch}", [point.x, point.y])))?;
            if !result.contains(&picked) {
                result.push(picked);
            }
        }
        Ok(result)
    }
}

pub(super) fn settled_sketch<'a>(rec: &'a SketchRec, derived: Option<&'a qymcad_rebuild::SketchDerived>) -> &'a SketchRec {
    match derived.map(|d| &d.settled) {
        Some(SketchSettled::Copy(copy)) => &copy.copy,
        _ => rec,
    }
}
