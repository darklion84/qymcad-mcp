use std::collections::{BTreeMap, BTreeSet};

use qymcad_curve2::arrange::{regions_laid, Pieces, Region};
use qymcad_curve2::Contour;
use qymcad_doc::{ContourClosure, ContourRec, EntityRec, Id, LaidCurves, SketchRec};
use qymcad_math::tol;

/// Reads contour outlines while laying out the sketch's closed regions at most once.
pub(crate) struct ContourOutlineReader<'r, 'l> {
    rec: &'r SketchRec,
    laid: LaidCurves<'l>,
    arrangement: Option<Arrangement>,
}

struct Arrangement {
    regions: Vec<Region<Id<EntityRec>>>,
    exact: BTreeMap<BTreeSet<Id<EntityRec>>, Vec<usize>>,
}

impl<'r, 'l> ContourOutlineReader<'r, 'l> {
    pub(crate) fn new(rec: &'r SketchRec, laid: LaidCurves<'l>) -> Self {
        Self { rec, laid, arrangement: None }
    }

    pub(crate) fn outline(&mut self, contour: &ContourRec) -> Option<Contour<Id<EntityRec>>> {
        if contour.closure != ContourClosure::Closed || contour.glyph.is_some() {
            return self.rec.contour_outline(contour, self.laid);
        }

        if self.arrangement.is_none() {
            let curves = self.rec.geometry_curves(self.laid);
            let regions = regions_laid(&curves, tol::SKETCH_WELD, Pieces::Joined).list;
            let mut exact: BTreeMap<_, Vec<_>> = BTreeMap::new();
            for (index, region) in regions.iter().enumerate() {
                let tags = region.outer.edges().iter().map(|edge| edge.tag).collect();
                exact.entry(tags).or_default().push(index);
            }
            self.arrangement = Some(Arrangement { regions, exact });
        }
        let arrangement = self.arrangement.as_ref()?;
        let wanted = contour.boundary.iter().copied().collect::<BTreeSet<_>>();
        if let Some(indices) = arrangement.exact.get(&wanted) {
            let exact = indices.iter().map(|&index| arrangement.regions[index].clone()).collect::<Vec<_>>();
            contour.region_in(&exact).map(|region| region.outer.clone())
        } else {
            contour.region_in(&arrangement.regions).map(|region| region.outer.clone())
        }
    }
}
