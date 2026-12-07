//! The `studio` section of the catalog: the names and ranges the Estúdio commands, the
//! oxy_studio reads and the component selections take, read from the constants and the types
//! the commands parse with, so the catalog never tells a value the commands would refuse.
use crate::{
    animation,
    command::KeyInterpolation,
    geometry::{atlas, bevel, curve as curves, cuts, primitives, proportional, uv as unfold},
    painting::{self, palette, resize},
    studio::{curve, keys, mesh, paint, read, select, texture, uv},
};
use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};

/// The names serde accepts for `T`, read from its "unknown variant" message: a plain enum takes
/// a text, a tagged one an object whose `type` (or `op`) is the name.
pub fn variants<T: DeserializeOwned>() -> Vec<String> {
    const PROBE: &str = "__oxy_catalog__";
    for probe in [json!(PROBE), json!({"type": PROBE}), json!({"op": PROBE})] {
        if let Err(error) = serde_json::from_value::<T>(probe) {
            let message = error.to_string();
            if message.starts_with("unknown variant") {
                // The names between backticks: the one given, then the ones accepted.
                return message
                    .split('`')
                    .skip(1)
                    .step_by(2)
                    .skip(1)
                    .map(str::to_owned)
                    .collect();
            }
        }
    }
    Vec::new()
}

fn range<T: Copy + serde::Serialize>(range: &std::ops::RangeInclusive<T>) -> Json {
    json!([range.start(), range.end()])
}

/// The section, for agents (English, as the MCP descriptions).
pub fn section() -> Json {
    let views = variants::<curve::PlaneView>();
    json!({
        "about": "Names and ranges of the Estúdio commands of oxy_apply (convert_to_mesh, \
            set_shape, mesh_edit, separate_piece, join_pieces, create_curve, uv_edit, texture, \
            paint, edit_keys) and of the oxy_studio reads. A range is [min, max], both included; \
            sizes and positions on a texture are its pixels, from its top-left corner, y down. \
            One batch takes up to batch_commands_max of these commands; a longer one is \
            refused whole.",
        "batch_commands_max": crate::command::MAX_STUDIO_COMMANDS,
        "select": {
            "modes": select::MODES,
            "forms": select::FORMS,
            "fields": select::KEYS,
            "where": {
                "modes": select::MODES,
                "normal_of_edges_and_vertices": "those on a face within `within` of normal",
                "fields": ["normal", "within", "box", "space"],
                "within_degrees": [0, 180],
                "within_default": select::DEFAULT_WITHIN,
                "spaces": variants::<mesh::Space>(),
            },
            "any_joined_max": select::MAX_JOINED,
            "example": {"mode": "face", "where": {"normal": [0, 1, 0], "within": 15}},
        },
        "set_shape": {
            "segments": range(&primitives::SEGMENTS),
            "subdivisions": [1, primitives::MAX_SUBDIVISIONS],
            "bevel_segments": [1, primitives::MAX_BEVEL_SEGMENTS],
        },
        "mesh_edit": {
            "types": variants::<mesh::MeshEdit>(),
            "bevel_segments": range(&bevel::SEGMENTS),
            "bevel_seconds_max": mesh::BEVEL_LIMIT.as_secs_f32(),
            "bevel_straight_degrees": bevel::STRAIGHT_DEGREES,
            "bevel_crossing_degrees": bevel::crossing_degrees(),
            "loop_cut_count": range(&cuts::LOOP_CUTS),
            "loop_cut_slide": [-1, 1],
            "loop_cut_slide_reach": cuts::LOOP_SLIDE_REACH,
            "loop_cut_position": "cut i (0 to count - 1) crosses the edge at (i + 1 + \
                loop_cut_slide_reach x slide) / (count + 1) of it, from its first vertex (as \
                oxy_studio lists it) toward its second",
            "component_ids": "an edit that adds or removes components (bevel, loop_cut, knife, \
                extrude, dissolve...) renumbers the mesh: ids read before it name other \
                components after it, also later in the same batch. Chain with {\"from\": N}, \
                or find them again with where, loop or ring",
            "knife_segments_max": mesh::MAX_KNIFE_SEGMENTS,
            "merge_at": variants::<mesh::MergeAt>(),
            "axes": variants::<mesh::AxisName>(),
            "spaces": variants::<mesh::Space>(),
            "directions": ["normal", "x", "y", "z", "[x, y, z]"],
            "about": ["selection", "pivot", "origin", "[x, y, z]"],
            "mirror_about": ["pivot", "origin", "a number on the axis"],
            "mirror_weld": "without weld the halves are welded only when the mesh stays on one \
                side of the plane; when it has vertices on both sides (a new shape is centred on \
                its pivot) the copy comes as a separate shell and the notes say so. weld: true \
                on a mesh that crosses the plane is refused: give about as the coordinate of \
                the border where the halves meet, cut the mesh there and delete one side, or \
                pass weld: false",
            "proportional_radius": [proportional::MIN_RADIUS, proportional::MAX_RADIUS],
            "falloffs": variants::<mesh::FalloffName>(),
            "shading": variants::<mesh::ShadingName>(),
            "atlas_without_texture": mesh::PLAIN_ATLAS,
            "grown_texture_suffix": mesh::GROWN_SUFFIX,
            "texture_side_max": atlas::MAX_SIDE,
        },
        "separate_piece": {"place": variants::<mesh::PiecePlace>()},
        "create_curve": {
            "views": views,
            "plane_spaces": variants::<curve::PlaneSpace>(),
            "points_max": curves::MAX_POINTS,
            "segments": [1, curves::MAX_SEGMENTS],
            "segments_default": curve::DEFAULT_SEGMENTS,
            "mirror": variants::<curve::LineName>(),
            "shapes": variants::<curve::CurveShape>(),
            "plate": {
                "thickness": [0., curves::MAX_THICKNESS],
                "sides": variants::<curve::SideName>(),
                "rings": [1, curves::MAX_RINGS],
                "name": curve::PLATE_NAME,
            },
            "lathe": {
                "axes": variants::<curve::LineName>(),
                "sides": [curves::MIN_SIDES, curves::MAX_SIDES],
                "sides_default": curve::DEFAULT_SIDES,
                "name": curve::LATHE_NAME,
            },
        },
        "uv_edit": {
            "types": variants::<uv::UvEdit>(),
            "views": views,
            "mirror_axes": variants::<uv::UvAxis>(),
            "size_without_texture": mesh::PLAIN_ATLAS,
            "live_side_max": uv::LIVE_MAX_SIDE,
            "live_side_max_applies_to": ["auto", "unwrap", "separate_overlaps"],
            "carry_paint": "pixels the faces leave turn transparent, and later new faces may \
                land there (a note says so): false on a texture of one colour",
            "unwrap": {
                "angle_degrees": [0., unfold::MAX_UNFOLD_ANGLE],
                "angle_default": unfold::UNFOLD_ANGLE,
                "angle_zero": "only neighbours on one plane (bending under 1 degree) join",
                "density": "as auto: pixels per unit of the mesh, before its scale; without \
                    it the density of the faces left out, else one that fits, up to a tenth \
                    below the largest (a refusal of one too big gives the largest)",
                "joins": "a neighbour joins its island turned about the shared edge when it \
                    bends there by angle or less, runs that edge the other way (not mirrored), \
                    lies on no face of the island and closes no seam; every face stays flat at \
                    its real size; a folded face is an island of its own, laid as auto lays it",
                "order": "an island starts at its first face in mesh order; the least bend \
                    joins first, then the earlier face and edge; the island then stands as its \
                    largest face does under auto (sides on pixel rows): the same piece always \
                    gives the same UVs",
                "angle_advice": "36 joins anything turned with 10 or more sides and keeps 45° \
                    chamfers cut; 8 sides (the default Cylinder and lathe) need 45; curved two \
                    ways (balls, curved lathes): 20 gives compact patches, more gives one \
                    sprawling island at a lower density",
                "painted": "to keep the paint its size, pass the density the faces have now \
                    (oxy_studio uv texel_density): it may still shift half a pixel, and faces \
                    joined in one island share border pixels, where different colours bleed \
                    (cut there: seams, keep_seams); without it the islands are resized to fit \
                    and the paint is resampled; that density is the median of the faces, so a \
                    face at another density now (see each island's texel_density) is still \
                    resized and its paint resampled",
                "seams": "an edge select (mode edge, loop, ring, vertex_pairs, {from: N} of a \
                    command that left edges): those edges never join; seams between no two of \
                    the faces change nothing, and a note says so",
                "keep_seams": "true: the edges where the faces' UVs part now stay cut too (the \
                    seams oxy_studio uv lists); a note says when that leaves nothing to join",
                "notes": "the islands and the density used, as \"O desdobrar deu N ilhas, a D \
                    pixels por unidade da peça\" (decimal comma)",
            },
        },
        "texture": {
            "types": variants::<texture::TextureEdit>(),
            "create_side": [1, texture::MAX_NEW_SIDE],
            "create_fields": texture::CREATE_FIELDS,
            "create_name_default": "Pintura <side> · <piece> (<w>×<h> when not square)",
            "referenced_by": ["name (any case)", "file path", "ID"],
            "referenced_in": [
                "set_material.texture",
                "update_entity.patch.material.texture",
                "update_entity.patch.ui.texture",
                "paint.texture",
                "paint copy.source",
                "paint stroke.source.texture",
                "oxy_studio.texture"
            ],
            "resize_side": [1, resize::MAX_SIDE],
            "resize_modes": variants::<texture::ResizeMode>(),
            "anchors": variants::<texture::AnchorName>(),
            "palette_max": palette::MAX_COLORS,
        },
        "paint": {
            "types": variants::<paint::PaintStep>(),
            "steps_max": paint::MAX_STEPS,
            "points_max": paint::MAX_POINTS,
            "brush_radius": range(&paint::RADIUS),
            "brush_edges": "round, on a pixel: a whole radius leaves one-pixel tips on straight \
                strokes; a half one (2.5, 5.5) is clean",
            "brush_shapes": variants::<paint::ShapeName>(),
            "opacity": [0, 1],
            "softness": [0, 1],
            "spaces": variants::<paint::PointSpace>(),
            "fill_modes": variants::<paint::FillName>(),
            "tolerance": [0, u8::MAX],
            "colors": ["#RRGGBB", "#RRGGBBAA"],
            "whole_pixels": paint::WHOLE_PIXELS,
            "boxes": ["{min: [x, y], max: [x, y]}: two corner pixels, both included, any order \
                (within, copy.from; rect and ellipse take them as from and to)",
                "{face: N}: the smallest box holding every pixel face N shows (with entity)"],
            "outside_image": "a pixel or corner off the image is refused, and so is a copy \
                pasted past its edge",
            "within": "command field beside only_faces: only the box's pixels change (with \
                both, those of both); with entity or texture",
            "shape_outline": "outline?: N px inward (1 or more); none fills; thicker than half \
                the box fills",
            "gradient_colors": "colors: [at from, at to]; either may be transparent \
                (#RRGGBB00), which leaves what is there: a gradient never erases",
            "gradient_area": ["face: N", "select (faces)", "piece: true",
                "none: the whole image", "always inside within and only_faces"],
            "gradient_ends": "from and to (pixel centres), or neither: across the box of the \
                pixels it paints, in direction",
            "gradient_directions": variants::<paint::Direction>(),
            "gradient_bands": [2, painting::gradient::MAX_BANDS],
            "copy_flips": variants::<paint::FlipName>(),
            "copy_turns": [0, 3],
            "copy_order": "taken from source (default: the painted texture), cut (same texture \
                only), flip, turns clockwise, pasted with its top-left pixel at to",
            "copy_modes": variants::<paint::CopyMode>(),
            "stroke_source": "{at: [x, y], texture?}: the pixel the first point copies; the \
                others copy the pixel as far from at, the source as the stroke began; no color \
                nor erase; a transparent source pixel leaves what is there",
            "live_brush_pixels_max": paint::LIVE_MAX_WORK,
            "live_work": "brush stamps, plus the box of each rect and ellipse, the image for a \
                gradient and the box twice for a copy (three times with cut)",
        },
        "edit_keys": {
            "types": variants::<keys::KeyEdit>(),
            "keys": ["[{target, time}]", "{all: true}", "{column: t}", "{before: t}",
                "{after: t}", "{targets: [pieces]}"],
            "keys_listed_max": keys::MAX_LISTED,
            "time_match_seconds": keys::GIVEN,
            "speed": [keys::SPEEDS.0, keys::SPEEDS.1],
            "interpolations": variants::<KeyInterpolation>(),
            "mirror_axes": variants::<mesh::AxisName>(),
            "frames_per_second": animation::FRAMES_PER_SECOND,
            "duration_seconds": [animation::keys::MIN_DURATION, animation::keys::MAX_DURATION],
        },
        "oxy_studio": {
            "what": read::WHATS,
            "page_default": read::PAGE,
            "samples_max": read::MAX_SAMPLES,
            "times_max": read::MAX_TIMES,
            "top_default": read::TOP,
            "top_max": read::MAX_TOP,
            "overlaps_max": read::MAX_OVERLAPS,
            "folded_faces_listed_max": read::MAX_FOLDED_LISTED,
            "uv_seams": "seams_total always: the edges two faces read (every face without \
                select) share where their UVs part; seams: true lists them in place of the \
                islands or the corners, paged by offset and limit: seams [{edge, vertices, \
                faces}], total, next_offset?; their ids go back to unwrap seams as {mode: edge, \
                ids}",
            "palette_max": palette::MAX_COLORS,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_are_the_names_the_commands_take() {
        assert_eq!(
            variants::<mesh::FalloffName>(),
            ["smooth", "round", "sharp"]
        );
        assert_eq!(variants::<uv::UvAxis>(), ["u", "v"]);
        assert_eq!(
            variants::<texture::TextureEdit>(),
            ["create", "copy", "resize"]
        );
        let ops = variants::<crate::command::Command>();
        assert!(ops.contains(&"mesh_edit".to_owned()), "{ops:?}");
        // A type that is no enum has none.
        assert!(variants::<u32>().is_empty());
    }

    #[test]
    fn every_listed_name_is_accepted_by_its_command() {
        let studio = section();
        for (path, kind) in [
            ("/mesh_edit/falloffs", "falloff"),
            ("/texture/anchors", "anchor"),
            ("/paint/brush_shapes", "shape"),
        ] {
            for name in studio.pointer(path).unwrap().as_array().unwrap() {
                let parsed = match kind {
                    "falloff" => serde_json::from_value::<mesh::FalloffName>(name.clone()).is_ok(),
                    "anchor" => serde_json::from_value::<texture::AnchorName>(name.clone()).is_ok(),
                    _ => serde_json::from_value::<paint::ShapeName>(name.clone()).is_ok(),
                };
                assert!(parsed, "{path}: {name}");
            }
        }
        assert_eq!(studio["mesh_edit"]["bevel_segments"], json!([1, 16]));
        assert_eq!(studio["mesh_edit"]["bevel_straight_degrees"], json!(2.0));
        let crossing = studio["mesh_edit"]["bevel_crossing_degrees"]
            .as_f64()
            .unwrap();
        assert!((crossing - 5.739).abs() < 1e-3, "{crossing}");
        assert_eq!(studio["create_curve"]["views"].as_array().unwrap().len(), 6);
        assert_eq!(
            studio["create_curve"]["plane_spaces"],
            json!(["world", "parent"])
        );
        // Each field a texture create lists is one it takes, and no other is.
        let mut create = json!({"type": "create"});
        for field in studio["texture"]["create_fields"].as_array().unwrap() {
            let value = match field.as_str().unwrap() {
                "size" => json!([4, 4]),
                "color" => json!("#FFFFFF"),
                other => json!(other),
            };
            create[field.as_str().unwrap()] = value;
        }
        assert!(serde_json::from_value::<texture::TextureEdit>(create.clone()).is_ok());
        create["other"] = json!(1);
        assert!(serde_json::from_value::<texture::TextureEdit>(create).is_err());
        let reach = studio["mesh_edit"]["loop_cut_slide_reach"]
            .as_f64()
            .unwrap();
        assert!((reach - 0.95).abs() < 1e-6);
        assert_eq!(studio["texture"]["resize_side"], json!([1, 8192]));
        assert_eq!(
            studio["texture"]["referenced_by"],
            json!(["name (any case)", "file path", "ID"])
        );
        assert_eq!(studio["paint"]["brush_radius"], json!([0.5, 2048.0]));
        assert_eq!(studio["batch_commands_max"], json!(500));
        // The fields listed take whole pixels, a fraction refused; a stroke's points take one.
        // Each is a field of a step (`kind.field`, nested ones with more dots) or of the paint
        // command itself (`within.*`), so each is tried in a whole paint command.
        let brush = json!({"radius": 1});
        let command = |field: &str, at: Json| -> Json {
            let (kind, rest) = field.split_once('.').unwrap();
            let step = match kind {
                "line" | "within" => {
                    json!({"type": "line", "from": [0, 0], "to": [1, 1], "brush": brush})
                }
                "fill" => json!({"type": "fill", "at": [0, 0], "color": "#000000"}),
                "pixels" => json!({"type": "pixels", "at": [[0, 0]], "color": "#000000"}),
                "rect" | "ellipse" => {
                    json!({"type": kind, "from": [0, 0], "to": [1, 1], "color": "#000000"})
                }
                "gradient" => json!({"type": "gradient", "from": [0, 0], "to": [1, 1],
                    "colors": ["#000000", "#FFFFFF"]}),
                "copy" => json!({"type": "copy", "from": {"min": [0, 0], "max": [1, 1]},
                    "to": [2, 2]}),
                "stroke" => json!({"type": "stroke", "points": [[0.5, 1.25]], "brush": brush,
                    "source": {"at": [0, 0]}}),
                other => panic!("{other}"),
            };
            let mut command = json!({"op": "paint", "texture": "Pele",
                "within": {"min": [0, 0], "max": [1, 1]}, "steps": [step]});
            let pointer = match kind {
                "within" => format!("/within/{rest}"),
                "pixels" => "/steps/0/at/0".into(),
                _ => format!("/steps/0/{}", rest.replace('.', "/")),
            };
            *command.pointer_mut(&pointer).expect(field) = at;
            command
        };
        let listed = studio["paint"]["whole_pixels"].as_array().unwrap();
        assert_eq!(listed.len(), 16);
        for field in listed {
            let field = field.as_str().unwrap();
            let whole = command(field, json!([0, 1]));
            assert!(
                serde_json::from_value::<crate::command::Command>(whole).is_ok(),
                "{field}"
            );
            let error =
                serde_json::from_value::<crate::command::Command>(command(field, json!([0.5, 1])))
                    .unwrap_err()
                    .to_string();
            assert!(error.contains("expected u32"), "{field}: {error}");
        }
        let stroke = json!({"type": "stroke", "points": [[0.5, 1.25]], "brush": brush});
        assert!(serde_json::from_value::<paint::PaintStep>(stroke).is_ok());
        // The names the new steps list are the ones they take.
        assert_eq!(
            studio["paint"]["gradient_directions"],
            json!(["down", "up", "right", "left"])
        );
        assert_eq!(studio["paint"]["copy_flips"], json!(["h", "v"]));
        assert_eq!(studio["paint"]["copy_modes"], json!(["replace", "over"]));
        assert_eq!(studio["paint"]["gradient_bands"], json!([2, 256]));
        let types = studio["paint"]["types"].as_array().unwrap();
        for kind in ["rect", "ellipse", "gradient", "copy"] {
            assert!(types.contains(&json!(kind)), "{kind}");
        }
    }
}
