use crate::{conversion::files, old_formats::format_copies};
use oxy_core::{character::CharacterConfig, document::*, migration, persistence};

#[test]
fn legacy_load_never_writes_and_save_keeps_exact_backup_and_ids() {
    let root = std::env::temp_dir().join(format!("oxy-migration-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join(persistence::PROJECT_FILE);
    let mut original = Project::new("Antigo");
    original.schema_version = 1;
    original.scenes[0]
        .entities
        .push(Entity::new("Peça", Some(Primitive::Cube)));
    let bytes = serde_json::to_vec_pretty(&original).unwrap();
    std::fs::write(&file, &bytes).unwrap();
    let converted = persistence::load_project_lazy(&file).unwrap();
    assert_eq!(converted.schema_version, SCHEMA_VERSION);
    assert_eq!(converted.id, original.id);
    assert_eq!(converted.scenes, original.scenes);
    assert_eq!(converted.input_bindings, original.input_bindings);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    persistence::save_project(&file, &converted).unwrap();
    let kept = format_copies(&root);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let name = kept[0].file_name().unwrap().to_string_lossy();
    assert!(name.starts_with("formato-1-2"), "{name}");
    let copy = kept[0].join(persistence::PROJECT_FILE);
    assert_eq!(std::fs::read(copy).unwrap(), bytes);
    assert_eq!(persistence::load_project_lazy(&file).unwrap(), converted);
    persistence::save_project(&file, &converted).unwrap();
    assert_eq!(format_copies(&root), kept);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn future_and_unknown_geometry_cannot_be_silently_ignored() {
    let mut json = serde_json::to_value(Project::new("Seguro")).unwrap();
    json["schema_version"] = 999.into();
    assert!(migration::read(&serde_json::to_vec(&json).unwrap()).is_err());
    json["schema_version"] = SCHEMA_VERSION.into();
    let mut entity = serde_json::to_value(Entity::new("Novo", None)).unwrap();
    entity["unknown_geometry"] = true.into();
    json["scenes"][0]["entities"] = serde_json::json!([entity]);
    assert!(migration::read(&serde_json::to_vec(&json).unwrap()).is_err());
}

#[test]
fn errors_are_typed_and_keep_their_messages() {
    let future = format!(r#"{{"schema_version": {}}}"#, SCHEMA_VERSION + 1);
    let error = migration::read(future.as_bytes()).unwrap_err();
    assert!(matches!(
        error,
        migration::MigrationError::UnsupportedVersion { found } if found == u64::from(SCHEMA_VERSION) + 1
    ));
    assert_eq!(
        error.to_string(),
        format!(
            "O projeto foi salvo por uma OXY mais nova (formato {}); esta OXY Engine lê até o \
             formato {SCHEMA_VERSION}. Atualize a OXY Engine para abri-lo. O arquivo foi \
             preservado.",
            SCHEMA_VERSION + 1
        )
    );
    // No OXY ever wrote the version 0: nothing newer to update to.
    assert_eq!(
        migration::read(br#"{"schema_version": 0}"#)
            .unwrap_err()
            .to_string(),
        format!(
            "Versão de projeto 0 incompatível; esta OXY Engine lê 1 a {SCHEMA_VERSION}. O \
             arquivo foi preservado."
        )
    );
    assert!(matches!(
        migration::read(br#"{"name": "sem versao"}"#),
        Err(migration::MigrationError::MissingVersion)
    ));
    let root = std::env::temp_dir();
    let error = persistence::resolve_asset_path(&root, "../fora.png").unwrap_err();
    assert!(matches!(
        error,
        persistence::PersistenceError::InvalidAssetPath(_)
    ));
    assert_eq!(error.to_string(), "Caminho de asset inválido: ../fora.png");
    let missing = root.join(format!("oxy-ausente-{}", new_id()));
    assert!(matches!(
        persistence::load_project(&missing),
        Err(persistence::PersistenceError::Open { .. })
    ));
    // Callers that still report text keep using `?` into String.
    let text: Result<(), String> = (|| Ok(persistence::load_project(&missing).map(drop)?))();
    assert!(text.unwrap_err().starts_with("Não foi possível abrir"));
}

/// A block with an attribute, in a scene and in a model, and a 3D character whose movement body
/// schema 4 already holds.
fn course() -> Project {
    let mut project = Project::new("Pista");
    let scene = project.scenes[0].id.clone();
    let mut block = Entity::new("Bloco", Some(Primitive::Cube));
    block.attributes.insert("Dano".into(), Value::Number(3.));
    let id = block.id.clone();
    project.scenes[0].entities.push(block);
    project.save_model(&scene, &id, "Bloco salvo").unwrap();
    let mut course = Scene::new("Pista", SceneKind::ThreeD);
    let mut runner = Entity::new("Corredor", None);
    runner.character3d = Some(CharacterConfig::default());
    course.entities.push(runner);
    project.scenes.push(course);
    validate_project(&project).unwrap();
    project
}

/// The file an OXY of `format`, 4 to 6, saves for `project`: each object with an empty `graph`.
fn saved_in(format: u32, project: &Project) -> Vec<u8> {
    let mut json = serde_json::to_value(project).unwrap();
    json["schema_version"] = format.into();
    for (holders, field) in [("scenes", "entities"), ("assets", "model")] {
        for holder in json[holders].as_array_mut().unwrap() {
            for entity in holder[field].as_array_mut().unwrap() {
                entity["graph"] = serde_json::json!({"nodes": [], "edges": []});
            }
        }
    }
    serde_json::to_vec_pretty(&json).unwrap()
}

#[test]
fn a_file_of_formats_4_to_6_is_kept_on_load_and_its_first_save_writes_7_with_a_copy() {
    assert_eq!(SCHEMA_VERSION, 7);
    let project = course();
    let current = serde_json::to_vec_pretty(&project).unwrap();
    assert!(!std::str::from_utf8(&current).unwrap().contains("\"graph\""));
    for format in 4..=6 {
        let root = std::env::temp_dir().join(format!("oxy-migration-{format}-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join(persistence::PROJECT_FILE);
        let bytes = saved_in(format, &project);
        std::fs::write(&file, &bytes).unwrap();
        // The movement body those formats already hold is not converted again.
        let (loaded, from) = persistence::load_project_lazy_report(&file).unwrap();
        assert_eq!((&loaded, from), (&project, Some(format)));
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        persistence::save_project(&file, &loaded).unwrap();
        let kept = format_copies(&root);
        assert_eq!(kept.len(), 1, "{kept:?}");
        let name = kept[0].file_name().unwrap().to_string_lossy();
        assert!(name.starts_with(&format!("formato-{format}-2")), "{name}");
        assert_eq!(
            files(&kept[0]),
            [(persistence::PROJECT_FILE.to_owned(), bytes)].into()
        );
        assert_eq!(std::fs::read(&file).unwrap(), current);
        assert_eq!(
            persistence::load_project_lazy_report(&file).unwrap(),
            (project.clone(), None)
        );
        // A second save makes no other copy.
        persistence::save_project(&file, &loaded).unwrap();
        assert_eq!(format_copies(&root), kept);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn documents_of_the_current_format_round_trip_unchanged() {
    let project = course();
    let bytes = serde_json::to_vec_pretty(&project).unwrap();
    let (read, from) = migration::read_report(&bytes).unwrap();
    assert_eq!((&read, from), (&project, None));
    assert_eq!(serde_json::to_vec_pretty(&read).unwrap(), bytes);
    let root = std::env::temp_dir().join(format!("oxy-migration-7-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join(persistence::PROJECT_FILE);
    std::fs::write(&file, &bytes).unwrap();
    persistence::save_project(&file, &persistence::load_project(&file).unwrap()).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    // The graph of the older formats is no field of this one.
    let mut json = serde_json::to_value(&project).unwrap();
    json["scenes"][0]["entities"][0]["graph"] = serde_json::json!({"nodes": [], "edges": []});
    let error = migration::read(&serde_json::to_vec(&json).unwrap()).unwrap_err();
    assert!(error.to_string().contains("o campo `graph`"), "{error}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_name_of_the_current_format_this_version_does_not_know_points_to_a_newer_oxy() {
    // What a newer OXY of the same format could save: a field, and a value of a list.
    let base = serde_json::to_value(course()).unwrap();
    let mut with_field = base.clone();
    with_field["scenes"][0]["entities"][0]["terreno"] = serde_json::json!({"malha": 1});
    let mut with_value = base.clone();
    with_value["scenes"][0]["entities"][0]["primitive"] = "Toro".into();
    let mut at_top = base.clone();
    at_top["mundo"] = true.into();
    for (json, name) in [
        (&with_field, "o campo `terreno`"),
        (&with_value, "o valor `Toro`"),
        (&at_top, "o campo `mundo`"),
    ] {
        let bytes = serde_json::to_vec_pretty(json).unwrap();
        let error = migration::read(&bytes).unwrap_err();
        assert!(
            matches!(error, migration::MigrationError::UnknownName(_)),
            "{error}"
        );
        let text = error.to_string();
        assert!(
            text.starts_with(&format!("O projeto tem {name}, que esta OXY Engine (")),
            "{text}"
        );
        assert!(
            text.contains("uma OXY mais nova pode ter salvo o projeto")
                && text.ends_with("O arquivo foi preservado."),
            "{text}"
        );
        // Neither serde's words nor the list of every name it knows.
        assert!(
            !text.contains("unknown") && !text.contains("expected") && !text.contains("`id`"),
            "{text}"
        );
        // Opening says the same and leaves the file as it is.
        let root = std::env::temp_dir().join(format!("oxy-migration-nova-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join(persistence::PROJECT_FILE);
        std::fs::write(&file, &bytes).unwrap();
        for opened in [
            persistence::load_project(&file).map(drop),
            persistence::open_project(&file).map(drop),
        ] {
            assert_eq!(opened.unwrap_err().to_string(), text);
        }
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
    // An older format with a name of its own time unknown is not a newer OXY's.
    let mut old = with_field.clone();
    old["schema_version"] = 5.into();
    let text = migration::read(&serde_json::to_vec(&old).unwrap())
        .unwrap_err()
        .to_string();
    assert_eq!(
        text,
        "Documento OXY inválido: o campo `terreno` não é do formato dele"
    );
    // Other content that cannot be used is said in Portuguese too.
    let mut broken = base.clone();
    broken.as_object_mut().unwrap().remove("name");
    let text = migration::read(&serde_json::to_vec(&broken).unwrap())
        .unwrap_err()
        .to_string();
    assert_eq!(text, "Documento OXY inválido: falta o campo `name`");
    let mut wrong = base;
    wrong["scenes"] = "nenhuma".into();
    let text = migration::read(&serde_json::to_vec(&wrong).unwrap())
        .unwrap_err()
        .to_string();
    assert!(
        text.starts_with("Documento OXY inválido: tipo errado: recebeu "),
        "{text}"
    );
}

#[test]
fn documents_newer_than_7_are_refused_and_never_overwritten() {
    let mut json = serde_json::to_value(course()).unwrap();
    json["schema_version"] = 8.into();
    let bytes = serde_json::to_vec_pretty(&json).unwrap();
    let error = migration::read(&bytes).unwrap_err();
    assert!(matches!(
        error,
        migration::MigrationError::UnsupportedVersion { found: 8 }
    ));
    assert_eq!(
        error.to_string(),
        "O projeto foi salvo por uma OXY mais nova (formato 8); esta OXY Engine lê até o formato \
         7. Atualize a OXY Engine para abri-lo. O arquivo foi preservado."
    );
    let root = std::env::temp_dir().join(format!("oxy-migration-8-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join(persistence::PROJECT_FILE);
    std::fs::write(&file, &bytes).unwrap();
    assert!(persistence::load_project(&file).is_err());
    assert!(matches!(
        persistence::save_project(&file, &course()),
        Err(persistence::PersistenceError::Migration(
            migration::MigrationError::PreviousNewer
        ))
    ));
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}
