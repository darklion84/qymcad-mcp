//! Native prism and fillet operations. All changes go through the shared tool transaction.

use crate::error::Result;
use crate::{BaseName, BodyId, Direction, Element, Error, Extrude, Id, Num, Op, PlaneRef, Rebuild, Sel, Session, TopoId};
use qymcad_doc::{
    BasePlane, Combine, ComponentRec, ContourClosure, DatumBody, EdgeReach, Extent, FeatureKind, FilletFeature, Id as NativeId, Name, Node,
    NodePlace, OffsetBase, PlaneDef, PlaneOffset, PlaneTilt, PrismFeature, Sides, Target, TopoQuery, TopoRef, Value,
};
use qymcad_ops::{ChangeFeature, DatumShape, FeatureOp, NewDatum, NewFeature, OpRequest, PlaneShape, RenameRec, TimelineOp};
use qymcad_rebuild::BodyKey;
use serde_json::json;

pub(crate) fn extrude_down(value: f64, creation: bool) -> Result<f64> {
    let length = if creation { value } else { value.abs() };
    if !length.is_finite() || length <= 1e-9 {
        let quantity = if creation { "down" } else { "|down|" };
        return Err(Error::Invalid(format!(
            "{quantity} must be finite and greater than 1e-9, got {value}; recreate the feature to return to one side"
        )));
    }
    Ok(value)
}

impl Session {
    pub(crate) fn require_current_body(&self, id: BodyId) -> Result<BodyKey> {
        let key = self.body_key(id)?;
        self.require_unconsumed(key)
    }

    /// `key` itself, or the refusal for a body a later feature consumed.
    pub(crate) fn require_unconsumed(&self, key: BodyKey) -> Result<BodyKey> {
        if self.native.read().derived().body(key).is_some_and(|body| body.consumed_by.is_some()) {
            let current = self
                .current_body_for(self.native.read().context().active())
                .map(|body| format!("; the current body is {}", body.node.raw()))
                .unwrap_or_default();
            return Err(Error::Invalid(format!("body {} was consumed by a later feature{current}", key.node.raw())));
        }
        Ok(key)
    }

    pub(crate) fn make_node(
        &mut self,
        request: FeatureOp,
        name: Option<&str>,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<(Id, Rebuild)> {
        // The old server's rule for every feature name (`check_object_name`): a name that reads as an id is refused.
        if let Some(name) = name.map(str::trim).filter(|name| name.parse::<Id>().is_ok()) {
            return Err(Error::Invalid(format!("object name `{name}` is interpreted as an id; choose a nonnumeric name")));
        }
        self.edit_group(tool, args, |s| {
            let made = s.edit(&OpRequest::Feature(request), tool, serde_json::Value::Null)?;
            let id = qymcad_doc::first_node(&made).ok_or_else(|| Error::Internal("QymCAD did not create a feature".into()))?;
            if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
                let op = TimelineOp::Rename(RenameRec { id, name: Name::Given(name.into()), beside: Vec::new() });
                s.edit(&OpRequest::Timeline(op), tool, serde_json::Value::Null)?;
            }
            s.refresh_volumes();
            Ok((id.raw(), s.current_rebuild()))
        })
    }

    pub(crate) fn create_feature(
        &mut self,
        part: NativeId<ComponentRec>,
        spec: FeatureKind,
        name: Option<&str>,
        tool: &str,
        args: serde_json::Value,
    ) -> Result<(Id, Rebuild)> {
        self.make_node(FeatureOp::Create(Box::new(NewFeature { spec, part, place: NodePlace::AtBar })), name, tool, args)
    }

    pub(crate) fn native_plane_offset(
        &mut self,
        base: &PlaneRef,
        dist: &Num,
        tilt_x: &Num,
        tilt_y: &Num,
        turn: &Num,
        name: Option<&str>,
    ) -> Result<(Id, Rebuild)> {
        // Creation keeps the old server's range; QymCAD 0.2 itself takes any value on later edits, as the app does.
        for (key, value) in ["dist", "tilt_x", "tilt_y", "turn"].into_iter().zip([dist, tilt_x, tilt_y, turn]) {
            check_datum_value(key, self.eval_num(value)?)?;
        }
        let part = self.datum_part()?;
        let (from, body) = match *base {
            PlaneRef::Base(base) => (
                OffsetBase::World(match base {
                    BaseName::XY => BasePlane::Xy,
                    BaseName::XZ => BasePlane::Xz,
                    BaseName::YZ => BasePlane::Yz,
                }),
                DatumBody::OfPart,
            ),
            PlaneRef::Plane(raw) => (OffsetBase::Plane(self.plane_id(raw)?), DatumBody::OfPart),
            PlaneRef::Face { body, face } => {
                let key = self.modifier_source(Some(body))?;
                let picked = self.explicit_datum_pick(key, Element::Faces, face)?;
                let read = self.native.read();
                let kind = read.derived().body(key).and_then(|b| b.surfaces.get(&qymcad_doc::NameId::from_bits(face.0)));
                if kind != Some(&qymcad_kernel_port::SurfaceKind::Plane) {
                    return Err(Error::Invalid(format!("face {face} of body {body} is not planar")));
                }
                (OffsetBase::Face(picked), self.datum_body(part, key)?)
            }
        };
        let shape = DatumShape::Plane(PlaneShape {
            def: PlaneDef::Offset(Box::new(PlaneOffset {
                from,
                offset: Value::typed(dist.input()?),
                body,
                tilt: PlaneTilt { about_x: Value::typed(tilt_x.input()?), about_y: Value::typed(tilt_y.input()?) },
            })),
            turn: Value::typed(turn.input()?),
        });
        self.make_node(
            FeatureOp::NewDatum(Box::new(NewDatum { shape, part, place: NodePlace::AtBar })),
            name,
            "plane_offset",
            json!({"base":base,"dist":dist,"tilt_x":tilt_x,"tilt_y":tilt_y,"turn":turn,"name":name}),
        )
    }

    pub(crate) fn native_extrude(&mut self, a: &Extrude, target: Option<BodyId>) -> Result<(Id, Rebuild)> {
        let sketch = self.sketch_id(a.sketch)?;
        let part = self.native_sketch_owner(sketch)?;
        let picked = match (&a.profiles, &a.profiles_at) {
            (Some(ids), _) if !ids.is_empty() => Some(ids.clone()),
            (_, Some(points)) => Some(self.contours_at(a.sketch, points)?),
            _ => None,
        };
        let profiles = self.closed_profiles(sketch, a.sketch, picked.as_deref())?;
        let reverse = a.direction == Direction::Reverse;
        let symmetric = a.direction == Direction::Symmetric;
        let height = if a.through {
            None
        } else {
            let h = self.eval_num(&a.height)?;
            if h <= 0.0 {
                return Err(Error::Invalid(format!("height must be positive, got {h}")));
            }
            Some(Value::typed(if reverse { a.height.negated().input()? } else { a.height.input()? }))
        };
        let extent = match (&a.down, height) {
            (Some(_), _) if a.through || symmetric => {
                return Err(Error::Invalid("`down` cannot be combined with `through` or symmetric direction".into()));
            }
            (Some(down), Some(first)) => {
                extrude_down(self.eval_num(down)?, true)?;
                let second = Value::typed(down.input()?);
                Extent::TwoSides { first, second }
            }
            (_, Some(value)) if symmetric => Extent::Symmetric { value },
            (_, Some(value)) => Extent::Length { value },
            (_, None) if symmetric => Extent::ThroughAllBothSides,
            (_, None) => Extent::ThroughAll { side: if reverse { Sides::AgainstNormal } else { Sides::AlongNormal } },
        };
        let combine = self.profile_combine(part, a.op, target, a.through)?;
        self.create_feature(
            part,
            FeatureKind::Prism(PrismFeature { profiles, faces: Vec::new(), extent, combine }),
            a.name.as_deref(),
            "extrude",
            json!(a),
        )
    }

    pub(crate) fn closed_profiles(
        &self,
        sketch: NativeId<qymcad_doc::SketchRec>,
        raw: Id,
        picked: Option<&[Id]>,
    ) -> Result<Vec<NativeId<qymcad_doc::ContourRec>>> {
        let read = self.native.read();
        let doc = read.doc();
        let rec = doc.sketch(sketch).expect("resolved sketch");
        let closed = |contour: &&qymcad_doc::ContourRec| contour.closure == ContourClosure::Closed;
        let profiles = if let Some(ids) = picked.filter(|ids| !ids.is_empty()) {
            ids.iter()
                .copied()
                .map(|id| {
                    rec.contours
                        .iter()
                        .filter(closed)
                        .find(|contour| contour.id.raw() == id)
                        .map(|contour| contour.id)
                        .ok_or_else(|| Error::NotFound(format!("contour {id} in sketch {}", raw)))
                })
                .collect::<Result<Vec<_>>>()?
        } else {
            rec.contours.iter().filter(closed).filter(|contour| contour.parent.is_none()).map(|contour| contour.id).collect()
        };
        if profiles.is_empty() {
            return Err(Error::Invalid(format!("sketch {} has no closed contour", raw)));
        }
        Ok(profiles)
    }

    pub(crate) fn profile_combine(&self, part: NativeId<ComponentRec>, op: Op, target: Option<BodyId>, through: bool) -> Result<Combine> {
        let src = match (op, target) {
            (Op::NewBody, Some(_)) => return Err(Error::Invalid("op new_body makes a separate body; omit `target`".into())),
            (Op::NewBody, None) => None,
            (_, Some(target)) => Some(self.require_current_body(target)?),
            (_, None) => self.current_body_for(Some(part)),
        };
        Ok(match (op, src) {
            (Op::NewBody | Op::Add, None) if through => {
                return Err(Error::Invalid("`through` needs a body to go through; give a height".into()));
            }
            (Op::NewBody | Op::Add, None) => Combine::NewBody,
            (Op::Cut | Op::Intersect, None) => return Err(Error::Invalid("there is no body to cut or intersect yet".into())),
            (op, Some(key)) => {
                let target = Target::Piece(key.into());
                match op {
                    Op::Add => Combine::Add(target),
                    Op::Cut => Combine::Cut(target),
                    Op::Intersect => Combine::Intersect(target),
                    Op::NewBody => unreachable!("checked target"),
                }
            }
        })
    }

    pub fn extrude_body(&mut self, a: &Extrude, target: Option<BodyId>) -> Result<(Id, Rebuild)> {
        self.native_extrude(a, target)
    }

    pub(crate) fn blend_edges(&mut self, source: BodyKey, edges: &Sel) -> Result<(TopoRef, Vec<TopoId>, &'static str, usize)> {
        let (mut reference, mut ids, mode) = self.selection(source, Element::Edges, edges)?;
        let body = source.node.raw();
        if ids.is_empty() {
            let hint = self.empty_corner_hint(source.into(), edges).map(|h| format!("; {h}")).unwrap_or_default();
            return Err(Error::Invalid(format!("the edge selection matched no edge of body {body}{hint}")));
        }
        let read = self.native.read();
        let native = read.derived().body(source).expect("resolved body");
        let non_seam =
            |id: &TopoId| !native.lines.iter().any(|line| line.name.bits() == id.0 && line.junction == qymcad_kernel_port::Junction::Seam);
        let before = ids.len();
        ids.retain(non_seam);
        let dropped = before - ids.len();
        if ids.is_empty() {
            return Err(Error::Invalid(format!(
                "the edge selection matched only seam edges of body {body}: not blendable; select a rim or another corner edge"
            )));
        }
        if mode == "picks" {
            reference.query = TopoQuery::Picks(ids.iter().copied().map(crate::topology::picked).collect());
        }
        reference.expect = qymcad_doc::Cardinality::AtLeastOne;
        Ok((reference, ids, mode, dropped))
    }

    pub fn fillet_body(
        &mut self,
        body: Option<BodyId>,
        edges: &Sel,
        radius: &Num,
        name: Option<&str>,
    ) -> Result<(Id, Rebuild, &'static str)> {
        let src = self.body_or_current(body)?;
        self.require_current_body(src.into())?;
        let r = self.eval_num(radius)?;
        if r <= 0.0 {
            return Err(Error::Invalid(format!("fillet radius must be positive, got {r}")));
        }
        let (edges, _, mode, dropped) = self.blend_edges(src, edges)?;
        let part = self.native.read().derived().body(src).expect("resolved body").owner;
        let (id, mut report) = self.create_feature(
            part,
            FeatureKind::Fillet(FilletFeature {
                source: src.into(),
                edges,
                radius: Value::typed(radius.input()?),
                at_vertices: Vec::new(),
                edge_radii: Vec::new(),
                along: Vec::new(),
                transition: Default::default(),
                reach: EdgeReach::TangentChain,
                corner: Default::default(),
                by: Default::default(),
                section: Default::default(),
                tangency: Value::literal(1.0),
                overflow: Default::default(),
                partial: Default::default(),
                edge_spans: Vec::new(),
                counted_from: Vec::new(),
                legs: Default::default(),
            }),
            name,
            "fillet",
            json!({"body":body,"radius":radius,"name":name}),
        )?;
        seam_note(&mut report, dropped);
        Ok((id, report, mode))
    }

    pub fn replace_fillet_edges(&mut self, feature: Id, edges: &Sel) -> Result<(Id, Vec<TopoId>, Rebuild, &'static str)> {
        let (node, mut spec) = self.fillet_spec(feature)?;
        if !spec.at_vertices.is_empty() {
            return Err(Error::Invalid(format!(
                "fillet {feature} has a per-vertex radius table made in the app; re-pick is not supported"
            )));
        }
        let (reference, mut ids, mode, dropped) = self.blend_edges(BodyKey::from(spec.source), edges)?;
        if !edges.is_ids() {
            ids.sort_unstable();
        }
        spec.edges = reference;
        self.edit(
            &OpRequest::Feature(FeatureOp::Change(Box::new(ChangeFeature { node, spec: FeatureKind::Fillet(spec) }))),
            "fillet",
            json!({"feature":feature}),
        )?;
        self.refresh_volumes();
        let mut report = self.current_rebuild();
        seam_note(&mut report, dropped);
        Ok((feature, ids, report, mode))
    }

    fn fillet_spec(&self, feature: Id) -> Result<(NativeId<Node>, FilletFeature)> {
        let read = self.native.read();
        let doc = read.doc();
        let node = doc
            .timeline()
            .nodes()
            .iter()
            .find(|node| node.id.raw() == feature)
            .ok_or_else(|| Error::NotFound(format!("feature {feature}")))?;
        match &node.kind {
            FeatureKind::Fillet(spec) => Ok((node.id, spec.clone())),
            _ => Err(Error::Invalid(format!("feature {feature} is not a fillet"))),
        }
    }
}

/// The old server's range of a datum plane's numbers (`plane_offset` creation and `dimension_set`).
pub(crate) fn check_datum_value(key: &str, value: f64) -> Result<()> {
    let limit = if key == "dist" { 100000.0 } else { 360.0 };
    if !value.is_finite() || value.abs() > limit {
        return Err(Error::Invalid(format!(
            "datum {key} must be finite within ±{limit} {}, got {value}",
            if key == "dist" { "mm" } else { "degrees" }
        )));
    }
    Ok(())
}

pub(crate) fn seam_note(report: &mut Rebuild, dropped: usize) {
    if dropped > 0 {
        report.notes.push(format!("dropped {dropped} seam {}: not blendable", if dropped == 1 { "edge" } else { "edges" }));
    }
}
