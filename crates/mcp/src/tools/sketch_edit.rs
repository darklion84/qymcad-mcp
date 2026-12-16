//! `sketch_edit`: trim, extend, break, offset, corner and point mirror on sketch curves.
use super::common::{check_name_as, err, listed, ObjRef};
use super::sketch::sketch_result;
use super::{tool, Tool};
use qymcad_engine::{
    BreakSpec, CornerSize, CornerSpec, CurvePickSpec, EntityRef, ExtendSpec, MirrorPointSpec, Num, PointSel, SketchCurveSel,
    SketchOffsetSpec,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

/// One sketch edit, chosen by `op`. Picks (`at`, `toward`) are used once; sizes stay driving dimensions.
#[derive(Clone, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum EditArgs {
    /// Remove the part of a curve between the intersections around `at`; a curve with none is removed whole.
    Trim {
        /// Sketch id or name.
        sketch: ObjRef,
        /// Exactly one curve.
        curve: EntityRef,
        /// A point near the part to remove, in sketch coordinates.
        at: [Num; 2],
    },
    /// Extend the open end nearest `at` (or both ends) to a boundary curve.
    Extend {
        /// Sketch id or name.
        sketch: ObjRef,
        /// Exactly one open curve.
        curve: EntityRef,
        /// A point near the end to extend.
        at: [Num; 2],
        /// The boundary to reach; default: the nearest one along the end.
        #[serde(default)]
        target: Option<EntityRef>,
        /// Extend both ends.
        #[serde(default)]
        both: bool,
    },
    /// Split a curve at `at` (`intersections: true` is refused in QymCAD 0.2).
    Break {
        /// Sketch id or name.
        sketch: ObjRef,
        /// Exactly one curve.
        curve: EntityRef,
        /// The split point (required).
        #[serde(default)]
        at: Option<[Num; 2]>,
        /// Refused in QymCAD 0.2 (no break at every intersection): break at each crossing with `at`.
        #[serde(default)]
        intersections: bool,
    },
    /// Move selected curves once by evaluated coordinates; this is not parametric.
    Move {
        /// Sketch id or name.
        sketch: ObjRef,
        /// Non-empty curve entity ids in this sketch, at most 1000.
        entities: Vec<u64>,
        /// One-shot x translation.
        dx: Num,
        /// One-shot y translation.
        dy: Num,
    },
    /// Copy selected curves once by evaluated coordinates; the copy is unlinked from its source, but the
    /// internal dimensions it copies keep their formulas (a copied rectangle sized `w` still follows `w`).
    Copy {
        /// Sketch id or name.
        sketch: ObjRef,
        /// Non-empty curve entity ids in this sketch, at most 1000.
        entities: Vec<u64>,
        /// One-shot x translation.
        dx: Num,
        /// One-shot y translation.
        dy: Num,
    },
    /// Rotate selected curves once by an evaluated angle about an evaluated centre; this is not parametric.
    Rotate {
        /// Sketch id or name.
        sketch: ObjRef,
        /// Non-empty curve entity ids in this sketch, at most 1000.
        entities: Vec<u64>,
        /// One-shot rotation centre.
        centre: [Num; 2],
        /// One-shot counter-clockwise angle in degrees.
        angle: Num,
    },
    /// Offset a chain or loop of curves by `distance` to the side of `toward`. The distance stays a driving
    /// dimension (every one the offset makes takes the formula); ellipse and spline offsets are native
    /// associative copies.
    Offset {
        /// Sketch id or name.
        sketch: ObjRef,
        /// The curves to offset (at most 1000 ids).
        curves: SketchCurveSel,
        /// Distance, mm, number or formula; a negative value goes to the other side of `toward`.
        distance: Num,
        /// A point on the side to offset to.
        toward: [Num; 2],
        /// Name the distance (only when the offset makes exactly one dimension); at most 256 characters, no control characters.
        #[serde(default)]
        dimension_name: Option<String>,
    },
    /// Round or bevel the corner where two curves meet at a point.
    Corner {
        /// Sketch id or name.
        sketch: ObjRef,
        /// The two curves, in order (a chamfer's `first` is measured along the first).
        curves: [EntityRef; 2],
        /// The shared end point.
        point: PointSel,
        /// Fillet by radius, chord or arc_length; chamfer symmetric (by the cut's length), two_dist or
        /// dist_angle (`second` in degrees).
        size: CornerSize,
    },
    /// Switch curves between ordinary and construction geometry, as the app's construction button or X key does.
    /// The app gives the whole set ONE state (construction while any curve is ordinary, ordinary once all are
    /// construction), so `to` is required: when the rule would give the other state the call is refused and
    /// nothing changes. Text and isolated points are not switched by the app and are refused.
    Construction {
        /// Sketch id or name.
        sketch: ObjRef,
        /// Non-empty curve entity ids in this sketch (from sketch_info), at most 1000.
        entities: Vec<u64>,
        /// The state wanted: true = construction, false = ordinary.
        to: bool,
    },
    /// Copy curves through a half turn about a point. The copy is tied to its source through the centre, so it
    /// follows the source's position, the centre and shared formulas; a size dimension it carried stays its own.
    MirrorPoint {
        /// Sketch id or name.
        sketch: ObjRef,
        /// The curves to copy (at most 1000 ids).
        curves: SketchCurveSel,
        /// The mirror centre.
        about: PointSel,
    },
}

impl EditArgs {
    /// Refuses a list of curves past the limit before any work.
    fn listed(&self) -> Result<(), String> {
        match self {
            Self::Move { entities, .. }
            | Self::Copy { entities, .. }
            | Self::Rotate { entities, .. }
            | Self::Construction { entities, .. } => listed("entities", entities.len()),
            Self::Offset { curves: SketchCurveSel::Ids(ids), .. } | Self::MirrorPoint { curves: SketchCurveSel::Ids(ids), .. } => {
                listed("curves", ids.len())
            }
            _ => Ok(()),
        }
    }

    fn sketch(&self) -> &ObjRef {
        match self {
            Self::Trim { sketch, .. }
            | Self::Extend { sketch, .. }
            | Self::Break { sketch, .. }
            | Self::Move { sketch, .. }
            | Self::Copy { sketch, .. }
            | Self::Rotate { sketch, .. }
            | Self::Construction { sketch, .. }
            | Self::Offset { sketch, .. }
            | Self::Corner { sketch, .. }
            | Self::MirrorPoint { sketch, .. } => sketch,
        }
    }
}

pub(super) fn tools() -> Vec<Tool> {
    vec![tool(
        "sketch_edit",
        "Edit sketch curves, atomically, the way the QymCAD app does: op trim, extend, break, move, copy, rotate, offset, corner (fillet or chamfer), mirror_point or construction (switch curves between ordinary and construction, `to` required; returns construction: [{id, construction}]). New ends trim and extend make at a crossing are tied to the curve that cut them, and the pieces a trim leaves of a line stay on one straight; a break's split point is not tied (the halves keep only level/upright ties and can bend). Corner example: {\"op\":\"corner\",\"sketch\":\"s\",\"curves\":[12,13],\"point\":9,\"size\":{\"mode\":\"radius\",\"value\":\"r\"}}; point is the shared end point id; size modes radius, chord, arc_length (fillet; value) and symmetric (value = bevel length, not setback), two_dist, dist_angle (chamfer; first, second = setback along the first curve and the second setback or the angle in degrees from the first curve). Returns edit: created/removed/changed entity and point ids, dimensions (indices of the size dimensions it made), dropped_formulas (formula dimensions the edit removed), released_constraints (every native constraint or dimension removed/released), released_offsets, dof and free_points; move/rotate refuse when the solver leaves requested geometry in place, and all refusals roll back atomically; then the sketch and the rebuild of features built on it. A sketch left with freedom is accepted: dimension the rest with sketch_constrain.",
        |st, a: EditArgs| {
            a.listed()?;
            if let EditArgs::Offset { dimension_name: Some(name), .. } = &a {
                check_name_as(name, "dimension_name")?;
            }
            let s = st.doc()?;
            let sketch = a.sketch().resolve(s)?;
            let result_kind = a.clone();
            let mut states = None;
            let (edit, r) = s
                .sketch_edit(sketch, |s| match a {
                    EditArgs::Trim { curve, at, .. } => s.sketch_trim(sketch, &CurvePickSpec { curve, at }),
                    EditArgs::Extend { curve, at, target, both, .. } => s.sketch_extend(sketch, &ExtendSpec { curve, at, target, both }),
                     EditArgs::Break { curve, at, intersections, .. } => s.sketch_break(sketch, &BreakSpec { curve, at, intersections }),
                     EditArgs::Move { entities, dx, dy, .. } => s.sketch_transform_move(sketch, &qymcad_engine::TransformSpec { entities, dx, dy }),
                     EditArgs::Copy { entities, dx, dy, .. } => s.sketch_transform_copy(sketch, &qymcad_engine::TransformSpec { entities, dx, dy }),
                     EditArgs::Rotate { entities, centre, angle, .. } => s.sketch_transform_rotate(sketch, &qymcad_engine::RotateSpec { entities, centre, angle }),
                     EditArgs::Construction { entities, to, .. } => {
                        let done = s.sketch_construction(sketch, &entities, to)?;
                        states = Some(done.entities);
                        Ok(done.edit)
                    }
                    EditArgs::Offset { curves, distance, toward, dimension_name, .. } => {
                        s.sketch_offset(sketch, &SketchOffsetSpec { curves, distance, toward, dimension_name })
                    }
                    EditArgs::Corner { curves, point, size, .. } => s.sketch_corner(sketch, &CornerSpec { curves, point, size }),
                    EditArgs::MirrorPoint { curves, about, .. } => s.sketch_mirror_point(sketch, &MirrorPointSpec { curves, about }),
                })
                .map_err(err)?;
            let mut out = sketch_result(s, sketch, r.as_ref())?;
            out["edit"] = json!(edit);
            if let Some(states) = states {
                out["construction"] = json!(states);
            }
            match result_kind {
                EditArgs::Move { .. } | EditArgs::Rotate { .. } => out["parametric"] = json!(false),
                EditArgs::Copy { .. } => {
                    out["parametric"] = json!(false);
                    out["linked"] = json!(false);
                }
                _ => {}
            }
            Ok(out)
        },
    )]
}
