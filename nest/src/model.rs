//! The types both halves share. All lengths are in drawing units and all angles in degrees, unless a name says `mm`.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A shape as the drawing holds it, in the world plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Geometry {
    Line {
        start: [f64; 2],
        end: [f64; 2],
    },
    Arc {
        center: [f64; 2],
        radius: f64,
        start_deg: f64,
        end_deg: f64,
    },
    Circle {
        center: [f64; 2],
        radius: f64,
    },
    /// `major` is a vector; the angles are the ellipse's own, counted from it.
    Ellipse {
        center: [f64; 2],
        major: [f64; 2],
        ratio: f64,
        start_deg: f64,
        end_deg: f64,
    },
    /// `[x, y, bulge, start width, end width]`.
    Polyline {
        vertices: Vec<[f64; 5]>,
        closed: bool,
    },
    /// By control points; a spline given by fit points alone comes as `Unsupported`.
    Spline {
        degree: u32,
        control_points: Vec<[f64; 2]>,
        knots: Vec<f64>,
        weights: Vec<f64>,
        closed: bool,
    },
    Text {
        at: [f64; 2],
        to: Option<[f64; 2]>,
        height: f64,
        rotation_deg: f64,
        value: String,
    },
    /// Anything this version can't cut or copy. `blocks_nest`: it stops the nest when it lies inside a part,
    /// told from the box `bounds`, and always when that is `None`.
    Unsupported {
        what: String,
        bounds: Option<[f64; 4]>,
        blocks_nest: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub handle: String,
    pub layer: String,
    pub selected: bool,
    pub geometry: Geometry,
    /// The box round a text as the program draws it, if it is known. Nobody can tell it from the
    /// geometry, and without it a text counts as the point where it is anchored.
    #[serde(default)]
    pub extent: Option<[f64; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Cut,
    Mark,
    LeaveOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turning {
    Any,
    Quarter,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub sheet: [f64; 2],
    pub gap: f64,
    pub margin: f64,
    pub turning: Turning,
    pub copies: u32,
    pub seconds: f64,
    /// Millimetres in one drawing unit.
    pub unit_mm: f64,
    /// The role of each layer. Only a layer that is `LeaveOut` here may leave something behind
    /// inside a part: an object on one that is not named stops the nest there.
    pub roles: BTreeMap<String, Role>,
}

/// Something the person has to see. `handles` are the objects it is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub text: String,
    pub handles: Vec<String>,
}

/// One copy of a part: every member is turned about the origin by `turn_deg`, then moved by `shift`.
/// `part` and `sheet` count from 0 and `number` from 1; in texts part 0 is "part 1".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub part: usize,
    pub number: u32,
    pub sheet: usize,
    pub turn_deg: f64,
    pub shift: [f64; 2],
    pub members: Vec<String>,
}

/// A layout the validator has passed. Sheet `n` has its lower left corner at `[n * sheet_step, 0]`; the plugin moves the whole layout.
/// `unplaced` has one phrase for each part with copies missing, their number first ("2 of part 3 ...");
/// `asked` is `copies` and those together. When no part fits a sheet, `sheets` is 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub sheets: usize,
    pub sheet_step: f64,
    pub copies: Vec<Copy>,
    pub unplaced: Vec<Notice>,
    pub asked: usize,
}
