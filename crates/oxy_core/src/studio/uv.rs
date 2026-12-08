//! UVs as the Estúdio's UV tab changes them, for the editor and the agents alike: an edit put
//! into the document (the piece takes its new UVs and, when the paint goes along, the pixels of
//! its texture move with the faces, in the same step of the undo), and the edits an agent names
//! as data ([`UvEdit`]), each one the core call the UV tab makes, measured in pixels of the
//! texture.
use crate::{
    document::Scene,
    geometry::{
        ComponentId, EditableMesh, primitives,
        uv::{self, Flip, UvRect, UvSelection},
    },
    painting::uv_move::move_pixels,
    studio::{curve::PlaneView, select::Spec},
    texture_cache::TextureCache,
};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value as Json, json};

/// Why the pixels a carried edit moves could not be read.
pub const NO_PIXELS: &str = "Não foi possível ler os pixels desta textura.";
/// What the Console says when Auto UV had to lay the faces out smaller than the rest.
pub const SMALLER: &str = "As faces ficaram menores que as outras porque a textura está cheia.";
/// The largest side of a texture whose UVs an agent lays out again live (Auto UV, Desdobrar and
/// Separar ilhas): in the editor the edit runs where it draws, and on 4096 pixels it can take seconds.
pub const LIVE_MAX_SIDE: u32 = 2048;

/// Gives the piece `piece` of `scene` the mesh `mesh`. A ready-made shape becomes an editable
/// mesh first, as with the first geometry operation in Modelagem.
pub fn set_mesh(scene: &mut Scene, piece: &str, mesh: EditableMesh) -> Result<(), String> {
    let entity = scene.entity_mut(piece).ok_or("Peça não encontrada.")?;
    primitives::convert(entity)?;
    entity.mesh = Some(mesh);
    Ok(())
}

/// Gives the piece `piece` of `scene` the UVs of `after`, an edit of `before`. With a texture
/// to `carry`, the painting of the faces that moved goes with them on its image, in `images`
/// ([`move_pixels`]); when that is refused nothing changes, neither pixels nor UVs.
pub fn apply(
    scene: &mut Scene,
    images: &mut TextureCache,
    piece: &str,
    before: &EditableMesh,
    after: EditableMesh,
    carry: Option<&str>,
) -> Result<(), String> {
    let moved = match carry {
        Some(texture) => {
            let faces = uv::changed_faces(before, &after);
            let image = images.get(texture).ok_or(NO_PIXELS)?;
            (!faces.is_empty())
                .then(|| move_pixels(image, before, &after, &faces))
                .transpose()?
                .map(|image| (texture, image))
        }
        None => None,
    };
    set_mesh(scene, piece, after)?;
    if let Some((texture, image)) = moved {
        *images.get_mut(texture).ok_or(NO_PIXELS)? = image;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The edits as an agent names them.

/// The view Projetar da vista lays the faces out as: one of the six ready views, or a camera
/// at `eye` looking at `target` (in the scene).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjectView {
    Ready(PlaneView),
    Look { eye: Vec3, target: Vec3 },
}
impl ProjectView {
    /// The view matrix of the camera: x to the right, y up, looking along -z.
    pub fn matrix(&self) -> Result<Mat4, String> {
        match *self {
            Self::Ready(view) => {
                let view = view.view();
                let [_, up] = view.screen_axes();
                Ok(Mat4::look_to_rh(Vec3::ZERO, -view.axis(), up))
            }
            Self::Look { eye, target } => {
                let along = target - eye;
                if !(eye.is_finite() && target.is_finite()) || along.length() <= 1e-6 {
                    return Err(
                        "project: eye e target da vista precisam ser dois pontos diferentes, \
                         em metros na cena"
                            .into(),
                    );
                }
                // Straight up or down, the screen's up is the scene's -z, as in the top view.
                let up = if along.normalize().y.abs() > 0.999 {
                    Vec3::Z * along.y.signum()
                } else {
                    Vec3::Y
                };
                Ok(Mat4::look_at_rh(eye, target, up))
            }
        }
    }
}
impl Serialize for ProjectView {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Ready(view) => view.serialize(serializer),
            Self::Look { eye, target } => {
                json!({"eye": eye.to_array(), "target": target.to_array()}).serialize(serializer)
            }
        }
    }
}
impl<'de> Deserialize<'de> for ProjectView {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        let refused = || {
            serde::de::Error::custom(
                "project: view é front, back, left, right, top, bottom ou {\"eye\": [x, y, z], \
                 \"target\": [x, y, z]}",
            )
        };
        if value.is_string() {
            return serde_json::from_value(value)
                .map(Self::Ready)
                .map_err(|_| refused());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Look {
            eye: [f32; 3],
            target: [f32; 3],
        }
        let look: Look = serde_json::from_value(value).map_err(|_| refused())?;
        Ok(Self::Look {
            eye: Vec3::from(look.eye),
            target: Vec3::from(look.target),
        })
    }
}

/// How much `scale` stretches: one factor for both directions, or one across and one down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Factors(pub [f32; 2]);
impl Serialize for Factors {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for Factors {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        if let Some(both) = value.as_f64() {
            return Ok(Self([both as f32; 2]));
        }
        serde_json::from_value::<[f32; 2]>(value)
            .map(Self)
            .map_err(|_| {
                serde::de::Error::custom("scale: by é um número ou [across, down]: os fatores")
            })
    }
}

/// A rectangle of the texture, in pixels from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PixelBox {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

/// The axis a UV mirror flips along: `u` swaps left and right, `v` top and bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UvAxis {
    U,
    V,
}

/// One edit of the UVs, as `uv_edit` takes it (`type` tells which). Positions and moves are in
/// pixels of the texture (of [`crate::studio::mesh::PLAIN_ATLAS`] without one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum UvEdit {
    /// Auto UV: the faces go to free room of the texture, flat and at their real size, or at
    /// `density` pixels per unit of the piece.
    Auto {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        density: Option<f32>,
    },
    /// Projetar da vista: the faces laid out as `view` sees them, scaled into `target` (the
    /// rectangle around them on the image now, by default).
    Project {
        view: ProjectView,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<PixelBox>,
    },
    /// Mover: by `by` pixels, across and down.
    Move { by: [f32; 2] },
    /// Escalar: by `by`, away from `about` (the centre of the selection by default).
    Scale {
        by: Factors,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<[f32; 2]>,
    },
    /// Girar: `degrees` clockwise as seen on the image, around `about`.
    Rotate {
        degrees: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<[f32; 2]>,
    },
    /// Girar 90°: `turns` quarters, clockwise for a positive number, exactly.
    Quarter { turns: i32 },
    /// Espelhar ↔ (u) and ↕ (v), around the centre of the selection.
    Mirror { axis: UvAxis },
    /// Encaixar em pixels: every point on the nearest corner of a pixel.
    Snap,
    /// Separar, in the warning of overlaps: the islands that lie on others go to free room.
    SeparateOverlaps,
    /// Desdobrar: the faces laid out as [`Auto`](Self::Auto) lays them, flat, at their real
    /// size and `density`, but a neighbour that bends by `angle` degrees or less (default
    /// [`uv::UNFOLD_ANGLE`]) joins its island turned about the shared edge (see
    /// [`uv::unfold_layout`]). The edges `seams` names (an edge select, resolved by the
    /// command) are never joined; with `keep_seams`, nor are those where the UVs part now.
    Unwrap {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        density: Option<f32>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "seams_spec"
        )]
        seams: Option<Spec>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_seams: bool,
    },
}
/// The `seams` of an unwrap, its refusal naming the field.
fn seams_spec<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Spec>, D::Error> {
    match Json::deserialize(deserializer)? {
        Json::Null => Ok(None),
        value => Spec::parse(&value)
            .map(Some)
            .map_err(|error| serde::de::Error::custom(format!("uv_edit unwrap: seams: {error}"))),
    }
}

impl UvEdit {
    /// The `type` as written in JSON.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Auto { .. } => "auto",
            Self::Project { .. } => "project",
            Self::Move { .. } => "move",
            Self::Scale { .. } => "scale",
            Self::Rotate { .. } => "rotate",
            Self::Quarter { .. } => "quarter",
            Self::Mirror { .. } => "mirror",
            Self::Snap => "snap",
            Self::SeparateOverlaps => "separate_overlaps",
            Self::Unwrap { .. } => "unwrap",
        }
    }
    /// Whether it lays islands out again on free room of the image, which takes long on a large
    /// one (see [`LIVE_MAX_SIDE`]).
    pub fn lays_out(&self) -> bool {
        matches!(
            self,
            Self::Auto { .. } | Self::SeparateOverlaps | Self::Unwrap { .. }
        )
    }
}

/// The UVs an edit left, and what it tells as it is.
#[derive(Clone, Debug)]
pub struct UvEdited {
    pub mesh: EditableMesh,
    pub notes: Vec<String>,
}

/// `at`, in pixels of an image of `size`, in UV.
fn in_uv(at: [f32; 2], size: [u32; 2]) -> Vec2 {
    Vec2::from(at) / Vec2::new(size[0].max(1) as f32, size[1].max(1) as f32)
}

/// Refuses a number that is not one, naming the field.
fn finite(values: &[f32], field: &str) -> Result<(), String> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(format!("uv_edit: {field} precisa ser um número"))
    }
}

/// Edits the UVs of `faces` of `mesh` (with `islands`, of the whole islands they are in), on an
/// image of `size` pixels, as the UV tab does: `world` is the piece's world matrix, which
/// Projetar da vista composes with the view. Separar ilhas takes the whole piece. `seams` are
/// the edges the `seams` select of an unwrap named, which the command resolves (the other edits
/// take none). What the core refuses is the answer.
pub fn edit(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    islands: bool,
    edit: &UvEdit,
    size: [u32; 2],
    world: Mat4,
    seams: &[ComponentId],
) -> Result<UvEdited, String> {
    let selection = if islands {
        UvSelection::from_islands(mesh, faces)
    } else {
        UvSelection::from_faces(mesh, faces)
    };
    let chosen = selection.faces(mesh);
    let mut notes = Vec::new();
    let edited = match edit {
        UvEdit::Auto { density } => {
            let layout = uv::auto_layout(mesh, &chosen, size, *density)?;
            if layout.wanted.is_some_and(|wanted| layout.density < wanted) {
                notes.push(SMALLER.to_owned());
            }
            layout.mesh
        }
        UvEdit::Project { view, target } => {
            let target = match target {
                Some(rect) => {
                    finite(&[rect.min, rect.max].concat(), "target")?;
                    UvRect::new(in_uv(rect.min, size), in_uv(rect.max, size))
                }
                None => uv::projection_target(mesh, &chosen),
            };
            uv::project_from_view(mesh, &chosen, view.matrix()? * world, target, size)?
        }
        UvEdit::Move { by } => {
            finite(by, "by")?;
            uv::translate(mesh, &selection, in_uv(*by, size), size)?
        }
        UvEdit::Scale { by, about } => {
            finite(&by.0, "by")?;
            let about = about.map(|at| in_uv(at, size));
            uv::scale(mesh, &selection, Vec2::from(by.0), about, size)?
        }
        UvEdit::Rotate { degrees, about } => {
            finite(&[*degrees], "degrees")?;
            let about = about.map(|at| in_uv(at, size));
            uv::rotate(mesh, &selection, degrees.to_radians(), about, size)?
        }
        UvEdit::Quarter { turns } => uv::rotate_quarter(mesh, &selection, *turns, size)?,
        UvEdit::Mirror { axis } => {
            let flip = match axis {
                UvAxis::U => Flip::Horizontal,
                UvAxis::V => Flip::Vertical,
            };
            uv::mirror(mesh, &selection, flip, None, size)?
        }
        UvEdit::Snap => {
            let snapped = uv::snap_to_pixels(mesh, &selection, size)?;
            match snapped.skipped.len() {
                0 => {}
                1 => notes.push(format!(
                    "A face {} ficou como estava: em pixels inteiros, ela ficaria sem área",
                    snapped.skipped[0]
                )),
                _ => notes.push(format!(
                    "As faces {} ficaram como estavam: em pixels inteiros, elas ficariam sem área",
                    listed(&snapped.skipped)
                )),
            }
            snapped.mesh
        }
        UvEdit::SeparateOverlaps => uv::separate_overlaps(mesh, size)?,
        UvEdit::Unwrap {
            angle,
            density,
            keep_seams,
            ..
        } => {
            let request = Unwrap {
                angle: *angle,
                density: *density,
                seams,
                keep_seams: *keep_seams,
            };
            unwrap(mesh, &chosen, size, &request, &mut notes)?
        }
    };
    if uv::changed_faces(mesh, &edited).is_empty() {
        notes.push("Nenhuma UV mudou".to_owned());
    }
    Ok(UvEdited {
        mesh: edited,
        notes,
    })
}

/// An unwrap as the command gives it, its seams resolved to edges.
struct Unwrap<'a> {
    angle: Option<f32>,
    density: Option<f32>,
    seams: &'a [ComponentId],
    keep_seams: bool,
}

/// What an unwrap tells when `keep_seams` leaves no edge to join.
pub const NOTHING_TO_JOIN: &str = "keep_seams: o UV já se divide em todas as arestas entre as \
    faces escolhidas, então nada se juntou; para juntar, tire keep_seams e diga os cortes em \
    seams";
/// What an unwrap tells when none of its seams runs between two of its faces.
pub const SEAMS_ELSEWHERE: &str =
    "Nenhuma aresta de seams fica entre duas das faces escolhidas: as costuras não mudaram nada";

/// Unwraps `chosen` (see [`uv::unfold_layout`]), telling in `notes` the islands and the density
/// it took, and when the seams it was given change nothing.
fn unwrap(
    mesh: &EditableMesh,
    chosen: &[ComponentId],
    size: [u32; 2],
    request: &Unwrap,
    notes: &mut Vec<String>,
) -> Result<EditableMesh, String> {
    let angle = match request.angle {
        None => uv::UNFOLD_ANGLE,
        Some(angle)
            if angle.is_finite() && (0. ..=uv::MAX_UNFOLD_ANGLE).contains(&f64::from(angle)) =>
        {
            f64::from(angle)
        }
        Some(angle) => {
            return Err(format!(
                "uv_edit unwrap: angle precisa ser um número de 0 a {} graus; recebeu {angle}",
                uv::MAX_UNFOLD_ANGLE
            ));
        }
    };
    // A seam joins nothing unless it runs between two of the faces laid out.
    let prepared = mesh.prepared();
    let mut taken = vec![false; mesh.data().faces.len()];
    for face in chosen {
        if let Some(&place) = prepared.faces.get(face) {
            taken[place] = true;
        }
    }
    let between = |edge: &ComponentId| {
        prepared.edges.get(edge).is_some_and(|&place| {
            matches!(prepared.incident_faces[place].as_slice(),
                [(a, _), (b, _)] if taken[*a] && taken[*b])
        })
    };
    if !request.seams.is_empty() && !request.seams.iter().any(between) {
        notes.push(SEAMS_ELSEWHERE.to_owned());
    }
    let kept = if request.keep_seams {
        uv::seams(mesh, chosen)
    } else {
        Vec::new()
    };
    let mut seams = request.seams.to_vec();
    seams.extend(kept.iter().copied());
    let unfolded = uv::unfold_layout(mesh, chosen, size, request.density, angle, &seams)?;
    let layout = unfolded.layout;
    let islands = match unfolded.islands {
        1 => "1 ilha".to_owned(),
        count => format!("{count} ilhas"),
    };
    notes.push(format!(
        "O desdobrar deu {islands}, a {} pixels por unidade da peça",
        layout.density.to_string().replace('.', ",")
    ));
    if layout.wanted.is_some_and(|wanted| layout.density < wanted) {
        notes.push(SMALLER.to_owned());
    }
    // Only when the splits of today alone part every edge between the faces: when the seams
    // given part the rest, the note would blame the UV for cuts the request asked for.
    let shared = prepared
        .incident_faces
        .iter()
        .filter(|uses| matches!(uses.as_slice(), [(a, _), (b, _)] if taken[*a] && taken[*b]))
        .count();
    if !kept.is_empty() && kept.len() == shared {
        notes.push(NOTHING_TO_JOIN.to_owned());
    }
    Ok(layout.mesh)
}

/// "1, 2 e 3".
fn listed(ids: &[ComponentId]) -> String {
    let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
    match ids.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} e {last}", first.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document::{Asset, AssetKind, Entity, Primitive, Project, SceneKind},
        edit_history::CommandHistory,
        painting::PaintImage,
    };

    const SIZE: [u32; 2] = [96, 64];
    const BASE: [u8; 4] = [235, 231, 218, 255];
    const RED: [u8; 4] = [198, 82, 63, 255];

    /// A project with a cube that shows the texture "atlas", and the pixels of that texture:
    /// plain, with the face the tests move painted red.
    fn painted() -> (Project, TextureCache, EditableMesh, UvSelection) {
        let mut project = crate::editing::blank_project("UV", SceneKind::ThreeD).unwrap();
        project.assets.push(Asset {
            id: "atlas".into(),
            name: "Atlas".into(),
            path: "Atlas.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut piece = Entity::new("Caixa", Some(Primitive::Cube));
        piece.id = "caixa".into();
        piece.material.texture = Some("atlas".into());
        let mut converted = piece.clone();
        primitives::convert(&mut converted).unwrap();
        let mesh = converted.mesh.unwrap();
        project.scenes[0].entities.push(piece);
        // A face alone on the image, with room beside it once it moves up half a cell.
        let island = uv::islands(&mesh)
            .into_iter()
            .find(|island| island.faces.len() == 1)
            .unwrap();
        let selection = UvSelection::from_faces(&mesh, &island.faces);
        let mut image = PaintImage::new(SIZE[0], SIZE[1], BASE).unwrap();
        image.fill_faces(&mesh, &island.faces, RED).unwrap();
        let mut images = TextureCache::default();
        images.insert("atlas".into(), image);
        (project, images, mesh, selection)
    }
    fn reds(image: &PaintImage) -> Vec<[u32; 2]> {
        (0..image.height)
            .flat_map(|y| (0..image.width).map(move |x| [x, y]))
            .filter(|[x, y]| image.pixel(*x, *y) == RED)
            .collect()
    }

    #[test]
    fn the_uvs_and_the_pixels_change_together_and_undo_together() {
        let (mut project, mut images, before, selection) = painted();
        let start = (project.clone(), images.get("atlas").unwrap().clone());
        let was = uv::bounds(&before, &selection).unwrap();
        let red_before = reds(&start.1);
        assert_eq!(red_before.len(), 32 * 32);
        // The face turns a quarter where it is: every pixel of it moves, none leaves its cell.
        let after = uv::rotate_quarter(&before, &selection, 1, SIZE).unwrap();
        // A corner of the face painted another colour tells where the painting went.
        let corner = red_before[0];
        images
            .get_mut("atlas")
            .unwrap()
            .set_pixel(corner[0], corner[1], [0, 0, 255, 255]);
        let marked = images.get("atlas").unwrap().clone();

        let mut history = CommandHistory::new();
        history.begin("Girar UV 90°", &project, &images);
        apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &before,
            after.clone(),
            Some("atlas"),
        )
        .unwrap();
        assert_eq!(history.commit(&project, &mut images), Ok(true));
        assert_eq!(history.undo_len(), 1, "one step for the UVs and the pixels");

        // The shape became a mesh with the new UVs, and the painting turned with the face.
        let piece = &project.scenes[0].entities[0];
        assert!(piece.primitive.is_none());
        assert_eq!(piece.mesh.as_ref(), Some(&after));
        let is = uv::bounds(&after, &selection).unwrap();
        assert!(is.min.abs_diff_eq(was.min, 1e-6) && is.max.abs_diff_eq(was.max, 1e-6));
        let now = images.get("atlas").unwrap();
        assert_eq!(
            now,
            &move_pixels(&marked, &before, &after, &selection.faces(&before)).unwrap()
        );
        let blue = |image: &PaintImage| {
            (0..image.height)
                .flat_map(|y| (0..image.width).map(move |x| [x, y]))
                .find(|[x, y]| image.pixel(*x, *y) == [0, 0, 255, 255])
                .unwrap()
        };
        assert_ne!(
            blue(now),
            blue(&marked),
            "the marked pixel moved with the face"
        );
        // The top-left pixel of the cell goes to its top-right one in a quarter turn.
        assert_eq!(blue(now), [corner[0] + 31, corner[1]]);

        // Ctrl+Z brings the two back in one step, and Ctrl+Y redoes the two.
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(project.scenes[0].entities[0], start.0.scenes[0].entities[0]);
        assert_eq!(images.get("atlas").unwrap(), &marked);
        history.redo(&mut project, &mut images).unwrap();
        assert_eq!(project.scenes[0].entities[0].mesh.as_ref(), Some(&after));
        assert_eq!(
            blue(images.get("atlas").unwrap()),
            [corner[0] + 31, corner[1]]
        );
    }

    #[test]
    fn without_the_paint_only_the_uvs_change() {
        let (mut project, mut images, before, selection) = painted();
        let pixels = images.get("atlas").unwrap().clone();
        let after = uv::rotate_quarter(&before, &selection, 1, SIZE).unwrap();
        apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &before,
            after.clone(),
            None,
        )
        .unwrap();
        assert_eq!(project.scenes[0].entities[0].mesh.as_ref(), Some(&after));
        assert_eq!(images.get("atlas").unwrap(), &pixels);
        // An edit that moved no face leaves the pixels alone too, with the paint going along.
        apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &after,
            after.clone(),
            Some("atlas"),
        )
        .unwrap();
        assert_eq!(images.get("atlas").unwrap(), &pixels);
    }

    #[test]
    fn a_refused_carry_changes_neither_the_pixels_nor_the_uvs() {
        let (mut project, mut images, before, selection) = painted();
        let start = project.clone();
        let pixels = images.get("atlas").unwrap().clone();
        let after = uv::rotate_quarter(&before, &selection, 1, SIZE).unwrap();
        // The texture is not there to be read.
        let refused = apply(
            &mut project.scenes[0],
            &mut images,
            "caixa",
            &before,
            after.clone(),
            Some("outra"),
        )
        .unwrap_err();
        assert_eq!(refused, NO_PIXELS);
        assert_eq!(project, start);
        // The piece is not in the scene.
        let refused = apply(
            &mut project.scenes[0],
            &mut images,
            "ausente",
            &before,
            after,
            Some("atlas"),
        )
        .unwrap_err();
        assert_eq!(refused, "Peça não encontrada.");
        assert_eq!(project, start);
        assert_eq!(images.get("atlas").unwrap(), &pixels);
    }

    #[test]
    fn the_ready_views_look_as_the_camera_of_that_view_does() {
        for view in [
            PlaneView::Front,
            PlaneView::Back,
            PlaneView::Left,
            PlaneView::Right,
            PlaneView::Top,
            PlaneView::Bottom,
        ] {
            let matrix = ProjectView::Ready(view).matrix().unwrap();
            let [right, up] = view.view().screen_axes();
            assert!(matrix.transform_vector3(right).abs_diff_eq(Vec3::X, 1e-6));
            assert!(matrix.transform_vector3(up).abs_diff_eq(Vec3::Y, 1e-6));
        }
        // A camera looking straight down sees the scene as the top view does.
        let down = ProjectView::Look {
            eye: Vec3::new(0., 5., 0.),
            target: Vec3::ZERO,
        };
        let top = ProjectView::Ready(PlaneView::Top).matrix().unwrap();
        assert!(
            down.matrix()
                .unwrap()
                .transform_vector3(Vec3::X)
                .abs_diff_eq(top.transform_vector3(Vec3::X), 1e-6)
        );
        let same = ProjectView::Look {
            eye: Vec3::ONE,
            target: Vec3::ONE,
        };
        assert!(
            same.matrix()
                .unwrap_err()
                .contains("dois pontos diferentes")
        );
    }

    #[test]
    fn an_edit_in_pixels_is_the_core_call_in_uv() {
        let (_, _, mesh, selection) = painted();
        let faces = selection.faces(&mesh);
        let moved = edit(
            &mesh,
            &faces,
            false,
            &UvEdit::Move { by: [0., -12.] },
            SIZE,
            Mat4::IDENTITY,
            &[],
        )
        .unwrap();
        let core = uv::translate(&mesh, &selection, Vec2::new(0., -12. / 64.), SIZE);
        assert_eq!(moved.mesh, core.unwrap());
        assert!(moved.notes.is_empty());
        // Nothing to move: the note says so.
        let still = edit(
            &mesh,
            &faces,
            false,
            &UvEdit::Move { by: [0., 0.] },
            SIZE,
            Mat4::IDENTITY,
            &[],
        )
        .unwrap();
        assert_eq!(still.notes, ["Nenhuma UV mudou"]);
        let bad = edit(
            &mesh,
            &faces,
            false,
            &UvEdit::Rotate {
                degrees: f32::NAN,
                about: None,
            },
            SIZE,
            Mat4::IDENTITY,
            &[],
        );
        assert_eq!(bad.unwrap_err(), "uv_edit: degrees precisa ser um número");
    }
}
