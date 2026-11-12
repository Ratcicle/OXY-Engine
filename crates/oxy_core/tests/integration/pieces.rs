//! Separar em nova peça and Unir peças, on the document: where each face is, which way it faces
//! and what it shows, before and after, and every refusal.
use glam::{Mat3, Vec2, Vec3};
use oxy_core::{
    animation::{Clip, Track},
    character::CameraRig,
    document::*,
    edit_history::CommandHistory,
    geometry::{
        EditableMesh, Shading, atlas,
        primitives::{self, Parameters},
    },
    painting::{PaintImage, tinted},
    pieces::{self, BLANK, PLAIN_SIDE},
    texture_cache::TextureCache,
};

struct World {
    project: Project,
    images: TextureCache,
    scene: Id,
}
impl World {
    fn new() -> Self {
        let mut project = Project::new("Peças");
        project.scenes[0].kind = SceneKind::ThreeD;
        let scene = project.scenes[0].id.clone();
        Self {
            project,
            images: TextureCache::default(),
            scene,
        }
    }
    fn scene(&self) -> &Scene {
        self.project.scene(&self.scene).unwrap()
    }
    fn entity(&self, id: &str) -> &Entity {
        self.scene().entity(id).unwrap()
    }
    fn entity_mut(&mut self, id: &str) -> &mut Entity {
        self.project
            .scene_mut(&self.scene)
            .unwrap()
            .entity_mut(id)
            .unwrap()
    }
    fn add(&mut self, entity: Entity) -> Id {
        let id = entity.id.clone();
        self.project.scenes[0].entities.push(entity);
        id
    }
    /// A piece that is already an editable mesh.
    fn mesh(&mut self, name: &str, kind: Primitive) -> Id {
        let mut entity = shape(name, kind);
        primitives::convert(&mut entity).unwrap();
        self.add(entity)
    }
    /// An image where no two pixels are alike, registered in the project.
    fn texture(&mut self, name: &str, size: [u32; 2], seed: u8) -> Id {
        let mut image = PaintImage::new(size[0], size[1], [0, 0, 0, 255]).unwrap();
        for y in 0..size[1] {
            for x in 0..size[0] {
                image.set_pixel(x, y, [(x * 3 + 1) as u8, (y * 5 + 2) as u8, seed, 255]);
            }
        }
        self.image(name, image)
    }
    fn image(&mut self, name: &str, image: PaintImage) -> Id {
        let id = new_id();
        self.project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            path: format!("assets/{id}.png"),
            kind: AssetKind::Texture,
            model: None,
        });
        self.images.insert(id.clone(), image);
        id
    }
    fn paint(&mut self, piece: &str, texture: &Id) {
        self.entity_mut(piece).material.texture = Some(texture.clone());
    }
    fn separate(&mut self, piece: &str, faces: &[u32]) -> Result<pieces::Separated, String> {
        self.separate_at(piece, faces, pieces::Place::Beside)
    }
    fn separate_at(
        &mut self,
        piece: &str,
        faces: &[u32],
        place: pieces::Place,
    ) -> Result<pieces::Separated, String> {
        pieces::separate(
            &mut self.project,
            &mut self.images,
            None,
            &self.scene,
            piece,
            faces,
            place,
        )
    }
    fn join(&mut self, ids: &[&Id]) -> Result<pieces::Joined, String> {
        let ids: Vec<Id> = ids.iter().map(|id| (*id).clone()).collect();
        pieces::join(&mut self.project, &mut self.images, None, &self.scene, &ids)
    }
    /// A refusal changes nothing, in the project or in the images.
    fn refused(&mut self, ids: &[&Id]) -> String {
        let (project, images) = (self.project.clone(), self.images.clone());
        let error = self.join(ids).unwrap_err();
        assert_eq!(self.project, project, "{error}");
        assert!(self.images == images, "{error}");
        error
    }
    /// What the piece shows: for each corner of each face, drawn a little towards the middle
    /// of the face, where it is in the world, which way the face looks there and the colour.
    fn shows(&self, piece: &str) -> Vec<Sample> {
        let entity = self.entity(piece);
        let mut solid = entity.clone();
        primitives::convert(&mut solid).unwrap();
        let mesh = solid.mesh.unwrap();
        let world = self.scene().world_matrix(piece).unwrap();
        let normals = Mat3::from_mat4(world).inverse().transpose();
        let image = entity
            .material
            .texture
            .as_ref()
            .map(|id| self.images.get(id).unwrap());
        let mut samples = Vec::new();
        for (index, face) in mesh.data().faces.iter().enumerate() {
            let count = face.corners.len() as f32;
            let positions: Vec<Vec3> = face
                .corners
                .iter()
                .map(|c| mesh.position(c.vertex).unwrap())
                .collect();
            let middle = positions.iter().sum::<Vec3>() / count;
            let uv_middle = face.corners.iter().map(|c| Vec2::from(c.uv)).sum::<Vec2>() / count;
            let normal = (normals * mesh.prepared().face_normals[index]).normalize();
            for (corner, position) in face.corners.iter().zip(&positions) {
                let light = (normals * mesh.corner_normal(index, corner)).normalize();
                let uv = Vec2::from(corner.uv).lerp(uv_middle, 0.35);
                let pixel = image.map_or([255; 4], |image| image.sample_uv(uv.to_array()));
                samples.push(Sample {
                    position: world.transform_point3(position.lerp(middle, 0.35)),
                    normal,
                    light,
                    color: tinted(pixel, entity.material.color),
                });
            }
        }
        samples
    }
    fn shows_all(&self, ids: &[&Id]) -> Vec<Sample> {
        ids.iter().flat_map(|id| self.shows(id)).collect()
    }
}
#[derive(Clone, Debug)]
struct Sample {
    position: Vec3,
    normal: Vec3,
    /// The normal the light uses at that corner.
    light: Vec3,
    color: [u8; 4],
}
/// Every sample of `before` is in `after`, in the same place, looking the same way and showing
/// the same colour, and nothing else is.
fn assert_same_look(before: &[Sample], after: &[Sample]) {
    assert_eq!(before.len(), after.len());
    let mut left: Vec<&Sample> = after.iter().collect();
    for sample in before {
        let found = left.iter().position(|other| {
            other.position.distance(sample.position) < 2e-4
                && other.normal.dot(sample.normal) > 0.9999
                && other.color == sample.color
        });
        match found {
            Some(index) => {
                left.swap_remove(index);
            }
            None => {
                let nearest = after
                    .iter()
                    .min_by(|a, b| {
                        a.position
                            .distance(sample.position)
                            .total_cmp(&b.position.distance(sample.position))
                    })
                    .unwrap();
                panic!("sem par para {sample:?}; o mais perto é {nearest:?}");
            }
        }
    }
}
/// The same images with the same pixels. Whether each still waits to be saved is the
/// history's to say: back at the step the project was saved in, nothing waits.
fn assert_same_images(a: &TextureCache, b: &TextureCache) {
    let ids = |cache: &TextureCache| {
        let mut ids: Vec<Id> = cache.keys().cloned().collect();
        ids.sort();
        ids
    };
    assert_eq!(ids(a), ids(b));
    for id in ids(a) {
        assert_eq!(a.get(&id), b.get(&id));
    }
}
fn shape(name: &str, kind: Primitive) -> Entity {
    let parameters = Parameters::for_primitive(kind);
    let mut entity = Entity::new(name, Some(kind));
    entity.segments = primitives::default_segments(kind);
    entity.dimensions = primitives::default_dimensions(kind, parameters);
    entity.primitive_parameters = Some(parameters);
    entity.material.color = [1.; 4];
    entity
}
fn face_ids(mesh: &EditableMesh) -> Vec<u32> {
    mesh.data().faces.iter().map(|f| f.id).collect()
}
fn mesh_of(world: &World, id: &str) -> EditableMesh {
    world.entity(id).mesh.clone().unwrap()
}

#[test]
fn separar_moves_the_faces_to_a_new_piece_beside_the_original() {
    let mut world = World::new();
    let mut group = Entity::new("Grupo", None);
    group.transform.position = [3., 1., -2.];
    group.transform.rotation = [0.3, 0.9, -0.2];
    group.transform.scale = [2., 2., 2.];
    let group = world.add(group);
    let cube = world.mesh("Caixa", Primitive::Cube);
    world.mesh("Depois", Primitive::Cube);
    {
        let e = world.entity_mut(&cube);
        e.parent = Some(group.clone());
        e.transform.position = [0.5, 0., 1.];
        e.transform.rotation = [0., 0.4, 0.];
        e.transform.scale = [1., 1.5, 0.75];
        e.transform.pivot = [0.5, -0.5, 0.];
        e.material.nearest = false;
        e.layer = 3;
    }
    let texture = world.texture("Pintura", [48, 32], 9);
    world.paint(&cube, &texture);
    let source = mesh_of(&world, &cube);
    let chosen = [face_ids(&source)[0], face_ids(&source)[1]];
    let before = world.shows(&cube);
    let original = world.entity(&cube).clone();
    let start = (world.project.clone(), world.images.clone());

    let mut history = CommandHistory::new();
    history.begin("Separar em nova peça", &world.project, &world.images);
    let made = world.separate(&cube, &chosen).unwrap();
    history.commit(&world.project, &mut world.images).unwrap();

    // The new piece comes right after the original, under the same parent, in the same place.
    let names: Vec<&str> = world
        .scene()
        .entities
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(names, ["Grupo", "Caixa", "Caixa (parte)", "Depois"]);
    let new = world.entity(&made.piece).clone();
    assert_eq!(new.parent, Some(group.clone()));
    assert_eq!(new.transform, original.transform);
    assert_eq!((new.visible, new.layer), (true, 3));
    assert!(!new.material.nearest);
    assert_eq!(new.material.color, original.material.color);
    assert!(new.scripts.is_empty() && new.clips.is_empty() && new.attributes.is_empty());
    // The faces chose a side, with the ids they had; the edge between both is in both.
    let (rest, taken) = (mesh_of(&world, &cube), mesh_of(&world, &made.piece));
    assert_eq!(face_ids(&taken), chosen);
    assert_eq!(rest.data().faces.len(), 4);
    assert!(face_ids(&rest).iter().all(|id| !chosen.contains(id)));
    for mesh in [&rest, &taken] {
        let used: std::collections::HashSet<u32> = mesh
            .data()
            .faces
            .iter()
            .flat_map(|f| f.corners.iter().map(|c| c.vertex))
            .collect();
        assert_eq!(used.len(), mesh.data().vertices.len());
        for vertex in &mesh.data().vertices {
            assert_eq!(
                Vec3::from(vertex.position),
                source.position(vertex.id).unwrap()
            );
        }
        for face in &mesh.data().faces {
            assert_eq!(face, source.face(face.id).unwrap());
        }
        assert_eq!(mesh.data().next_id, source.data().next_id);
    }
    assert_eq!(
        (taken.data().vertices.len(), taken.data().edges.len()),
        (6, 7)
    );
    assert_eq!(
        (rest.data().vertices.len(), rest.data().edges.len()),
        (8, 11)
    );
    // Together they show exactly what the piece showed, face by face.
    assert_same_look(&before, &world.shows_all(&[&cube, &made.piece]));
    // The new piece paints on a copy of its own; the original's image is untouched.
    let copy = made.texture.clone().unwrap();
    assert_eq!(new.material.texture, Some(copy.clone()));
    assert_ne!(copy, texture);
    assert_eq!(world.entity(&cube).material.texture, Some(texture.clone()));
    assert_eq!(world.images.get(&copy), world.images.get(&texture));
    assert_eq!(world.images.get(&texture), start.1.get(&texture));
    let asset = world.project.asset(&copy).unwrap();
    assert_eq!(
        (asset.name.as_str(), asset.kind),
        ("Pintura (cópia)", AssetKind::Texture)
    );
    validate_project(&world.project).unwrap();
    let bytes = serde_json::to_vec(&world.project).unwrap();
    assert_eq!(oxy_core::migration::read(&bytes).unwrap(), world.project);

    // One step back restores the piece, the scene and the images; one forward redoes it.
    let done = (world.project.clone(), world.images.clone());
    history.undo(&mut world.project, &mut world.images).unwrap();
    assert_eq!(world.project, start.0);
    assert_same_images(&world.images, &start.1);
    assert!(!history.can_undo());
    history.redo(&mut world.project, &mut world.images).unwrap();
    assert_eq!(world.project, done.0);
    assert_same_images(&world.images, &done.1);
}

#[test]
fn separar_converts_a_shape_and_leaves_a_shared_image_shared() {
    let mut world = World::new();
    let torus = world.add(shape("Anel", Primitive::Torus));
    let twin = world.add(shape("Outro anel", Primitive::Torus));
    let texture = world.texture("Listras", [64, 64], 4);
    world.paint(&torus, &texture);
    world.paint(&twin, &texture);
    let unit = primitives::for_entity(world.entity(&torus)).unwrap();
    let half: Vec<u32> = face_ids(&unit).into_iter().take(64).collect();
    let before = world.shows(&torus);
    let made = world.separate(&torus, &half).unwrap();
    // The shape became a mesh on the way, as the first edit of any shape does.
    let rest = world.entity(&torus);
    assert!(rest.primitive.is_none() && rest.primitive_parameters.is_none());
    assert_eq!(rest.dimensions, [1.; 3]);
    assert_eq!(mesh_of(&world, &torus).data().faces.len(), 64);
    assert_eq!(mesh_of(&world, &made.piece).data().faces.len(), 64);
    assert_same_look(&before, &world.shows_all(&[&torus, &made.piece]));
    // Three pieces now share the image two shared: no copy was made.
    assert_eq!(made.texture, None);
    assert_eq!(
        world.entity(&made.piece).material.texture,
        Some(texture.clone())
    );
    assert_eq!(world.project.assets.len(), 1);
    // The smooth light of the ring stays on both halves.
    assert_eq!(mesh_of(&world, &made.piece).data().shading, Shading::Smooth);
    validate_project(&world.project).unwrap();

    // Inside the original, as the root of a model open on its own asks: the new piece is its
    // child, with no transform of its own, and still exactly where the faces were.
    let mut world = World::new();
    let root = world.mesh("Modelo", Primitive::Cube);
    {
        let e = world.entity_mut(&root);
        e.transform.position = [1., 2., 3.];
        e.transform.rotation = [0.4, 0.2, -0.6];
        e.transform.scale = [2., 0.5, -1.5];
        e.transform.pivot = [0.25, -0.5, 0.5];
    }
    let arm = world.mesh("Braço", Primitive::Cube);
    world.entity_mut(&arm).parent = Some(root.clone());
    let before = world.shows(&root);
    let top = face_ids(&mesh_of(&world, &root))[4];
    let made = world
        .separate_at(&root, &[top], pieces::Place::Inside)
        .unwrap();
    let new = world.entity(&made.piece);
    assert_eq!(new.parent, Some(root.clone()));
    assert_eq!(new.transform, Transform::default());
    let names: Vec<&str> = world
        .scene()
        .entities
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(names, ["Modelo", "Modelo (parte)", "Braço"]);
    assert_same_look(&before, &world.shows_all(&[&root, &made.piece]));
    validate_project(&world.project).unwrap();
    // And it joins back into the root, child into parent.
    world.join(&[&root, &made.piece]).unwrap();
    assert_same_look(&before, &world.shows(&root));
    assert_eq!(world.entity(&arm).parent, Some(root));
}

#[test]
fn separar_refuses_what_would_leave_nothing_or_take_nothing() {
    let mut world = World::new();
    let cube = world.mesh("Caixa", Primitive::Cube);
    let group = world.add(Entity::new("Grupo", None));
    let all = face_ids(&mesh_of(&world, &cube));
    let start = world.project.clone();
    let whole = world.separate(&cube, &all).unwrap_err();
    assert!(
        whole.contains("peça inteira") && whole.contains("Duplicar"),
        "{whole}"
    );
    let none = world.separate(&cube, &[]).unwrap_err();
    assert!(none.contains("Selecione as faces"), "{none}");
    let missing = world.separate(&cube, &[all[0], 9999]).unwrap_err();
    assert!(missing.contains("face ausente"), "{missing}");
    let no_mesh = world.separate(&group, &[1]).unwrap_err();
    assert!(no_mesh.contains("Grupo é um grupo"), "{no_mesh}");
    assert!(world.separate("nenhuma", &[1]).is_err());
    assert_eq!(world.project, start);
    // A face named twice is still one face.
    let made = world.separate(&cube, &[all[0], all[0]]).unwrap();
    assert_eq!(mesh_of(&world, &made.piece).data().faces.len(), 1);
    assert_eq!(mesh_of(&world, &cube).data().faces.len(), 5);
}

#[test]
fn unir_keeps_every_piece_where_it_is_whatever_its_transform() {
    let mut world = World::new();
    let mut group = Entity::new("Grupo", None);
    group.transform.position = [1., 2., 3.];
    group.transform.rotation = [0.2, -0.7, 0.4];
    group.transform.scale = [1.5, 1.5, 1.5];
    let group = world.add(group);
    let mut other = Entity::new("Outro grupo", None);
    other.transform.position = [-4., 0., 1.];
    other.transform.rotation = [1.1, 0.3, 0.];
    let other = world.add(other);
    let base = world.mesh("Base", Primitive::Cube);
    {
        let e = world.entity_mut(&base);
        e.parent = Some(group.clone());
        e.transform.position = [0.5, 0.25, 0.];
        e.transform.rotation = [0., 0.5, 0.1];
        e.transform.scale = [1., 2., 1.];
        e.transform.pivot = [0.5, 0.5, -0.5];
    }
    // Stretched and turned, under another parent.
    let stretched = world.mesh("Esticada", Primitive::Cylinder);
    {
        let e = world.entity_mut(&stretched);
        e.parent = Some(other.clone());
        e.transform.position = [0., 1., 0.];
        e.transform.rotation = [0.6, 0., -0.3];
        e.transform.scale = [0.5, 3., 1.25];
        e.transform.pivot = [0., -0.5, 0.];
    }
    // Mirrored: a scale with one negative axis turns the piece inside out.
    let mirrored = world.mesh("Espelhada", Primitive::Pyramid);
    {
        let e = world.entity_mut(&mirrored);
        e.transform.position = [2., 0., -1.];
        e.transform.rotation = [0., 1.2, 0.];
        e.transform.scale = [-1., 1., 2.];
    }
    // A shape still parametric, with dimensions of its own.
    let mut ring = shape("Anel", Primitive::Torus);
    ring.dimensions = [2., 0.5, 2.];
    ring.transform.position = [0., 3., 0.];
    ring.transform.scale = [1., -1., 1.];
    let ring = world.add(ring);
    let all = [&base, &stretched, &mirrored, &ring];
    let before = world.shows_all(&all);
    let counts: usize = all
        .iter()
        .map(|id| {
            let mut e = world.entity(id).clone();
            primitives::convert(&mut e).unwrap();
            e.mesh.unwrap().data().faces.len()
        })
        .sum();
    let kept = world.entity(&base).clone();
    let start = (world.project.clone(), world.images.clone());

    let mut history = CommandHistory::new();
    history.begin("Unir peças", &world.project, &world.images);
    let joined = world.join(&all).unwrap();
    history.commit(&world.project, &mut world.images).unwrap();

    assert_eq!(joined.piece, base);
    assert_eq!((joined.texture.clone(), joined.notes.len()), (None, 0));
    // The others left the scene; the first is where and what it was, with all the faces.
    let names: Vec<&str> = world
        .scene()
        .entities
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(names, ["Grupo", "Outro grupo", "Base"]);
    let now = world.entity(&base);
    assert_eq!((&now.name, &now.parent), (&kept.name, &kept.parent));
    assert_eq!(now.transform, kept.transform);
    assert_eq!(now.material, kept.material);
    let mesh = mesh_of(&world, &base);
    assert_eq!(mesh.data().faces.len(), counts);
    // Each face is where it was in the world and looks the same way: the mirrored pieces had
    // their faces turned around, so they still face outwards.
    assert_same_look(&before, &world.shows(&base));
    // The first piece's own components did not move by a rounding.
    let own = kept.mesh.as_ref().unwrap();
    for vertex in &own.data().vertices {
        assert_eq!(
            mesh.position(vertex.id).unwrap(),
            Vec3::from(vertex.position)
        );
    }
    for face in &own.data().faces {
        assert_eq!(mesh.face(face.id).unwrap(), face);
    }
    // The ring was smooth and the base is flat: its corners carry the light it had.
    let after = world.shows(&base);
    for sample in before.iter().skip(before.len() - 16 * 8 * 4) {
        let twin = after
            .iter()
            .find(|other| other.position.distance(sample.position) < 2e-4)
            .unwrap();
        assert!(twin.light.dot(sample.light) > 0.999, "{sample:?} {twin:?}");
    }
    validate_project(&world.project).unwrap();
    let bytes = serde_json::to_vec(&world.project).unwrap();
    assert_eq!(oxy_core::migration::read(&bytes).unwrap(), world.project);

    let done = world.project.clone();
    history.undo(&mut world.project, &mut world.images).unwrap();
    assert_eq!(world.project, start.0);
    assert_same_images(&world.images, &start.1);
    history.redo(&mut world.project, &mut world.images).unwrap();
    assert_eq!(world.project, done);
}

#[test]
fn unir_puts_the_paintings_on_one_image_that_shows_each_face_as_before() {
    let mut world = World::new();
    let base = world.mesh("Base", Primitive::Cube);
    let side = world.mesh("Lado", Primitive::Cube);
    let plain = world.mesh("Lisa", Primitive::Cylinder);
    let round = world.add(shape("Bola", Primitive::Icosphere));
    world.entity_mut(&side).transform.position = [2., 0., 0.];
    world.entity_mut(&plain).transform.position = [4., 0., 0.];
    world.entity_mut(&round).transform.position = [6., 0., 0.];
    let first = world.texture("Pintura da base", [32, 32], 1);
    let second = world.texture("Pintura do lado", [64, 16], 2);
    let third = world.texture("Pintura da bola", [48, 48], 3);
    world.paint(&base, &first);
    world.paint(&side, &second);
    world.paint(&round, &third);
    world.entity_mut(&side).material.nearest = false;
    let all = [&base, &side, &plain, &round];
    let before = world.shows_all(&all);
    let start = (world.project.clone(), world.images.clone());

    let mut history = CommandHistory::new();
    history.begin("Unir peças", &world.project, &world.images);
    let joined = world.join(&all).unwrap();
    history.commit(&world.project, &mut world.images).unwrap();

    // One new image for the four; the three of before are still in the project, untouched.
    let sheet = joined.texture.clone().unwrap();
    let material = &world.entity(&base).material;
    assert_eq!(material.texture, Some(sheet.clone()));
    assert_eq!(material.color, [1.; 4]);
    assert!(material.nearest);
    let asset = world.project.asset(&sheet).unwrap();
    assert_eq!(asset.name, "Pintura unida · Base");
    for id in [&first, &second, &third] {
        assert!(world.project.asset(id).is_some());
        assert_eq!(world.images.get(id), start.1.get(id));
    }
    assert_same_look(&before, &world.shows(&base));
    // The first piece's image is at the corner, pixel by pixel, with its border repeated once.
    let image = world.images.get(&sheet).unwrap().clone();
    let original = world.images.get(&first).unwrap();
    assert!(image.width >= 32 && image.height >= 32);
    assert!(image.width <= 256 && image.height <= 256);
    for y in 0..32 {
        for x in 0..32 {
            assert_eq!(image.pixel(x, y), original.pixel(x, y));
        }
        assert_eq!(image.pixel(32, y), original.pixel(31, y));
    }
    // A corner of the image of before reads its own colour here, not the neighbour's.
    for uv in [[1., 1.], [1., 0.3], [0.7, 1.]] {
        let place = [
            uv[0] * 32. / image.width as f32,
            uv[1] * 32. / image.height as f32,
        ];
        assert_eq!(image.sample_uv(place), original.sample_uv(uv));
    }
    // The piece without an image got a white square of its own, to be painted later.
    let white = image
        .pixels
        .chunks_exact(4)
        .filter(|p| *p == [255; 4])
        .count();
    assert!(white >= (PLAIN_SIDE.min(64) * PLAIN_SIDE.min(64)) as usize);
    // The person is told about the new image and about the filter that changed.
    assert_eq!(joined.notes.len(), 2);
    assert!(
        joined.notes[0].contains("Pintura unida · Base") && joined.notes[0].contains("Biblioteca"),
        "{:?}",
        joined.notes
    );
    assert!(
        joined.notes[1].contains("Lado usava o filtro suave")
            && joined.notes[1].contains("Base, pixelado"),
        "{:?}",
        joined.notes
    );
    validate_project(&world.project).unwrap();

    let done = (world.project.clone(), world.images.clone());
    history.undo(&mut world.project, &mut world.images).unwrap();
    assert_eq!(world.project, start.0);
    assert_same_images(&world.images, &start.1);
    assert!(world.project.asset(&sheet).is_none() && world.images.get(&sheet).is_none());
    history.redo(&mut world.project, &mut world.images).unwrap();
    assert_eq!(world.project, done.0);
    assert_same_images(&world.images, &done.1);
    assert_eq!(world.images.get(&sheet), Some(&image));
}

#[test]
fn unir_paints_in_the_colours_of_pieces_that_differ() {
    // Without images: one colour needs none; two need one, with a square for each.
    let mut world = World::new();
    let a = world.mesh("A", Primitive::Cube);
    let b = world.mesh("B", Primitive::Cube);
    let c = world.mesh("C", Primitive::Cube);
    world.entity_mut(&b).transform.position = [2., 0., 0.];
    world.entity_mut(&c).transform.position = [4., 0., 0.];
    for id in [&a, &b, &c] {
        world.entity_mut(id).material.color = [0.2, 0.6, 0.9, 1.];
    }
    let before = world.shows_all(&[&a, &b]);
    let joined = world.join(&[&a, &b]).unwrap();
    assert_eq!((joined.texture, joined.notes.len()), (None, 0));
    assert!(world.project.assets.is_empty());
    assert_eq!(world.entity(&a).material.color, [0.2, 0.6, 0.9, 1.]);
    assert_same_look(&before, &world.shows(&a));

    world.entity_mut(&c).material.color = [0.9, 0.3, 0.1, 0.5];
    let before = world.shows_all(&[&a, &c]);
    let joined = world.join(&[&a, &c]).unwrap();
    let sheet = joined.texture.unwrap();
    assert_eq!(world.entity(&a).material.color, [1.; 4]);
    assert_same_look(&before, &world.shows(&a));
    let image = world.images.get(&sheet).unwrap();
    assert_eq!(
        (image.width, image.height),
        (PLAIN_SIDE, PLAIN_SIDE * 2 + atlas::SHEET_GUTTER)
    );
    assert_eq!(image.pixel(10, 10), tinted([255; 4], [0.2, 0.6, 0.9, 1.]));
    assert_eq!(
        image.pixel(10, PLAIN_SIDE + 12),
        tinted([255; 4], [0.9, 0.3, 0.1, 0.5])
    );
    // Between the two squares each one's border is repeated once.
    assert_eq!(image.pixel(10, PLAIN_SIDE), image.pixel(10, 10));
    assert_eq!(
        image.pixel(10, PLAIN_SIDE + 1),
        image.pixel(10, PLAIN_SIDE + 12)
    );

    // With images: each colour is painted into its own image's place.
    let mut world = World::new();
    let a = world.mesh("A", Primitive::Cube);
    let b = world.mesh("B", Primitive::Cube);
    world.entity_mut(&b).transform.position = [2., 0., 0.];
    let first = world.texture("Um", [32, 32], 7);
    let second = world.texture("Dois", [32, 32], 8);
    world.paint(&a, &first);
    world.paint(&b, &second);
    world.entity_mut(&a).material.color = [1., 0.5, 0.25, 1.];
    world.entity_mut(&b).material.color = [0.5, 1., 1., 0.75];
    let before = world.shows_all(&[&a, &b]);
    let joined = world.join(&[&a, &b]).unwrap();
    assert_eq!(world.entity(&a).material.color, [1.; 4]);
    assert_same_look(&before, &world.shows(&a));
    let image = world.images.get(&joined.texture.unwrap()).unwrap();
    let original = world.images.get(&first).unwrap();
    assert_eq!(
        image.pixel(5, 9),
        tinted(original.pixel(5, 9), [1., 0.5, 0.25, 1.])
    );
}

#[test]
fn pieces_that_already_share_a_painting_keep_it_and_the_way_back_is_exact() {
    // Separar and then Unir: the two halves show parts of equal images that do not cross, so
    // they go back onto the image the piece had, with no new one.
    let mut world = World::new();
    let cube = world.mesh("Caixa", Primitive::Cube);
    let texture = world.texture("Pintura", [48, 32], 5);
    world.paint(&cube, &texture);
    let source = mesh_of(&world, &cube);
    let before = world.shows(&cube);
    let chosen = [face_ids(&source)[2], face_ids(&source)[4]];
    let made = world.separate(&cube, &chosen).unwrap();
    assert_eq!(world.project.assets.len(), 2);
    let joined = world.join(&[&cube, &made.piece]).unwrap();
    assert_eq!((joined.texture, joined.notes.len()), (None, 0));
    let whole = world.entity(&cube);
    assert_eq!(whole.material.texture, Some(texture.clone()));
    assert_eq!(world.project.assets.len(), 2);
    assert_eq!(world.scene().entities.len(), 1);
    let mesh = mesh_of(&world, &cube);
    assert_eq!(mesh.data().faces.len(), 6);
    assert_same_look(&before, &world.shows(&cube));
    // The image's place did not change: every corner has the UV it had.
    let mut uvs: Vec<[i32; 2]> = mesh
        .data()
        .faces
        .iter()
        .flat_map(|f| f.corners.iter().map(|c| c.uv.map(|v| (v * 1e5) as i32)))
        .collect();
    let mut original: Vec<[i32; 2]> = source
        .data()
        .faces
        .iter()
        .flat_map(|f| f.corners.iter().map(|c| c.uv.map(|v| (v * 1e5) as i32)))
        .collect();
    uvs.sort_unstable();
    original.sort_unstable();
    assert_eq!(uvs, original);

    // Painted after the separation, the copy is another painting: both go to a new image.
    let again: Vec<u32> = face_ids(&mesh).into_iter().skip(4).collect();
    let made = world.separate(&cube, &again).unwrap();
    let copy = made.texture.clone().unwrap();
    world
        .images
        .get_mut(&copy)
        .unwrap()
        .set_pixel(3, 3, [1, 2, 3, 255]);
    let before = world.shows_all(&[&cube, &made.piece]);
    let joined = world.join(&[&cube, &made.piece]).unwrap();
    let image = world.images.get(&joined.texture.unwrap()).unwrap();
    assert_eq!((image.width, image.height), (48, 66));
    assert_same_look(&before, &world.shows(&cube));

    // Two pieces on one image, as Duplicar leaves them, stay on it.
    let mut world = World::new();
    let a = world.mesh("A", Primitive::Cube);
    let b = world.mesh("B", Primitive::Cube);
    world.entity_mut(&b).transform.position = [0.5, 0., 0.];
    let texture = world.texture("Dividida", [32, 32], 6);
    world.paint(&a, &texture);
    world.paint(&b, &texture);
    let before = world.shows_all(&[&a, &b]);
    let joined = world.join(&[&a, &b]).unwrap();
    assert_eq!(joined.texture, None);
    assert_eq!(world.entity(&a).material.texture, Some(texture));
    assert_same_look(&before, &world.shows(&a));

    // Two pieces with equal images of their own, showing the same part of them, were painted
    // apart and stay apart: each keeps a place of its own.
    let mut world = World::new();
    let a = world.mesh("A", Primitive::Cube);
    let b = world.mesh("B", Primitive::Cube);
    world.entity_mut(&b).transform.position = [2., 0., 0.];
    let first = world.image("Um", PaintImage::new(32, 32, BLANK).unwrap());
    let second = world.image("Dois", PaintImage::new(32, 32, BLANK).unwrap());
    world.paint(&a, &first);
    world.paint(&b, &second);
    let joined = world.join(&[&a, &b]).unwrap();
    let image = world.images.get(&joined.texture.unwrap()).unwrap();
    assert_eq!((image.width, image.height), (32, 66));
    let mesh = mesh_of(&world, &a);
    let cover = atlas::footprint(&mesh, [32, 66]);
    let shown = |rows: std::ops::Range<usize>| {
        rows.flat_map(|y| (0..32).map(move |x| y * 32 + x))
            .filter(|i| cover[*i])
            .count()
    };
    assert_eq!(
        (shown(0..32), shown(32..34), shown(34..66)),
        (1024, 0, 1024)
    );
}

#[test]
fn unir_refuses_what_a_mesh_cannot_carry_and_says_what_to_do() {
    let mut world = World::new();
    let base = world.mesh("Base", Primitive::Cube);
    let arm = world.mesh("Braço", Primitive::Cube);
    world.entity_mut(&arm).transform.position = [2., 0., 0.];
    let group = world.add(Entity::new("Grupo", None));
    let hand = world.mesh("Mão", Primitive::Cube);
    world.entity_mut(&hand).parent = Some(arm.clone());

    // Too few, or not pieces.
    let few = world.refused(&[&base]);
    assert!(few.contains("duas ou mais peças"), "{few}");
    assert!(world.refused(&[&base, &base]).contains("duas ou mais"));
    let no_mesh = world.refused(&[&base, &group]);
    assert!(
        no_mesh.contains("Grupo não tem malha própria") && no_mesh.contains("Tire-o da seleção"),
        "{no_mesh}"
    );
    // A child that would lose its parent; selected too, it goes in as well.
    let child = world.refused(&[&base, &arm]);
    assert!(
        child.contains("Braço tem a peça filha Mão") && child.contains("Mova Mão"),
        "{child}"
    );
    let parent = world.refused(&[&hand, &arm]);
    assert!(
        parent.contains("Braço é o pai de Mão") && parent.contains("Selecione Braço primeiro"),
        "{parent}"
    );
    let before = world.shows_all(&[&base, &arm, &hand]);
    world.join(&[&base, &arm, &hand]).unwrap();
    assert_same_look(&before, &world.shows(&base));

    // Each thing the piece that leaves has, by its name.
    type Give = fn(&mut Entity);
    let cases: [(&str, Give); 10] = [
        ("scripts anexados", |e| {
            e.scripts
                .push(oxy_core::script::ScriptRef::new("porta.luau"))
        }),
        ("nós de lógica", |e| {
            e.graph
                .nodes
                .push(oxy_core::graph::Node::new("event.start", [0., 0.]))
        }),
        ("animações", |e| e.clips.push(Clip::new("Abrir"))),
        ("atributos", |e| {
            e.attributes.insert("Vida".into(), Value::Number(3.));
        }),
        ("Colisor 3D", |e| e.physics3d = Some(Default::default())),
        ("Colisor 2D", |e| e.collider = Some(Default::default())),
        ("Movimento 2D", |e| e.controller = Some(Default::default())),
        ("Controle da câmera", |e| {
            e.camera_rig = Some(CameraRig::default())
        }),
        ("Câmera", |e| e.camera = Some(Default::default())),
        ("elemento de interface", |e| e.ui = Some(Default::default())),
    ];
    for (what, give) in cases {
        let piece = world.mesh("Peça", Primitive::Cube);
        give(world.entity_mut(&piece));
        let error = world.refused(&[&base, &piece]);
        assert!(
            error.contains(&format!("Peça tem {what}"))
                && error.contains("a malha de Base não leva junto")
                && error.contains("selecione Peça primeiro"),
            "{what}: {error}"
        );
        // The same piece first is the one that stays, with what it has.
        let kept = world.entity(&piece).clone();
        let other = world.mesh("Outra", Primitive::Cube);
        world.join(&[&piece, &other]).unwrap();
        let now = world.entity(&piece);
        assert_eq!(
            (&now.scripts, &now.clips, &now.attributes),
            (&kept.scripts, &kept.clips, &kept.attributes),
            "{what}"
        );
        assert_eq!(
            (&now.physics3d, &now.camera),
            (&kept.physics3d, &kept.camera)
        );
        world.project.scenes[0].remove_subtree(&piece);
    }
    // Several at once are told together.
    let piece = world.mesh("Peça", Primitive::Cube);
    {
        let e = world.entity_mut(&piece);
        e.clips.push(Clip::new("Girar"));
        e.attributes.insert("Vida".into(), Value::Number(3.));
        e.physics3d = Some(Default::default());
    }
    let error = world.refused(&[&base, &piece]);
    assert!(
        error.contains("Peça tem animações, atributos e Colisor 3D"),
        "{error}"
    );
    world.project.scenes[0].remove_subtree(&piece);

    // Hidden, or on another layer.
    let piece = world.mesh("Peça", Primitive::Cube);
    world.entity_mut(&piece).visible = false;
    let hidden = world.refused(&[&base, &piece]);
    assert!(
        hidden.contains("Peça está oculta e Base não") && hidden.contains("Mostre Peça"),
        "{hidden}"
    );
    let hidden = world.refused(&[&piece, &base]);
    assert!(hidden.contains("Peça está oculta e Base não"), "{hidden}");
    world.entity_mut(&piece).visible = true;
    world.entity_mut(&piece).layer = 2;
    let layer = world.refused(&[&base, &piece]);
    assert!(
        layer.contains("Peça está na camada 2 e Base na camada 0"),
        "{layer}"
    );
    world.entity_mut(&piece).layer = 0;

    // Whoever points at the piece that leaves, by name and with the way out.
    let mut owner = Entity::new("Dono", None);
    let mut clip = Clip::new("Acenar");
    clip.tracks.push(Track {
        target: piece.clone(),
        keyframes: vec![],
    });
    owner.clips.push(clip);
    let owner = world.add(owner);
    let moved = world.refused(&[&base, &piece]);
    assert!(
        moved.contains("a animação Acenar de Dono move Peça")
            && moved.contains("apague a trilha de Peça"),
        "{moved}"
    );
    world.entity_mut(&owner).clips.clear();
    world
        .entity_mut(&owner)
        .attributes
        .insert("Alvo".into(), Value::Object(Some(piece.clone())));
    let pointed = world.refused(&[&base, &piece]);
    assert!(
        pointed.contains("o atributo Alvo de Dono aponta para Peça"),
        "{pointed}"
    );
    world.entity_mut(&owner).attributes.clear();
    world.entity_mut(&owner).camera_rig = Some(CameraRig {
        hidden: vec![piece.clone()],
        ..Default::default()
    });
    let rig = world.refused(&[&base, &piece]);
    assert!(
        rig.contains("o Controle da câmera de Dono usa Peça"),
        "{rig}"
    );
    world.entity_mut(&owner).camera_rig = None;
    world.entity_mut(&owner).ui = Some(UiElement {
        binding_object: Some(piece.clone()),
        ..Default::default()
    });
    let bound = world.refused(&[&base, &piece]);
    assert!(
        bound.contains("o elemento de interface Dono mostra um atributo de Peça"),
        "{bound}"
    );
    world.entity_mut(&owner).ui = None;
    let mut node = oxy_core::graph::Node::new("action.destroy", [0., 0.]);
    node.params
        .insert("target".into(), Value::Object(Some(piece.clone())));
    world.entity_mut(&owner).graph.nodes.push(node);
    let logic = world.refused(&[&base, &piece]);
    assert!(
        logic.contains("um nó da lógica de Dono aponta para Peça"),
        "{logic}"
    );
    world.entity_mut(&owner).graph.nodes.clear();
    // With nothing left pointing at it, it goes in.
    world.join(&[&base, &piece]).unwrap();

    // A painting that repeats outside its image has no place on a shared one.
    let tiled = world.mesh("Ladrilho", Primitive::Cube);
    let texture = world.texture("Azulejo", [16, 16], 1);
    world.paint(&tiled, &texture);
    {
        let mut data = mesh_of(&world, &tiled).data().clone();
        data.faces[0].corners[0].uv = [2.5, 0.5];
        world.entity_mut(&tiled).mesh = Some(EditableMesh::new(data).unwrap());
    }
    let repeated = world.refused(&[&base, &tiled]);
    assert!(
        repeated.contains("A pintura de Ladrilho repete a textura fora da imagem")
            && repeated.contains("Remova a textura"),
        "{repeated}"
    );
    // Without the image the same UVs are no trouble: one colour shows the same anywhere.
    world.entity_mut(&tiled).material.texture = None;
    world.join(&[&base, &tiled]).unwrap();

    // A transform that cannot be inverted has no way back to the first piece's space.
    let flat = world.mesh("Chata", Primitive::Cube);
    world.entity_mut(&flat).transform.scale = [1e-5, 1e-5, 1.];
    let squashed = world.refused(&[&flat, &base]);
    assert!(
        squashed.contains("A transformação de Chata não pode ser invertida"),
        "{squashed}"
    );
    validate_project(&world.project).ok();
}

#[test]
fn images_go_side_by_side_on_a_sheet_within_the_limit_of_a_texture() {
    // The first stays at the corner; the sheet is no larger than the rows need.
    let sheet = atlas::sheet(&[[512, 512], [256, 256]]).unwrap();
    assert_eq!(sheet.size, [512, 770]);
    assert_eq!(sheet.places, [[0, 0], [0, 514]]);
    let sheet = atlas::sheet(&[[256, 256], [256, 256]]).unwrap();
    assert_eq!((sheet.size, sheet.places[1]), ([256, 514], [0, 258]));
    // Small ones go side by side in the room a large one leaves.
    let sheet = atlas::sheet(&[[512, 64], [64, 64], [64, 64], [64, 64]]).unwrap();
    assert_eq!(sheet.size, [512, 130]);
    assert_eq!(sheet.places, [[0, 0], [0, 66], [66, 66], [132, 66]]);
    let sizes = [[512, 512], [256, 256], [256, 256], [256, 256], [64, 300]];
    let sheet = atlas::sheet(&sizes).unwrap();
    assert_eq!(sheet.places[0], [0, 0]);
    assert!(sheet.size[0] <= 1024 && sheet.size[1] <= 1100, "{sheet:?}");
    // None touches another, the gutter between them included.
    for (i, (a, size_a)) in sheet.places.iter().zip(sizes).enumerate() {
        assert!(a[0] + size_a[0] <= sheet.size[0] && a[1] + size_a[1] <= sheet.size[1]);
        for (b, size_b) in sheet.places.iter().zip(sizes).skip(i + 1) {
            let apart = a[0] + size_a[0] + atlas::SHEET_GUTTER <= b[0]
                || b[0] + size_b[0] + atlas::SHEET_GUTTER <= a[0]
                || a[1] + size_a[1] + atlas::SHEET_GUTTER <= b[1]
                || b[1] + size_b[1] + atlas::SHEET_GUTTER <= a[1];
            assert!(apart, "{a:?} {size_a:?} {b:?} {size_b:?}");
        }
    }
    assert_eq!(atlas::sheet(&[[40, 24]]).unwrap().size, [40, 24]);
    // Past the largest texture the editor makes, it is refused with what to do.
    let side = atlas::MAX_SIDE;
    let error = atlas::sheet(&[[side, side], [side, side]]).unwrap_err();
    assert!(
        error.contains("8192 pixels") && error.contains("menos peças"),
        "{error}"
    );
    assert!(atlas::sheet(&[[side * 2, 8]]).is_err());
    assert!(atlas::sheet(&[]).is_err());
    assert!(atlas::sheet(&[[0, 8]]).is_err());
    // An image is copied whole, tinted or not, with its border repeated one pixel out.
    let mut source = PaintImage::new(4, 2, [0, 0, 0, 255]).unwrap();
    for x in 0..4 {
        source.set_pixel(x, 0, [200, 100, 50 + x as u8, 255]);
        source.set_pixel(x, 1, [100, 200, 60 + x as u8, 128]);
    }
    let mut canvas = PaintImage::new(16, 8, BLANK).unwrap();
    canvas.place(&source, [6, 3], [1.; 4]).unwrap();
    for y in 0..2 {
        for x in 0..4 {
            assert_eq!(canvas.pixel(6 + x, 3 + y), source.pixel(x, y));
        }
        assert_eq!(canvas.pixel(5, 3 + y), source.pixel(0, y));
        assert_eq!(canvas.pixel(10, 3 + y), source.pixel(3, y));
    }
    assert_eq!(canvas.pixel(7, 2), source.pixel(1, 0));
    assert_eq!(canvas.pixel(7, 5), source.pixel(1, 1));
    assert_eq!(canvas.pixel(4, 3), BLANK);
    assert_eq!(canvas.pixel(7, 6), BLANK);
    let mut tinted_canvas = PaintImage::new(16, 8, BLANK).unwrap();
    tinted_canvas
        .place(&source, [0, 0], [0.5, 1., 0., 0.5])
        .unwrap();
    assert_eq!(tinted_canvas.pixel(0, 0), [100, 100, 0, 128]);
    assert_eq!(tinted_canvas.pixel(2, 1), [50, 200, 0, 64]);
    assert!(canvas.place(&source, [14, 0], [1.; 4]).is_err());
}
