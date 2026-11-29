//! UVs laid out as the faces are seen from a camera.
use super::{MIN_FACE_AREA, UvRect, face_triangles, image_area, pixels, replaced};
use crate::geometry::{ComponentId, EditableMesh};
use glam::{DVec2, DVec3, Mat4, Vec2};

/// The least a face may keep of its area when seen from the camera: under a thousandth of it,
/// less than a sixteenth of a degree from edge-on, it is a line on the image.
const EDGE_ON: f64 = 1e-3;

/// The faces of `faces` that the piece has, as places in it and in its order; refused when
/// there is none or one is missing.
pub(super) fn chosen(mesh: &EditableMesh, faces: &[ComponentId]) -> Result<Vec<usize>, String> {
    if faces.is_empty() {
        return Err("Selecione as faces a mapear.".into());
    }
    let prepared = mesh.prepared();
    let mut places = Vec::with_capacity(faces.len());
    for face in faces {
        places.push(*prepared.faces.get(face).ok_or(
            "Uma das faces escolhidas não existe mais nesta peça. Selecione as faces de novo.",
        )?);
    }
    places.sort_unstable();
    places.dedup();
    Ok(places)
}

/// The rectangle to offer [`project_from_view`] for `faces`: the one around them on the image
/// now, cut to the image, so the new layout takes the place of the old one. The whole image
/// when that has no width or no height, as for faces not laid out yet, or when a face is
/// missing.
pub fn projection_target(mesh: &EditableMesh, faces: &[ComponentId]) -> UvRect {
    let around = chosen(mesh, faces).ok().and_then(|places| {
        UvRect::around(places.into_iter().flat_map(|face| {
            mesh.data().faces[face]
                .corners
                .iter()
                .map(|corner| Vec2::from(corner.uv))
        }))
    });
    match around {
        Some(rect) => {
            let cut = UvRect {
                min: rect.min.clamp(Vec2::ZERO, Vec2::ONE),
                max: rect.max.clamp(Vec2::ZERO, Vec2::ONE),
            };
            if cut.size().min_element() > super::JOIN_TOLERANCE {
                cut
            } else {
                UvRect::IMAGE
            }
        }
        None => UvRect::IMAGE,
    }
}

/// Lays `faces` out on the image as the camera sees them. `view` takes a point of the piece to
/// the space of the camera (x to the right, y up, looking along -z): the camera's view matrix
/// times the world matrix of the piece, as the caller composes them. The points are dropped
/// straight onto the view plane, with no perspective, so parallel edges stay parallel.
///
/// Faces that share an edge come out joined along it, as one island, and a face seen from
/// behind comes out mirrored, as it is seen. The layout is scaled by
/// one factor, in pixels of an image of `image_size`, to the largest size that fits `target`,
/// and centred in it: it keeps on the image the proportions it has on the screen. Refused when
/// one of the faces is edge-on to the camera, which would leave it without area on the image,
/// and when `target` is not a rectangle inside the image.
pub fn project_from_view(
    mesh: &EditableMesh,
    faces: &[ComponentId],
    view: Mat4,
    target: UvRect,
    image_size: [u32; 2],
) -> Result<EditableMesh, String> {
    let size = pixels(image_size)?;
    let places = chosen(mesh, faces)?;
    if !view.is_finite() {
        return Err("A vista da câmera tem um valor que não é um número.".into());
    }
    let (low, high) = (target.min.as_dvec2() * size, target.max.as_dvec2() * size);
    let inside = target.min.is_finite()
        && target.max.is_finite()
        && target.min.cmpge(Vec2::ZERO).all()
        && target.max.cmple(Vec2::ONE).all();
    let room = high - low;
    if !inside || room.min_element() <= 0. {
        return Err(
            "A área de destino precisa ser um retângulo com tamanho, dentro da imagem.".into(),
        );
    }
    let view = view.as_dmat4();
    let data = mesh.data();
    let seen = |face: usize, corner: usize| -> DVec3 {
        let vertex = data.faces[face].corners[corner].vertex;
        view.transform_point3(mesh.position(vertex).expect("Validated vertex").as_dvec3())
    };
    // On the image y grows downwards; on the screen, upwards.
    let flat = |at: DVec3| DVec2::new(at.x, -at.y);
    let triangles = face_triangles(mesh);
    for &face in &places {
        let (mut real, mut shown) = (0., 0.);
        for triangle in triangles[face] {
            let [a, b, c] = triangle.corners.map(|corner| seen(face, corner));
            real += (b - a).cross(c - a).length() * 0.5;
            shown += (flat(b) - flat(a)).perp_dot(flat(c) - flat(a)).abs() * 0.5;
        }
        // The comparison also refuses a view that flattens everything, and one without numbers.
        if !(shown > real * EDGE_ON && shown.is_finite()) {
            return Err(
                "Uma das faces escolhidas está de perfil para a câmera: vista assim, ficaria \
                 sem área na imagem. Gire a vista ou tire essa face da seleção."
                    .into(),
            );
        }
    }
    // The corners of each face on the view plane, then on the image.
    let mut laid: Vec<Vec<DVec2>> = places
        .iter()
        .map(|&face| {
            (0..data.faces[face].corners.len())
                .map(|corner| flat(seen(face, corner)))
                .collect()
        })
        .collect();
    let (min, max) = laid
        .iter()
        .flatten()
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(min, max), at| {
            (min.min(*at), max.max(*at))
        });
    // A face with area as seen gives the layout a width and a height.
    let factor = (room / (max - min)).min_element();
    let (from, to) = ((min + max) * 0.5, (low + high) * 0.5);
    for at in laid.iter_mut().flatten() {
        *at = to + (*at - from) * factor;
    }
    let covers = places
        .iter()
        .zip(&laid)
        .all(|(&face, at)| image_area(triangles[face], |corner| at[corner]) >= MIN_FACE_AREA);
    if !covers {
        return Err(
            "A área de destino é pequena demais para essas faces: uma delas ficaria sem área \
             na imagem. Escolha uma área maior."
                .into(),
        );
    }
    let moved: Vec<(usize, usize, DVec2)> = places
        .iter()
        .zip(&laid)
        .flat_map(|(&face, at)| {
            at.iter()
                .enumerate()
                .map(move |(corner, at)| (face, corner, *at))
        })
        .collect();
    replaced(mesh, size, &moved)
}
