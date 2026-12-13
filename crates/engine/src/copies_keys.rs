//! The `dimension_set` keys of the copying features (arrays, Move, split) and the old server's checks of their counts.

use crate::error::{Error, Result};
use crate::patterns::MAX_ARRAY_COPIES;
use qymcad_doc::{ArrayDirection, ArrayStep, Axis3, FeatureField, FeatureKind, RowStep, ValueInput};

/// The keys of the old server: a linear array's `dx`/`dy`/`dz`/`count` and, for a second direction in use, `dx2`/.../
/// `count2`; a circular array's `count` and `angle`; a Move's `dx`/`dy`/`dz` (the shift after the turns, which have no
/// key, as before); a split's `offset`.
pub(crate) fn copy_keys(kind: &FeatureKind) -> Vec<(String, FeatureField)> {
    let xyz = [("dx", Axis3::X), ("dy", Axis3::Y), ("dz", Axis3::Z)];
    match kind {
        FeatureKind::LinearArray(array) => {
            let mut keys = Vec::new();
            for (suffix, direction, row) in [("", ArrayDirection::First, &array.first), ("2", ArrayDirection::Second, &array.second)] {
                let used = suffix.is_empty() || !matches!(row.count.input(), ValueInput::Literal(n) if *n == 1.0);
                if !used || !matches!(row.step, RowStep::Vector(_)) {
                    continue;
                }
                for (name, axis) in xyz {
                    keys.push((format!("{name}{suffix}"), FeatureField::Step(ArrayStep { direction, axis })));
                }
                keys.push((format!("count{suffix}"), FeatureField::Count(direction)));
            }
            keys
        }
        FeatureKind::CircularArray(_) => {
            vec![("count".into(), FeatureField::Count(ArrayDirection::First)), ("angle".into(), FeatureField::Angle)]
        }
        FeatureKind::Move(_) => xyz.into_iter().map(|(name, axis)| (name.to_string(), FeatureField::Move(axis))).collect(),
        FeatureKind::SplitBody(_) => vec![("offset".into(), FeatureField::SplitOffset)],
        _ => Vec::new(),
    }
}

/// A count set by `dimension_set`: the creation rules (whole, 1..=1000, at least 2 and at most 1000 copies in all); a
/// circular array's angle in (0, 360].
pub(crate) fn check_copy_input(
    kind: &FeatureKind,
    field: FeatureField,
    value: f64,
    current: &dyn Fn(FeatureField) -> Option<f64>,
) -> Result<()> {
    if field == FeatureField::Angle {
        if value.is_nan() || value <= 0.0 || value > 360.0 {
            return Err(Error::Invalid(format!("angle must be in (0, 360], got {value}")));
        }
        return Ok(());
    }
    if !(1.0..=MAX_ARRAY_COPIES as f64).contains(&value) || (value - value.round()).abs() > 1e-9 {
        return Err(Error::Invalid(format!("count must be a whole number from 1 to {MAX_ARRAY_COPIES}, got {value}")));
    }
    let count = |direction| {
        let key = FeatureField::Count(direction);
        if key == field {
            value
        } else {
            current(key).unwrap_or(1.0)
        }
    };
    let total = match kind {
        FeatureKind::LinearArray(_) => count(ArrayDirection::First) * count(ArrayDirection::Second) * count(ArrayDirection::Third),
        _ => value,
    };
    if total < 2.0 {
        return Err(Error::Invalid("an array needs at least 2 copies".into()));
    }
    if total > MAX_ARRAY_COPIES as f64 {
        return Err(Error::Invalid(format!("{total} copies; an array makes at most {MAX_ARRAY_COPIES}")));
    }
    Ok(())
}
