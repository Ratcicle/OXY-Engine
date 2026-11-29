//! What the status line under the 3D view says in the UV tab: what is selected, how large it
//! is on the image and the next step, in a few words.
use super::select::{Selected, UvMode};

/// A number of pixels: whole without decimals, any other with one.
pub(crate) fn pixels(value: f32) -> String {
    if (value - value.round()).abs() < 0.05 {
        // Adding zero keeps a hair under zero from reading "-0".
        format!("{:.0}", value.round() + 0.)
    } else {
        format!("{value:.1}")
    }
}

/// What is selected and its size on an image of `size`: "Ilha · 85 × 128 px", "3 faces · …",
/// or where a point alone is.
pub(crate) fn title(mode: UvMode, selected: &Selected, size: [u32; 2]) -> String {
    let count = match mode {
        UvMode::Island => selected.islands,
        UvMode::Face => selected.faces.len(),
        UvMode::Point => selected.chosen.len(),
    };
    let (one, many, none) = match mode {
        UvMode::Island => ("Ilha", "ilhas", "Nenhuma ilha selecionada"),
        UvMode::Face => ("Face", "faces", "Nenhuma face selecionada"),
        UvMode::Point => ("Ponto", "pontos", "Nenhum ponto selecionado"),
    };
    let Some(bounds) = selected.bounds.filter(|_| count > 0) else {
        return none.to_owned();
    };
    let scale = glam::Vec2::new(size[0] as f32, size[1] as f32);
    let (corner, extent) = (bounds.min * scale, bounds.size() * scale);
    let what = if count == 1 {
        one.to_owned()
    } else {
        format!("{count} {many}")
    };
    if mode == UvMode::Point && count == 1 {
        format!("{what} · {}, {} px", pixels(corner.x), pixels(corner.y))
    } else {
        format!("{what} · {} × {} px", pixels(extent.x), pixels(extent.y))
    }
}

/// The next step, in the fewest words.
pub(crate) fn hint(mode: UvMode, selected: &Selected, dragging: bool) -> &'static str {
    if dragging {
        return "Esc cancela";
    }
    match mode {
        _ if !selected.is_empty() => "arraste para mover",
        UvMode::Island => "clique numa ilha",
        UvMode::Face => "clique numa face",
        UvMode::Point => "clique num ponto",
    }
}

/// The first sentence of what the core says when it refuses an edit: the status line has room
/// for no more.
pub(crate) fn first_sentence(text: &str) -> &str {
    match text.find(". ") {
        Some(end) => &text[..=end],
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::super::select::Picked;
    use super::*;
    use oxy_core::{
        document::Primitive,
        geometry::{
            primitives::{self, Parameters},
            uv::{self, UvSelection},
        },
    };

    #[test]
    fn the_status_line_tells_what_is_selected_and_its_size_in_pixels() {
        let cube = primitives::generate(Primitive::Cube, 8, Parameters::default()).unwrap();
        let islands = uv::islands(&cube);
        let strip = islands
            .iter()
            .find(|island| island.faces.len() == 3)
            .unwrap();
        let alone: Vec<_> = islands
            .iter()
            .filter(|island| island.faces.len() == 1)
            .collect();
        let pick = |faces: Vec<u32>| Picked {
            faces,
            points: UvSelection::default(),
        };
        // The atlas of the cube is three cells by two: on 96 by 64 pixels, 32 pixels each.
        let size = [96, 64];
        let one = Selected::of(&cube, UvMode::Island, &pick(alone[0].faces.clone()));
        assert_eq!(title(UvMode::Island, &one, size), "Ilha · 32 × 32 px");
        assert_eq!(hint(UvMode::Island, &one, false), "arraste para mover");
        assert_eq!(hint(UvMode::Island, &one, true), "Esc cancela");
        // On 256 pixels a third of the image is not a whole number of them.
        assert_eq!(
            title(UvMode::Island, &one, [256, 256]),
            "Ilha · 85.3 × 128 px"
        );
        let both = pick(vec![alone[0].faces[0], alone[1].faces[0]]);
        let two = Selected::of(&cube, UvMode::Island, &both);
        assert!(title(UvMode::Island, &two, size).starts_with("2 ilhas · "));
        let faces = Selected::of(&cube, UvMode::Face, &pick(strip.faces[..2].to_vec()));
        assert!(title(UvMode::Face, &faces, size).starts_with("2 faces · "));
        let face = Selected::of(&cube, UvMode::Face, &pick(strip.faces[..1].to_vec()));
        assert_eq!(title(UvMode::Face, &face, size), "Face · 32 × 32 px");

        // A point alone has a place, and several have a size.
        let points = uv::points(&cube);
        let corner = points
            .iter()
            .find(|point| point.uv == glam::Vec2::ZERO)
            .expect("A point at the corner of the image");
        let picked = Picked {
            faces: Vec::new(),
            points: UvSelection::from_points(std::slice::from_ref(corner)),
        };
        let point = Selected::of(&cube, UvMode::Point, &picked);
        assert_eq!(title(UvMode::Point, &point, size), "Ponto · 0, 0 px");
        assert_eq!(hint(UvMode::Point, &point, false), "arraste para mover");
        let picked = Picked {
            faces: Vec::new(),
            points: UvSelection::from_faces(&cube, &alone[0].faces),
        };
        let four = Selected::of(&cube, UvMode::Point, &picked);
        assert_eq!(title(UvMode::Point, &four, size), "4 pontos · 32 × 32 px");

        // With nothing selected, the line says what a click would take.
        let none = Selected::of(&cube, UvMode::Island, &Picked::default());
        for (mode, text, next) in [
            (
                UvMode::Island,
                "Nenhuma ilha selecionada",
                "clique numa ilha",
            ),
            (UvMode::Face, "Nenhuma face selecionada", "clique numa face"),
            (
                UvMode::Point,
                "Nenhum ponto selecionado",
                "clique num ponto",
            ),
        ] {
            assert_eq!(title(mode, &none, size), text);
            assert_eq!(hint(mode, &none, false), next);
        }
    }

    #[test]
    fn pixels_show_a_decimal_only_when_they_have_one() {
        assert_eq!(pixels(85.), "85");
        assert_eq!(pixels(85.33), "85.3");
        assert_eq!(pixels(127.99), "128");
        assert_eq!(pixels(0.5), "0.5");
        assert_eq!(pixels(-0.01), "0");
    }

    #[test]
    fn a_refusal_is_told_by_its_first_sentence() {
        assert_eq!(
            first_sentence(
                "A seleção sairia da imagem. Mova, gire ou reduza de modo que ela fique inteira."
            ),
            "A seleção sairia da imagem."
        );
        assert_eq!(
            first_sentence("Uma face ficaria sem área na imagem, e não haveria onde pintá-la."),
            "Uma face ficaria sem área na imagem, e não haveria onde pintá-la."
        );
        assert_eq!(first_sentence("Sem ponto final"), "Sem ponto final");
    }
}
