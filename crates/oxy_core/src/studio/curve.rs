//! Desenhar curva as data, for the editor's tool and the agents' `create_curve` alike: the
//! drawing plane of a ready view, where the middle line or the axis is on it, where the new
//! piece's pivot goes and under which object, and the curve an agent names checked into what
//! [`crate::geometry::curve::build`] reads.
//!
//! Points are in plane coordinates: metres along the frame's right and up from its origin. The
//! middle line (Metade espelhada) and the axis (Torno) are one line at an offset along right
//! (vertical) or up (horizontal); the core gets the points relative to that line, so for it the
//! line is always x = 0 or y = 0.
use crate::{
    document::{Entity, Id, Scene},
    geometry::{
        MAX_FACES, MAX_VERTICES,
        curve::{
            self as core, Built, Curve, Fill, Half, Lathe, Line, MAX_POINTS, MAX_RINGS,
            MAX_SEGMENTS, MAX_SIDES, MAX_THICKNESS, MIN_SIDES, Plate, Point, Shape, Side,
        },
        view::CameraView,
    },
};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value as Json, json};

/// Segments in each span a new curve opens with.
pub const DEFAULT_SEGMENTS: u32 = 3;
/// Sides a new Torno turns with.
pub const DEFAULT_SIDES: u32 = 8;
/// Rings a Placa fills with when Anéis is chosen.
pub const DEFAULT_RINGS: u32 = 2;
/// Where the middle line or the axis can be put, in metres from the plane's origin.
pub const LINE_REACH: f32 = 1000.;
/// What a curve says of a destination with no inverse: the other Destino may have one.
pub const FLAT_DESTINATION: &str =
    "O destino da peça nova tem escala zero; troque o Destino ou desenhe fora dela.";
/// The thickness a plate opens with, as a part of the smaller side of its outline.
const THICKNESS_SHARE: f32 = 0.2;
/// The new piece's own name, by what it is.
pub const PLATE_NAME: &str = "Placa";
pub const LATHE_NAME: &str = "Torneado";

/// The drawing plane, in the world: taken once from a ready view, so panning, zooming or the
/// curve growing never move what is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub view: CameraView,
    pub origin: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// Toward the camera.
    pub normal: Vec3,
}
impl Frame {
    pub fn new(view: CameraView, origin: Vec3) -> Self {
        let [right, up] = view.screen_axes();
        Self {
            view,
            origin,
            right,
            up,
            normal: right.cross(up),
        }
    }
    /// Where a world point falls on the plane, in plane coordinates.
    pub fn plane_point(&self, world: Vec3) -> Vec2 {
        let offset = world - self.origin;
        Vec2::new(offset.dot(self.right), offset.dot(self.up))
    }
    /// The world point of plane coordinates `at`.
    pub fn world_point(&self, at: Vec2) -> Vec3 {
        self.origin + self.right * at.x + self.up * at.y
    }
    /// The frame carried by `space`: a frame in that space, as the world sees it. Its axes keep
    /// the scale `space` gives them, so plane coordinates are metres of that space.
    pub fn within(&self, space: Mat4) -> Self {
        Self {
            view: self.view,
            origin: space.transform_point3(self.origin),
            right: space.transform_vector3(self.right),
            up: space.transform_vector3(self.up),
            normal: space.transform_vector3(self.normal),
        }
    }
    /// Plane coordinates (and the depth toward the camera) to the world.
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_cols(
            self.right.extend(0.),
            self.up.extend(0.),
            self.normal.extend(0.),
            self.origin.extend(1.),
        )
    }
}

/// The built result as it goes into the scene: the mesh in the space of the new piece, and
/// where that piece sits under its parent.
#[derive(Clone, Debug)]
pub struct Placed {
    pub built: Built,
    pub position: Vec3,
}

/// Where the `line` at `offset` crosses the plane's origin row or column, in plane coordinates.
pub fn line_origin(line: Line, offset: f32) -> Vec2 {
    match line {
        Line::Vertical => Vec2::new(offset, 0.),
        Line::Horizontal => Vec2::new(0., offset),
    }
}
/// `at`, in plane coordinates, moved onto the `line` at `offset`.
pub fn onto(line: Line, offset: f32, at: Vec2) -> Vec2 {
    match line {
        Line::Vertical => Vec2::new(offset, at.y),
        Line::Horizontal => Vec2::new(at.x, offset),
    }
}
/// How far `at` is from the `line` at `offset`, signed.
pub fn across(line: Line, offset: f32, at: Vec2) -> f32 {
    match line {
        Line::Vertical => at.x - offset,
        Line::Horizontal => at.y - offset,
    }
}

/// A Torno whose mesh would pass what a mesh holds, refused before the lathe is turned: the
/// counts are the least the lathe could make of `samples`, so nothing it would accept is
/// refused. The words are the mesh's own.
pub fn too_big(shape: &Shape, samples: usize, closed: bool) -> Option<&'static str> {
    let Shape::Lathe(lathe) = shape else {
        return None;
    };
    let sides = lathe.sides as usize;
    let (faces, vertices) = if closed {
        (sides * samples, sides * samples)
    } else {
        (
            sides * samples.saturating_sub(1),
            sides * samples.saturating_sub(2) + 2,
        )
    };
    if faces > MAX_FACES {
        Some("Limite de 200.000 faces por malha.")
    } else if vertices > MAX_VERTICES {
        Some("Limite de 250.000 vértices por malha.")
    } else {
        None
    }
}

/// The sampled line of `curve` in curve coordinates, and whether it closes: for a Torno around
/// `lathe`, the samples the lathe turns; for a Placa, its outline. The clicked points when the
/// curve cannot be sampled yet, which the build then refuses.
pub fn outline(curve: &Curve, lathe: Option<Line>) -> (Vec<Vec2>, bool) {
    match core::full_points(curve) {
        Ok((points, closed)) => {
            let sampled = match lathe {
                Some(axis) => core::lathe_samples(curve, axis),
                None => core::sample(&points, closed, curve.segments),
            };
            (
                sampled.unwrap_or_else(|_| points.iter().map(|p| p.at).collect()),
                closed,
            )
        }
        Err(_) => (curve.points.iter().map(|p| p.at).collect(), false),
    }
}

/// Where the new piece's pivot goes, in curve coordinates: the middle of a plate's outline, on
/// the middle line when it is mirrored, and for a Torno the point of the axis at the lowest end
/// of the profile, so a vase stands on its pivot.
pub fn anchor(outline: &[Vec2], curve: &Curve, shape: &Shape) -> Vec2 {
    let points: Vec<Vec2> = if outline.is_empty() {
        curve.points.iter().map(|p| p.at).collect()
    } else {
        outline.to_vec()
    };
    let Some(first) = points.first().copied() else {
        return Vec2::ZERO;
    };
    let (min, max) = points
        .iter()
        .fold((first, first), |(min, max), p| (min.min(*p), max.max(*p)));
    match shape {
        Shape::Plate(_) => {
            let middle = (min + max) * 0.5;
            match curve.mirror {
                Some(Line::Vertical) => Vec2::new(0., middle.y),
                Some(Line::Horizontal) => Vec2::new(middle.x, 0.),
                None => middle,
            }
        }
        Shape::Lathe(lathe) => match lathe.axis {
            Line::Vertical => Vec2::new(0., min.y),
            Line::Horizontal => Vec2::new(min.x, 0.),
        },
    }
}

/// Whether a world matrix can measure the new piece's position: finite, with an inverse. What
/// [`placement`] asks of its destination.
pub fn measurable(world: Mat4) -> bool {
    world.is_finite() && world.determinant().abs() > 1e-8
}

/// Where the new piece goes under `parent` (its world matrix) and the frame the core builds
/// with: curve coordinates to the new piece's space, `anchor` at its origin. The piece itself
/// has no rotation or scale of its own.
pub fn placement(
    frame: &Frame,
    line_origin: Vec2,
    anchor: Vec2,
    parent: Mat4,
) -> Result<(Vec3, Mat4), String> {
    if !measurable(parent) {
        return Err(FLAT_DESTINATION.into());
    }
    let world = frame.matrix() * Mat4::from_translation(line_origin.extend(0.));
    let inverse = parent.inverse();
    let position = inverse.transform_point3(world.transform_point3(anchor.extend(0.)));
    Ok((
        position,
        Mat4::from_translation(-position) * inverse * world,
    ))
}

/// The result of `curve` as `shape`, drawn on `frame` with its line at `line_origin`, under a
/// destination whose world matrix is `parent` (none: the destination has none to measure
/// from). `outline` and `closed` are what [`outline`] gives of the curve. A Torno too big for a
/// mesh is refused before it is turned.
pub fn place(
    curve: &Curve,
    shape: &Shape,
    frame: &Frame,
    line_origin: Vec2,
    outline: &[Vec2],
    closed: bool,
    parent: Option<Mat4>,
) -> Result<Placed, String> {
    if let Some(refusal) = too_big(shape, outline.len(), closed) {
        return Err(refusal.into());
    }
    let anchor = anchor(outline, curve, shape);
    let parent = parent.ok_or_else(|| FLAT_DESTINATION.to_string())?;
    let (position, local) = placement(frame, line_origin, anchor, parent)?;
    core::build(curve, shape, local).map(|built| Placed { built, position })
}

/// The caps of a Torno, first and last, from the ones asked by where the ends are: the lower
/// end (`low`, the left one on a horizontal axis) and the upper one (`high`), never by the order
/// of the points. An end on the axis closes by itself and takes no cap.
pub fn lathe_caps(curve: &Curve, axis: Line, low: bool, high: bool) -> [bool; 2] {
    let off = core::lathe_ends(&curve.points, curve.closed, axis);
    let (Some(first), Some(last)) = (curve.points.first(), curve.points.last()) else {
        return [false; 2];
    };
    let height = |p: &Point| match axis {
        Line::Vertical => p.at.y,
        Line::Horizontal => p.at.x,
    };
    let first_low = height(first) <= height(last);
    let capped = |end_low: bool| if end_low { low } else { high };
    [
        off[0].is_some() && capped(first_low),
        off[1].is_some() && capped(!first_low),
    ]
}

/// The thickness a plate opens with: a fifth of the smaller side of the bounds of `points`, in
/// plane coordinates, to two significant digits. A mirrored half (`mirror`: its line and where
/// it is) stands for twice its width across the line.
pub fn default_thickness(points: &[Vec2], mirror: Option<(Line, f32)>) -> f32 {
    let mut points = points.to_vec();
    if let Some((line, offset)) = mirror {
        let mirrored: Vec<Vec2> = points
            .iter()
            .map(|p| match line {
                Line::Vertical => Vec2::new(2. * offset - p.x, p.y),
                Line::Horizontal => Vec2::new(p.x, 2. * offset - p.y),
            })
            .collect();
        points.extend(mirrored);
    }
    let Some(first) = points.first().copied() else {
        return 0.;
    };
    let (min, max) = points
        .iter()
        .fold((first, first), |(min, max), p| (min.min(*p), max.max(*p)));
    let side = (max - min).min_element();
    let side = if side > 0. {
        side
    } else {
        (max - min).max_element()
    };
    significant(side * THICKNESS_SHARE).min(MAX_THICKNESS)
}

/// `value` rounded to two significant digits.
pub fn significant(value: f32) -> f32 {
    if !value.is_finite() || value <= 0. {
        return 0.;
    }
    // In f64, so 0,076 comes out as the f32 nearest to it.
    let value = f64::from(value);
    let step = 10f64.powf(value.log10().floor() - 1.);
    ((value / step).round() * step) as f32
}

/// The object the new piece goes into, drawn with `open` as the piece it is drawn in: `open`
/// itself or, `loose`, its parent (none at the root of the scene). `None` when `open` is gone.
pub fn destination(scene: &Scene, open: &str, loose: bool) -> Option<Option<Id>> {
    let open = scene.entity(open)?;
    Some(if loose {
        open.parent.clone()
    } else {
        Some(open.id.clone())
    })
}

/// Where the new piece's position is measured from: the world matrix of its destination (see
/// [`destination`]), the identity at the root of the scene.
pub fn destination_world(scene: &Scene, open: &str, loose: bool) -> Option<Mat4> {
    match destination(scene, open, loose)? {
        Some(parent) => scene.world_matrix(&parent).ok(),
        None => Some(Mat4::IDENTITY),
    }
}

/// A piece made inside another belongs to the same model, as Separar em nova peça does: it
/// takes its parent's `model_source`, so it is saved with the model's pieces.
pub fn adopt_parent_source(scene: &mut Scene, id: &str) {
    let source = scene
        .entity(id)
        .and_then(|entity| entity.parent.as_deref())
        .and_then(|parent| scene.entity(parent))
        .and_then(|parent| parent.model_source.clone());
    if let Some(entity) = scene.entity_mut(id) {
        entity.model_source = source;
    }
}

/// The new piece of `placed`, named `name`, going into `parent` (none: the root of the scene).
pub fn piece(name: &str, parent: Option<Id>, placed: &Placed) -> Entity {
    let mut entity = Entity::new(name, None);
    entity.parent = parent;
    entity.transform.position = placed.position.to_array();
    entity.mesh = Some(placed.built.mesh.clone());
    entity
}

// The curve an agent draws: `create_curve`.

/// One of the six ready views, as an agent names the plane it draws on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaneView {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}
impl PlaneView {
    pub fn view(self) -> CameraView {
        match self {
            Self::Front => CameraView::Front,
            Self::Back => CameraView::Back,
            Self::Left => CameraView::Left,
            Self::Right => CameraView::Right,
            Self::Top => CameraView::Top,
            Self::Bottom => CameraView::Bottom,
        }
    }
}

/// The drawing plane an agent names: the plane facing a ready view, through `origin` (the
/// origin of its space by default), in the world or in the space of the object the new piece
/// goes into.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurvePlane {
    pub view: PlaneView,
    #[serde(default)]
    pub origin: [f32; 3],
    #[serde(default, skip_serializing_if = "PlaneSpace::is_world")]
    pub space: PlaneSpace,
}

/// Where an agent's drawing plane is: the view, `origin` and the metres of the points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaneSpace {
    /// The scene's: under a turned parent the piece lies tilted in it, as drawn.
    #[default]
    World,
    /// The space of the object the piece goes into (its position, rotation and scale), as its
    /// children's positions are: under a turned parent the piece lies along the parent's axes.
    /// The world at the root of the scene.
    Parent,
}
impl PlaneSpace {
    fn is_world(&self) -> bool {
        *self == Self::World
    }
}

/// The middle line of a mirrored half or the axis of a lathe, as an agent names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineName {
    #[default]
    Vertical,
    Horizontal,
}
impl LineName {
    pub fn line(self) -> Line {
        match self {
            Self::Vertical => Line::Vertical,
            Self::Horizontal => Line::Horizontal,
        }
    }
}

/// Where a plate's thickness goes from the plane, as an agent names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideName {
    Back,
    #[default]
    Center,
    Front,
}
impl SideName {
    pub fn side(self) -> Side {
        match self {
            Self::Back => Side::Back,
            Self::Center => Side::Center,
            Self::Front => Side::Front,
        }
    }
}

/// A point of an agent's curve, in plane coordinates: `[x, y]` (smooth) or
/// `{"at": [x, y], "corner": true}` (Canto).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePoint {
    pub at: [f32; 2],
    pub corner: bool,
}
impl Serialize for CurvePoint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.corner {
            json!({"at": self.at, "corner": true}).serialize(serializer)
        } else {
            self.at.serialize(serializer)
        }
    }
}
impl<'de> Deserialize<'de> for CurvePoint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        const FORM: &str = "um ponto da curva é [x, y] ou {\"at\": [x, y], \"corner\": true}";
        let value = Json::deserialize(deserializer)?;
        let pair = |value: &Json| {
            serde_json::from_value::<[f32; 2]>(value.clone())
                .map_err(|_| serde::de::Error::custom(FORM))
        };
        match &value {
            Json::Array(_) => Ok(Self {
                at: pair(&value)?,
                corner: false,
            }),
            Json::Object(map) => {
                if map.keys().any(|key| key != "at" && key != "corner") {
                    return Err(serde::de::Error::custom(FORM));
                }
                let at = pair(
                    map.get("at")
                        .ok_or_else(|| serde::de::Error::custom(FORM))?,
                )?;
                let corner = match map.get("corner") {
                    None => false,
                    Some(Json::Bool(corner)) => *corner,
                    Some(_) => return Err(serde::de::Error::custom(FORM)),
                };
                Ok(Self { at, corner })
            }
            _ => Err(serde::de::Error::custom(FORM)),
        }
    }
}

fn yes() -> bool {
    true
}
fn default_sides() -> u32 {
    DEFAULT_SIDES
}

/// What an agent's curve becomes, as `create_curve` takes it (`type` tells which).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CurveShape {
    /// A closed outline filled, with thickness (Placa).
    Plate {
        /// Metres, 0 to 100; absent, a fifth of the smaller side of the outline, as the
        /// Estúdio opens it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thickness: Option<f32>,
        #[serde(default)]
        side: SideName,
        #[serde(default = "yes")]
        smooth_walls: bool,
        /// Preenchimento Anéis with this many rings (1 to 8); absent, Uma face.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rings: Option<u32>,
    },
    /// A profile turned around an axis (Torno).
    Lathe {
        #[serde(default)]
        axis: LineName,
        /// Where the axis is, in metres from the plane's origin along right (vertical axis) or
        /// up (horizontal axis).
        #[serde(default)]
        axis_offset: f32,
        #[serde(default = "default_sides")]
        sides: u32,
        /// Close the lower end (the left one, on a horizontal axis) or the upper one with a
        /// face, when it is off the axis.
        #[serde(default)]
        cap_low: bool,
        #[serde(default)]
        cap_high: bool,
        #[serde(default = "yes")]
        smooth: bool,
    },
}

/// What `create_curve` asks for, the scene and the destination aside.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    pub plane: &'a CurvePlane,
    pub points: &'a [CurvePoint],
    pub closed: bool,
    pub segments: Option<u32>,
    pub mirror: Option<LineName>,
    pub shape: &'a CurveShape,
}

/// An agent's curve checked, as the core reads it: what the Estúdio's tool would hold after the
/// same points were clicked with the same settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub frame: Frame,
    /// Where the middle line or the axis crosses the plane's origin row or column.
    pub line_origin: Vec2,
    pub curve: Curve,
    pub shape: Shape,
    /// The new piece's name when the agent gives none.
    pub name: &'static str,
}

/// Checks `request` and turns it into what the core builds, saying in a sentence what to change
/// in the command when something is out of range.
pub fn drawn(request: &Request) -> Result<Drawn, String> {
    let origin = request.plane.origin;
    if origin.iter().any(|v| !v.is_finite()) {
        return Err("plane.origin tem um valor inválido".into());
    }
    let n = request.points.len();
    if n > MAX_POINTS {
        return Err(format!(
            "A curva tem {n} pontos; o máximo é {MAX_POINTS} (na metade espelhada, contando só a metade)"
        ));
    }
    let points: Vec<Vec2> = request.points.iter().map(|p| Vec2::from(p.at)).collect();
    if let Some(i) = points.iter().position(|p| !p.is_finite()) {
        return Err(format!("O ponto {i} da curva tem posição inválida"));
    }
    let segments = request.segments.unwrap_or(DEFAULT_SEGMENTS);
    if !(1..=MAX_SEGMENTS).contains(&segments) {
        return Err(format!(
            "segments vai de 1 a {MAX_SEGMENTS} (recebeu {segments})"
        ));
    }
    let frame = Frame::new(request.plane.view.view(), Vec3::from(origin));
    let (line_origin, shape, mirror, closed, name) = match *request.shape {
        CurveShape::Plate {
            thickness,
            side,
            smooth_walls,
            rings,
        } => {
            let mirror = request.mirror.map(LineName::line);
            if mirror.is_none() && !request.closed {
                return Err(
                    "Uma placa é um contorno fechado: use closed: true, ou mirror com a metade \
                     dele, as pontas na linha do meio"
                        .into(),
                );
            }
            if let Some(count) = rings
                && !(1..=MAX_RINGS).contains(&count)
            {
                return Err(format!("rings vai de 1 a {MAX_RINGS} (recebeu {count})"));
            }
            let thickness = match thickness {
                Some(t) if !t.is_finite() || !(0. ..=MAX_THICKNESS).contains(&t) => {
                    return Err(format!(
                        "thickness vai de 0 a {MAX_THICKNESS} m (recebeu {t})"
                    ));
                }
                Some(t) => t,
                None => default_thickness(&points, mirror.map(|line| (line, 0.))),
            };
            let shape = Shape::Plate(Plate {
                thickness,
                side: side.side(),
                smooth_walls,
                fill: rings.map_or(Fill::Single, |count| Fill::Rings { count }),
            });
            // The middle line goes through the plane's origin.
            (
                Vec2::ZERO,
                shape,
                mirror,
                request.closed && mirror.is_none(),
                PLATE_NAME,
            )
        }
        CurveShape::Lathe {
            axis,
            axis_offset,
            sides,
            smooth,
            ..
        } => {
            if request.mirror.is_some() {
                return Err(
                    "mirror vale só para a placa: o torno já gira o perfil em volta do eixo".into(),
                );
            }
            if !axis_offset.is_finite() || !(-LINE_REACH..=LINE_REACH).contains(&axis_offset) {
                return Err(format!(
                    "axis_offset vai de -{LINE_REACH} a {LINE_REACH} m (recebeu {axis_offset})"
                ));
            }
            if !(MIN_SIDES..=MAX_SIDES).contains(&sides) {
                return Err(format!(
                    "sides vai de {MIN_SIDES} a {MAX_SIDES} (recebeu {sides})"
                ));
            }
            let axis = axis.line();
            let shape = Shape::Lathe(Lathe {
                axis,
                sides,
                cap_first: false,
                cap_last: false,
                smooth,
            });
            let origin = line_origin(axis, axis_offset);
            // The caps are set below, once the points are relative to the axis.
            (origin, shape, None, request.closed, LATHE_NAME)
        }
    };
    let curve = Curve {
        points: request
            .points
            .iter()
            .zip(&points)
            .map(|(p, at)| Point {
                at: *at - line_origin,
                corner: p.corner,
            })
            .collect(),
        closed,
        segments,
        mirror,
    };
    let shape = match (shape, request.shape) {
        (
            Shape::Lathe(lathe),
            CurveShape::Lathe {
                cap_low, cap_high, ..
            },
        ) => {
            let [cap_first, cap_last] = lathe_caps(&curve, lathe.axis, *cap_low, *cap_high);
            Shape::Lathe(Lathe {
                cap_first,
                cap_last,
                ..lathe
            })
        }
        (shape, _) => shape,
    };
    Ok(Drawn {
        frame,
        line_origin,
        curve,
        shape,
        name,
    })
}

/// The result of `drawn` under a destination whose world matrix is `parent`, as the Estúdio's
/// Aplicar makes it. A closed Torno silhouette across the axis is refused saying to send one
/// half.
pub fn make(drawn: &Drawn, parent: Mat4) -> Result<Placed, String> {
    let lathe = match drawn.shape {
        Shape::Lathe(lathe) => Some(lathe.axis),
        Shape::Plate(_) => None,
    };
    let (line, closed) = outline(&drawn.curve, lathe);
    place(
        &drawn.curve,
        &drawn.shape,
        &drawn.frame,
        drawn.line_origin,
        &line,
        closed,
        Some(parent),
    )
    .map_err(|error| match lathe {
        Some(axis)
            if drawn.curve.closed
                && [Half::Positive, Half::Negative]
                    .iter()
                    .any(|which| core::half(&drawn.curve, axis, *which).is_ok()) =>
        {
            "O contorno fechado passa dos dois lados do eixo: mande só o perfil de um lado \
             (closed: false), com as pontas no eixo"
                .to_owned()
        }
        _ => error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_read_as_pairs_or_corners_and_write_back_the_same() {
        let points: Vec<CurvePoint> = serde_json::from_value(
            json!([[0.5, 1], {"at": [2, 3], "corner": true}, {"at": [4, 5]}]),
        )
        .unwrap();
        assert_eq!(
            points,
            [
                CurvePoint {
                    at: [0.5, 1.],
                    corner: false
                },
                CurvePoint {
                    at: [2., 3.],
                    corner: true
                },
                CurvePoint {
                    at: [4., 5.],
                    corner: false
                },
            ]
        );
        let again: Vec<CurvePoint> =
            serde_json::from_value(serde_json::to_value(&points).unwrap()).unwrap();
        assert_eq!(again, points);
        for bad in [
            json!([1]),
            json!({"at": [1, 2], "x": 1}),
            json!("a"),
            json!({"corner": true}),
        ] {
            let error = serde_json::from_value::<CurvePoint>(bad).unwrap_err();
            assert!(error.to_string().contains("[x, y]"), "{error}");
        }
    }

    #[test]
    fn the_caps_follow_where_the_ends_are_not_the_order_of_the_points() {
        // A cup's profile drawn top to bottom: the last point is the low one.
        let curve = Curve {
            points: [[0.3, 1.], [0.4, 0.5], [0.2, 0.]]
                .map(|at| Point {
                    at: Vec2::from(at),
                    corner: false,
                })
                .to_vec(),
            closed: false,
            segments: 1,
            mirror: None,
        };
        assert_eq!(
            lathe_caps(&curve, Line::Vertical, true, false),
            [false, true]
        );
        assert_eq!(
            lathe_caps(&curve, Line::Vertical, false, true),
            [true, false]
        );
        // An end on the axis takes no cap.
        let mut on_axis = curve.clone();
        on_axis.points[2].at.x = 0.;
        assert_eq!(
            lathe_caps(&on_axis, Line::Vertical, true, true),
            [true, false]
        );
    }

    #[test]
    fn the_destination_is_the_open_piece_or_its_parent() {
        let mut scene = Scene::new("Cena", crate::document::SceneKind::ThreeD);
        let mut group = Entity::new("Grupo", None);
        group.transform.position = [1., 0., 0.];
        group.model_source = Some("modelo".into());
        let mut piece = Entity::new("Peça", None);
        piece.parent = Some(group.id.clone());
        piece.transform.position = [0., 2., 0.];
        let (g, p) = (group.id.clone(), piece.id.clone());
        scene.entities.extend([group, piece]);
        assert_eq!(destination(&scene, &p, false), Some(Some(p.clone())));
        assert_eq!(destination(&scene, &p, true), Some(Some(g.clone())));
        assert_eq!(destination(&scene, &g, true), Some(None));
        assert_eq!(destination(&scene, "nada", false), None);
        assert_eq!(
            destination_world(&scene, &p, false),
            Some(Mat4::from_translation(Vec3::new(1., 2., 0.)))
        );
        assert_eq!(destination_world(&scene, &g, true), Some(Mat4::IDENTITY));
        let mut new = Entity::new("Nova", None);
        new.parent = Some(g);
        let id = new.id.clone();
        scene.entities.push(new);
        adopt_parent_source(&mut scene, &id);
        assert_eq!(
            scene.entity(&id).unwrap().model_source.as_deref(),
            Some("modelo")
        );
    }
}
