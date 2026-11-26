use super::*;
use crate::icons::Icon;
use oxy_core::{
    geometry::{atlas, bevel, cuts, dissolve, duplicate, inset, operations, solidify},
    painting::PaintImage,
};

/// Mesh operations in toolbar and menu order: icon, label, shortcut, description.
const TOPOLOGY: [(Icon, &str, &str, &str, Operation); 7] = [
    (
        Icon::Extrude,
        "Extrudir",
        "Shift+E",
        "prolonga a região, borda ou pontos selecionados; tamanho interno menor que 100% deixa uma moldura.",
        Operation::Extrude,
    ),
    (
        Icon::Inset,
        "Borda interna",
        "Shift+U",
        "cria uma moldura no plano original e seleciona a região interna.",
        Operation::Inset,
    ),
    (
        Icon::Bevel,
        "Arredondar",
        "Shift+B",
        "chanfra ou arredonda quinas convexas; arraste a largura e solte para aplicar.",
        Operation::Bevel,
    ),
    (
        Icon::Loop,
        "Corte em loop",
        "Shift+R",
        "divide uma faixa de quads a partir da aresta apontada.",
        Operation::Loop,
    ),
    (
        Icon::Knife,
        "Bisturi",
        "Shift+K",
        "trace entre bordas de faces visíveis; duplo clique ou Enter conclui.",
        Operation::Knife,
    ),
    (
        Icon::Create,
        "Criar face/aresta",
        "Shift+F",
        "une pontos ordenados ou fecha uma borda plana.",
        Operation::Create,
    ),
    (
        Icon::Flip,
        "Inverter",
        "Shift+N",
        "inverte o lado da face sem trocar seus pixels.",
        Operation::Flip,
    ),
];
impl Editor {
    pub(super) fn topology_menu(&mut self, ui: &mut egui::Ui) {
        let available = !self.mesh_operation_active();
        let active = !self.modeling.selection.ids.is_empty();
        for (_, label, shortcut, tip, op) in TOPOLOGY {
            let label = if op == Operation::Flip {
                "Inverter orientação"
            } else {
                label
            };
            let enabled = available
                && self.operation_available(op)
                && (active || matches!(op, Operation::Loop | Operation::Knife));
            if ui
                .add_enabled(enabled, egui::Button::new(label).shortcut_text(shortcut))
                .on_hover_text(tip)
                .on_disabled_hover_text(
                    "Escolha componentes no modo compatível; termine ou cancele o arrasto atual.",
                )
                .clicked()
            {
                self.begin_mesh_operation(op);
                ui.close();
            }
        }
    }
    /// Width the operation buttons of the current mode take with their names.
    pub(in crate::app) fn topology_width(&self, ui: &mut egui::Ui) -> f32 {
        let spacing = ui.spacing().item_spacing.x;
        if self.components_active() {
            TOPOLOGY
                .into_iter()
                .filter(|(.., op)| self.operation_available(*op))
                .map(|(_, label, ..)| crate::icons::width(ui, label, true) + spacing)
                .sum()
        } else {
            crate::icons::width(ui, "Encaixar vértices", true) + spacing
        }
    }
    /// Operations of the current selection mode, always in the same order. Names give way
    /// to icons when the row is narrow; every operation also stays in the Malha menu.
    pub(super) fn topology_toolbar(&mut self, ui: &mut egui::Ui) {
        use crate::icons::{Icon, button, width};
        let available = !self.mesh_operation_active();
        let spacing = ui.spacing().item_spacing.x;
        if self.components_active() {
            let tools: Vec<_> = TOPOLOGY
                .into_iter()
                .filter(|(.., op)| self.operation_available(*op))
                .collect();
            let named: f32 = tools
                .iter()
                .map(|(_, label, ..)| width(ui, label, true) + spacing)
                .sum();
            let icons_only = tools.len() as f32 * (width(ui, "", false) + spacing);
            let names = ui.available_width() >= named;
            if !names && ui.available_width() < icons_only {
                return;
            }
            for (icon, label, shortcut, tip, op) in tools {
                let enabled = available
                    && (!self.modeling.selection.ids.is_empty()
                        || matches!(op, Operation::Loop | Operation::Knife));
                let selected = self
                    .modeling
                    .preview
                    .as_ref()
                    .is_some_and(|p| p.operation == op);
                let tooltip = format!("{label} ({shortcut}): {tip}");
                let response = ui
                    .add_enabled_ui(enabled, |ui| {
                        button(ui, icon, label, &tooltip, selected, names)
                    })
                    .inner;
                if response
                    .on_disabled_hover_text(
                        "Selecione componentes compatíveis; termine ou cancele o arrasto atual.",
                    )
                    .clicked()
                {
                    self.begin_mesh_operation(op);
                }
            }
        } else {
            let names = ui.available_width() >= width(ui, "Encaixar vértices", true) + spacing;
            if (names || ui.available_width() >= width(ui, "", false))
                && ui.add_enabled_ui(available&&!self.selection.ids.is_empty(),|ui|button(ui,Icon::Snap,"Encaixar vértices","Encaixar vértices (Shift+V): selecione origem e destino para mover a peça ou escalar pelo eixo.",false,names)).inner.clicked() {
                self.begin_snap();
            }
        }
    }
    pub(super) fn operation_available(&self, op: Operation) -> bool {
        match op {
            Operation::Flip | Operation::Inset | Operation::SwapDiagonal => {
                self.modeling.selection.mode == Mode::Face
            }
            Operation::Bevel => matches!(self.modeling.selection.mode, Mode::Edge | Mode::Vertex),
            Operation::Loop => matches!(self.modeling.selection.mode, Mode::Edge | Mode::Face),
            _ => true,
        }
    }
    pub(super) fn update_topology_preview(&mut self) {
        let Some(mut preview) = self.modeling.preview.take() else {
            return;
        };
        let result = (|| {
            let output = match preview.operation {
                Operation::Loop => cuts::loop_cut(
                    &preview.source,
                    preview.cut_edge.ok_or("Aresta inicial ausente.")?,
                    preview.count,
                    preview.values[1],
                )
                .map(|c| {
                    preview.notes = c.notes;
                    c.output
                }),
                Operation::Knife => {
                    cuts::knife(&preview.source, &preview.path.segments).map(|c| c.output)
                }
                Operation::Bevel => bevel::apply_within(
                    &preview.source,
                    &preview.selection,
                    preview.values[0],
                    preview.count,
                    Some(bevel::PREVIEW_LIMIT),
                ),
                Operation::Extrude | Operation::Inset => {
                    let delta = preview.displacement(None);
                    if preview.selection.mode != Mode::Face {
                        operations::extrude(&preview.source, &preview.selection, delta, false)
                    } else if preview.per_face {
                        let directions = preview
                            .selection
                            .ids
                            .iter()
                            .map(|&id| (id, preview.displacement(Some(id))))
                            .collect();
                        inset::apply_directions(
                            &preview.source,
                            &preview.selection,
                            preview.inner_size,
                            &directions,
                            true,
                        )
                    } else {
                        inset::apply(
                            &preview.source,
                            &preview.selection,
                            preview.inner_size,
                            delta,
                            false,
                        )
                    }
                }
                Operation::Create => operations::create(&preview.source, &preview.selection),
                Operation::Flip => operations::flip(&preview.source, &preview.selection),
                Operation::Merge(_)
                | Operation::MergeDistance
                | Operation::Dissolve
                | Operation::DuplicateFaces
                | Operation::Mirror
                | Operation::Solidify => preview.reshape(),
                _ => unreachable!(),
            }?;
            let size = preview
                .texture
                .as_ref()
                .map_or([512, 512], |(_, size)| *size);
            let expansion = if preview.allow_expansion && preview.texture.is_some() {
                2
            } else {
                1
            };
            let mut allocation = atlas::allocate(&output.mesh, &output.new_faces, size, expansion);
            preview.needs_space = false;
            if allocation.is_err() && !output.new_faces.is_empty() {
                if preview.texture.is_none() {
                    allocation = atlas::allocate(&output.mesh, &output.new_faces, size, 2);
                } else {
                    preview.needs_space = true;
                }
            }
            let allocation = allocation?;
            let texture = if let Some((original, size)) = &preview.texture {
                if allocation.expansion == 2 {
                    if preview
                        .expanded_texture
                        .as_deref()
                        .is_none_or(|id| self.state.project.asset(id).is_none())
                    {
                        let source = self.state.images.get(original).ok_or(
                            "Textura não carregada; cancele e abra a pintura para recarregar.",
                        )?;
                        let image = expand_image(source)?;
                        let id = preview.expanded_texture.clone().unwrap_or_else(new_id);
                        let (name, path) = oxy_core::persistence::new_asset_file(
                            &self.state.project,
                            self.path.as_deref().and_then(std::path::Path::parent),
                            &id,
                            &format!(
                                "{} — atlas ampliado",
                                self.state
                                    .project
                                    .asset(original)
                                    .map_or("Pintura", |a| a.name.as_str())
                            ),
                            AssetKind::Texture,
                        );
                        self.state.project.assets.push(Asset {
                            id: id.clone(),
                            name,
                            path,
                            kind: AssetKind::Texture,
                            model: None,
                        });
                        self.state.images.insert(id.clone(), image);
                        self.refresh_texture(&id);
                        preview.expanded_texture = Some(id);
                    }
                    let _ = size;
                    preview.expanded_texture.clone()
                } else {
                    self.remove_preview_texture(&mut preview.expanded_texture.clone());
                    Some(original.clone())
                }
            } else {
                None
            };
            let entity = self
                .scene_mut()
                .entity_mut(&preview.entity)
                .ok_or("A peça deixou de existir.")?;
            entity.mesh = Some(allocation.mesh);
            entity.primitive = None;
            entity.primitive_parameters = None;
            entity.dimensions = [1.; 3];
            entity.material.texture = texture;
            self.modeling.selection = output.selection;
            Ok::<(), String>(())
        })();
        preview.error = result.err();
        // A card that waits for Aplicar may sit on its refusal while the person changes a
        // value: it shows the piece as it was, not the last preview that worked.
        if preview.error.is_some() && preview.waits_for_apply() {
            if let Some(entity) = self.scene_mut().entity_mut(&preview.entity) {
                entity.mesh = Some(preview.source.clone());
                entity.material.texture = preview.original.material.texture.clone();
            }
            self.modeling.selection = preview.selection.clone();
        }
        self.modeling.preview = Some(preview);
    }
    pub(super) fn remove_preview_texture(&mut self, id: &mut Option<Id>) {
        if let Some(id) = id.take() {
            self.state.project.assets.retain(|a| a.id != id);
            self.state.images.remove(&id);
            self.renderer.clear_texture_override(&id);
            self.play.game_ui.clear_texture_override(&id);
        }
    }
}
impl Preview {
    /// The weld, dissolve, copy, mirror and thickness operations on the source of the preview,
    /// with what stays selected after them. A weld leaves its count in `merged`.
    fn reshape(&mut self) -> Result<operations::Output, String> {
        self.merged = None;
        let (source, own) = (&self.source, &self.selection);
        let mut output = match self.operation {
            Operation::Merge(target) => {
                let total = own.vertices(source).len();
                let welded = merge::apply(source, own, target)?;
                self.merged = Some((total, welded.removed));
                welded.output
            }
            Operation::MergeDistance => {
                // Nothing selected is the whole piece, which the core takes as Object mode.
                let whole = own.ids.is_empty();
                let reach = Components {
                    mode: if whole { Mode::Object } else { own.mode },
                    ..own.clone()
                };
                let total = if whole {
                    source.data().vertices.len()
                } else {
                    own.vertices(source).len()
                };
                let welded = merge::by_distance(source, &reach, self.values[0])?;
                self.merged = Some((total, welded.removed));
                welded.output
            }
            Operation::Dissolve => dissolve::apply(source, own)?,
            Operation::DuplicateFaces => duplicate::apply(source, own)?,
            Operation::Mirror => {
                let pivot = self.original.transform.pivot[self.axis as usize];
                mirror_about(source, self.axis, self.weld, pivot)?
            }
            Operation::Solidify => solidify::apply(source, own, self.values[0])?,
            _ => unreachable!(),
        };
        output.selection = adopt(output.selection, own, &output.mesh);
        Ok(output)
    }
}

/// What stays selected after an operation: what the core chose when it is of the mode the
/// person is in, otherwise what is left of their own selection. Their mode never changes.
fn adopt(chosen: Components, own: &Components, mesh: &EditableMesh) -> Components {
    let mut selection = if chosen.mode == own.mode {
        chosen
    } else {
        own.clone()
    };
    selection.through = own.through;
    selection.sanitize(mesh);
    selection
}

/// The mirror of the core, which is across the plane through the local origin, across the plane
/// through `pivot` on that axis: the pivot is the point of the piece the person sees and moves.
fn mirror_about(
    mesh: &EditableMesh,
    axis: mirror::Axis,
    weld: bool,
    pivot: f32,
) -> Result<operations::Output, String> {
    if pivot == 0. {
        return mirror::apply(mesh, axis, weld);
    }
    let i = axis as usize;
    let mut shifted = mesh.data().clone();
    for vertex in &mut shifted.vertices {
        vertex.position[i] -= pivot;
    }
    let shifted = EditableMesh::new(shifted)?;
    let mut output = mirror::apply(&shifted, axis, weld)?;
    let mut data = output.mesh.data().clone();
    for vertex in &mut data.vertices {
        match (shifted.position(vertex.id), mesh.position(vertex.id)) {
            // A vertex the mirror left alone goes back to the very number it had.
            (Some(before), Some(original)) if before[i] == vertex.position[i] => {
                vertex.position[i] = original[i];
            }
            _ => vertex.position[i] += pivot,
        }
    }
    output.mesh = EditableMesh::new(data)?;
    Ok(output)
}

pub(super) fn expand_image(source: &PaintImage) -> Result<PaintImage, String> {
    if source.width > 4096 || source.height > 4096 {
        return Err("A ampliação excederia o limite de 8192 pixels.".into());
    }
    let mut image = PaintImage::new(source.width * 2, source.height * 2, [235, 231, 218, 255])?;
    let stride = source.width as usize * 4;
    for y in 0..source.height as usize {
        image.pixels[y * stride * 2..y * stride * 2 + stride]
            .copy_from_slice(&source.pixels[y * stride..y * stride + stride]);
        let last = source.pixel(source.width - 1, y as u32);
        image.set_pixel(source.width, y as u32, last);
    }
    for x in 0..=source.width {
        image.set_pixel(
            x,
            source.height,
            source.pixel(x.min(source.width - 1), source.height - 1),
        );
    }
    Ok(image)
}
#[test]
fn expanded_atlas_keeps_pixel_centers_and_clamped_edges() {
    let mut image = PaintImage::new(32, 32, [0, 0, 0, 255]).unwrap();
    for y in 0..32 {
        for x in 0..32 {
            image.set_pixel(x, y, [x as u8, y as u8, 100, 255]);
        }
    }
    let expanded = expand_image(&image).unwrap();
    for y in 0..=32 {
        for x in 0..=32 {
            let uv = [x as f32 / 32., y as f32 / 32.];
            assert_eq!(image.sample_uv(uv), expanded.sample_uv(uv.map(|v| v * 0.5)));
        }
    }
    assert_eq!(
        PaintImage::from_png(&expanded.to_png().unwrap()).unwrap(),
        expanded
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> EditableMesh {
        primitives::generate(Primitive::Cube, 8, Default::default()).unwrap()
    }
    fn selected(mode: Mode, ids: &[u32]) -> Components {
        Components {
            mode,
            ids: ids.to_vec(),
            through: false,
        }
    }
    fn faces(mesh: &EditableMesh) -> Vec<u32> {
        mesh.data().faces.iter().map(|f| f.id).collect()
    }
    /// Two cubes in the same place, as Duplicar faces leaves them.
    fn doubled() -> EditableMesh {
        let source = cube();
        duplicate::apply(&source, &selected(Mode::Face, &faces(&source)))
            .unwrap()
            .mesh
    }
    fn reshape(
        mesh: &EditableMesh,
        selection: Components,
        operation: Operation,
    ) -> (Preview, Result<operations::Output, String>) {
        let mut preview = Preview::sample(mesh.clone(), selection, operation);
        let output = preview.reshape();
        (preview, output)
    }

    #[test]
    fn a_weld_counts_its_vertices_and_leaves_the_person_in_their_mode() {
        let mesh = cube();
        let edge = &mesh.data().edges[0];
        let center = Operation::Merge(merge::Target::Center);
        // In Vertex mode the welded vertex is what stays selected.
        let (preview, output) = reshape(&mesh, selected(Mode::Vertex, &edge.vertices), center);
        let output = output.unwrap();
        assert_eq!(preview.merged, Some((2, 1)));
        assert_eq!(output.mesh.data().vertices.len(), 7);
        assert_eq!(
            output.selection,
            selected(Mode::Vertex, &[edge.vertices[0]])
        );
        // In Edge mode the edge is gone and the mode is still Edge.
        let (preview, output) = reshape(&mesh, selected(Mode::Edge, &[edge.id]), center);
        assert_eq!(preview.merged, Some((2, 1)));
        assert_eq!(output.unwrap().selection, selected(Mode::Edge, &[]));
        // A refusal of the core comes back as it is, with no count left from before.
        let (preview, output) = reshape(&mesh, selected(Mode::Vertex, &[]), center);
        assert!(output.is_err());
        assert_eq!(preview.merged, None);
    }

    #[test]
    fn by_distance_nothing_selected_is_the_whole_piece() {
        let mesh = doubled();
        let (preview, output) = reshape(&mesh, selected(Mode::Face, &[]), Operation::MergeDistance);
        let output = output.unwrap();
        assert_eq!(preview.merged, Some((16, 8)));
        assert_eq!(output.mesh.data().vertices.len(), 8);
        // The core answers in Object mode: the person stays where they were.
        assert_eq!(output.selection, selected(Mode::Face, &[]));
        // With a selection only its vertices are in reach, however far the distance goes.
        let source = cube();
        let edge = source.data().edges[0].id;
        let mut preview = Preview::sample(
            source.clone(),
            selected(Mode::Edge, &[edge]),
            Operation::MergeDistance,
        );
        preview.values[0] = 5.;
        let output = preview.reshape().unwrap();
        assert_eq!(preview.merged, Some((2, 1)));
        assert_eq!(output.mesh.data().vertices.len(), 7);
        assert_eq!(output.selection, selected(Mode::Edge, &[]));
        // On a plain cube no vertex is that close to another: the card says so and waits.
        let (mut preview, output) =
            reshape(&cube(), selected(Mode::Edge, &[]), Operation::MergeDistance);
        assert!(output.is_ok());
        assert_eq!(preview.merged, Some((8, 0)));
        preview.started = true;
        assert!(preview.blocked().unwrap().contains("Aumente a distância"));
        preview.merged = Some((8, 2));
        assert_eq!(preview.blocked(), None);
        preview.error = Some("Recusada.".into());
        assert_eq!(preview.blocked().as_deref(), Some("Recusada."));
    }

    #[test]
    fn dissolve_and_duplicate_answer_in_the_mode_they_were_asked_in() {
        let source = cube();
        let cut = cuts::loop_cut(&source, source.data().edges[0].id, 1, 0.)
            .unwrap()
            .output
            .mesh;
        let old: std::collections::HashSet<u32> =
            source.data().vertices.iter().map(|v| v.id).collect();
        let around: Vec<u32> = cut
            .data()
            .edges
            .iter()
            .filter(|e| e.vertices.iter().all(|v| !old.contains(v)))
            .map(|e| e.id)
            .collect();
        assert_eq!(around.len(), 4);
        // The whole cut dissolved leaves the cube it was made on.
        let (_, output) = reshape(&cut, selected(Mode::Edge, &around), Operation::Dissolve);
        let output = output.unwrap();
        assert_eq!(output.mesh.data().faces.len(), 6);
        assert_eq!(output.mesh.data().vertices.len(), 8);
        assert_eq!(output.selection, selected(Mode::Edge, &[]));

        let face = faces(&source)[2];
        let (_, output) = reshape(
            &source,
            selected(Mode::Face, &[face]),
            Operation::DuplicateFaces,
        );
        let output = output.unwrap();
        assert_eq!(output.mesh.data().faces.len(), 7);
        // The copy is what is selected, ready to be moved away.
        assert_eq!(output.selection.mode, Mode::Face);
        assert_eq!(output.selection.ids.len(), 1);
        assert!(!faces(&source).contains(&output.selection.ids[0]));
        assert!(output.new_faces.is_empty());
    }

    #[test]
    fn the_mirror_plane_goes_through_the_pivot() {
        let mesh = cube();
        let position = |mesh: &EditableMesh, id: u32| mesh.position(id).unwrap();
        // The pivot at the origin is the mirror of the core.
        let plain = mirror_about(&mesh, mirror::Axis::X, false, 0.).unwrap();
        assert_eq!(plain.mesh.data().vertices.len(), 16);
        // Away from the piece the copy lands on the other side of the pivot.
        let away = mirror_about(&mesh, mirror::Axis::X, false, 2.).unwrap();
        for vertex in &away.mesh.data().vertices {
            let x = vertex.position[0];
            match mesh.position(vertex.id) {
                // The piece itself does not move by a rounding.
                Some(original) => assert_eq!(Vec3::from(vertex.position), original),
                None => assert!((3.5..=4.5).contains(&x), "{x}"),
            }
        }
        // On the +X side of the cube the weld makes one closed box, twice as long.
        let welded = mirror_about(&mesh, mirror::Axis::X, true, 0.5).unwrap();
        let data = welded.mesh.data();
        assert_eq!((data.vertices.len(), data.faces.len()), (12, 10));
        for vertex in &mesh.data().vertices {
            assert_eq!(
                position(&welded.mesh, vertex.id),
                position(&mesh, vertex.id)
            );
        }
        let (min, max) = welded.mesh.prepared().bounds.unwrap();
        assert_eq!((min.x, max.x), (-0.5, 1.5));
        assert_eq!((min.y, max.y, min.z, max.z), (-0.5, 0.5, -0.5, 0.5));
        // A plane lying on the mirror has no other side to go to; off the pivot it has.
        let plane = primitives::generate(Primitive::Plane, 8, Default::default()).unwrap();
        let refused = mirror_about(&plane, mirror::Axis::Y, true, 0.)
            .err()
            .unwrap();
        assert!(refused.contains("solda"), "{refused}");
        let lifted = mirror_about(&plane, mirror::Axis::Y, true, 0.25).unwrap();
        assert_eq!(lifted.mesh.data().faces.len(), plane.data().faces.len() * 2);
        assert_eq!(lifted.mesh.prepared().bounds.unwrap().1.y, 0.5);
    }

    #[test]
    fn mirror_and_thickness_work_on_the_whole_piece_from_object_mode() {
        let mesh = cube();
        let mut preview =
            Preview::sample(mesh.clone(), selected(Mode::Object, &[]), Operation::Mirror);
        preview.weld = false;
        preview.axis = mirror::Axis::Z;
        preview.original.transform.pivot = [0., 0., -2.];
        let output = preview.reshape().unwrap();
        assert_eq!(output.mesh.data().faces.len(), 12);
        assert_eq!(output.mesh.prepared().bounds.unwrap().0.z, -4.5);
        // The core selects the copy as faces; in Object mode nothing changes hands.
        assert_eq!(output.selection, selected(Mode::Object, &[]));
        // In Face mode the copy is what comes back selected.
        let mut preview =
            Preview::sample(mesh.clone(), selected(Mode::Face, &[]), Operation::Mirror);
        preview.weld = false;
        let output = preview.reshape().unwrap();
        assert_eq!(output.selection.mode, Mode::Face);
        assert_eq!(output.selection.ids.len(), 6);
        assert!(
            output
                .selection
                .ids
                .iter()
                .all(|id| !faces(&mesh).contains(id))
        );

        let plane = primitives::generate(Primitive::Plane, 8, Default::default()).unwrap();
        let count = plane.data().faces.len();
        let (preview, output) = reshape(&plane, selected(Mode::Object, &[]), Operation::Solidify);
        assert_eq!(preview.values[0], 0.05);
        let output = output.unwrap();
        assert!(output.mesh.data().faces.len() > count * 2);
        assert_eq!(output.selection, selected(Mode::Object, &[]));
        // The copy and the walls ask for space in the atlas.
        assert!(!output.new_faces.is_empty());
        // A closed piece has no border to wall, and no room inside: the core says so in the card.
        let (_, output) = reshape(
            &mesh,
            selected(Mode::Face, &faces(&mesh)[..1]),
            Operation::Solidify,
        );
        assert!(output.err().unwrap().contains("bordas abertas"));
    }
}
