//! Shapes handed to Nestbolt's importer as DXF text, and what it made of them.
use std::fmt::Write;

use nestbolt_core::curves::Contour;
use nestbolt_core::import::{ImportEntry, ImportFailed, ImportReport, Options, import_dxf};
use nestbolt_validator::Polygon;

use crate::Geometry;
use crate::shape::{P, sweep};

/// One layer for all of them: its name must not tell the importer anything.
const LAYER: &str = "C";

/// One closed outline with its holes, in mm.
pub struct Outline {
    pub outer: Vec<P>,
    pub holes: Vec<Vec<P>>,
    /// The same for the search, relative to `Read::origin`.
    pub polygon: Polygon,
}

pub struct Read {
    pub origin: P,
    pub outlines: Vec<Outline>,
    /// The two ends of each run that does not close.
    pub open: Vec<[P; 2]>,
    /// Outlines that cross or touch themselves or each other, with the place if it is known.
    pub crossing: Vec<Option<P>>,
    /// An outline touches itself, and the importer filled in what lies between.
    pub filled: bool,
}

/// `origin`, in mm, is taken off first: the engine works in single precision.
pub fn read(shapes: &[&Geometry], unit: f64, origin: P, tolerance: f64) -> Result<Read, String> {
    let options = Options {
        tolerance,
        layers: Some(vec![LAYER.into()]),
        ..Options::default()
    };
    let (parts, report) = match import_dxf(&text(shapes, unit, origin), &options) {
        Ok(import) => (import.parts, import.report),
        Err(error) => match error.downcast_ref::<ImportFailed>() {
            Some(failed) => (vec![], failed.report.clone()),
            None => return Err(format!("{error:#}")),
        },
    };
    let back = |p: P| [p[0] + origin[0], p[1] + origin[1]];
    let ring = |c: &Contour| -> Result<Vec<P>, String> {
        let points = c.flatten(tolerance).map_err(|e| format!("{e:#}"))?;
        Ok(points.into_iter().map(back).collect())
    };
    let outlines = parts.into_iter().map(|part| {
        Ok(Outline {
            outer: ring(&part.outer)?,
            holes: part.holes.iter().map(ring).collect::<Result<_, _>>()?,
            polygon: part.polygon,
        })
    });
    let ends = |c: &nestbolt_core::import::OpenContour| [back(c.start_mm), back(c.end_mm)];
    let touches = |e: &ImportEntry| matches!(e, ImportEntry::OutlineTouches { .. });
    Ok(Read {
        filled: report.entries.iter().any(touches),
        origin,
        outlines: outlines.collect::<Result<_, String>>()?,
        open: report.open_contours.iter().map(ends).collect(),
        crossing: crossing(&report)?.map(|p| p.map(back)).collect(),
    })
}

fn crossing(report: &ImportReport) -> Result<impl Iterator<Item = Option<P>>, String> {
    for entry in &report.entries {
        if let ImportEntry::Skipped { source, reason, .. } = entry {
            return Err(format!("{} not read: {reason:?}", source.entity));
        }
    }
    Ok(report.entries.iter().filter_map(|entry| match entry {
        ImportEntry::OutlineCrosses { at_mm, .. } => Some(*at_mm),
        _ => None,
    }))
}

fn text(shapes: &[&Geometry], unit: f64, origin: P) -> String {
    let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    out.push_str("0\nSECTION\n2\nENTITIES\n");
    for shape in shapes {
        entity(&mut out, shape, unit, origin);
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

fn entity(out: &mut String, shape: &Geometry, unit: f64, origin: P) {
    let at = |p: P| [p[0] * unit - origin[0], p[1] * unit - origin[1]];
    let mut groups: Vec<(i32, f64)> = vec![];
    let point = |groups: &mut Vec<_>, code: i32, p: P| {
        groups.extend([(code, p[0]), (code + 10, p[1])]);
    };
    let name = match shape {
        Geometry::Line { start, end } => {
            point(&mut groups, 10, at(*start));
            point(&mut groups, 11, at(*end));
            "LINE"
        }
        Geometry::Circle { center, radius } => {
            point(&mut groups, 10, at(*center));
            groups.push((40, radius * unit));
            "CIRCLE"
        }
        Geometry::Arc {
            center,
            radius,
            start_deg,
            end_deg,
        } => {
            point(&mut groups, 10, at(*center));
            groups.push((40, radius * unit));
            // Rounding could make a whole turn of 90 to 450 degrees an arc of no length.
            if sweep(*start_deg, *end_deg) == 360.0 {
                "CIRCLE"
            } else {
                groups.extend([(50, *start_deg), (51, *end_deg)]);
                "ARC"
            }
        }
        Geometry::Ellipse {
            center,
            major,
            ratio,
            start_deg,
            end_deg,
        } => {
            point(&mut groups, 10, at(*center));
            point(&mut groups, 11, major.map(|v| v * unit));
            let (from, to) = match sweep(*start_deg, *end_deg) {
                360.0 => (0.0, std::f64::consts::TAU),
                sweep => (start_deg.to_radians(), (start_deg + sweep).to_radians()),
            };
            groups.extend([(40, *ratio), (41, from), (42, to)]);
            "ELLIPSE"
        }
        Geometry::Polyline { vertices, closed } => {
            groups.push((70, f64::from(u8::from(*closed))));
            let next = vertices.iter().cycle().skip(1);
            for (v, next) in vertices.iter().zip(next) {
                point(&mut groups, 10, at([v[0], v[1]]));
                // A bulge between two equal points has no centre.
                if v[..2] != next[..2] {
                    groups.push((42, v[2]));
                }
            }
            "LWPOLYLINE"
        }
        Geometry::Spline {
            degree,
            control_points,
            knots,
            weights,
            ..
        } => {
            let rational = if weights.is_empty() { 0.0 } else { 4.0 };
            groups.extend([(70, rational), (71, f64::from(*degree))]);
            groups.extend(knots.iter().map(|k| (40, *k)));
            groups.extend(weights.iter().map(|w| (41, *w)));
            for p in control_points {
                point(&mut groups, 10, at(*p));
            }
            "SPLINE"
        }
        Geometry::Text { .. } | Geometry::Unsupported { .. } => return,
    };
    let _ = write!(out, "0\n{name}\n8\n{LAYER}\n");
    for (code, value) in groups {
        // The shortest digits that read back as the same number.
        let _ = write!(out, "{code}\n{value}\n");
    }
}
