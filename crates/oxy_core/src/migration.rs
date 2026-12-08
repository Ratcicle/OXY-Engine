//! Versioned in-memory conversion. Loading never rewrites the source document.
use crate::{
    document::{Project, SCHEMA_VERSION},
    old_nodes::{self, NodesFound},
};
use std::path::Path;

/// Why a document could not be read or converted. Messages are shown to the user as-is.
#[derive(Debug, thiserror::Error)]
pub enum MigrationError {
    #[error("Documento OXY inválido: {0}")]
    InvalidDocument(serde_json::Error),
    /// A document of a format this version reads whose content it cannot use, said in
    /// Portuguese (see [`explain`]).
    #[error("Documento OXY inválido: {0}")]
    InvalidContent(String),
    /// A document that says the current format and has a name this version does not know: a
    /// newer OXY of the same format may have saved it.
    #[error(
        "O projeto tem {0}, que esta OXY Engine ({version}) não conhece: uma OXY mais nova pode \
         ter salvo o projeto. Atualize a OXY Engine para abri-lo. O arquivo foi preservado.",
        version = crate::export::engine_version()
    )]
    UnknownName(UnknownName),
    #[error("Versão de projeto ausente ou inválida")]
    MissingVersion,
    #[error("{}", unsupported(*.found))]
    UnsupportedVersion { found: u64 },
    #[error("Ações de entrada inválidas")]
    InvalidInputBindings,
    /// A document of the formats with logic nodes that has some (see [`old_nodes`]).
    #[error(
        "{0} Nada foi alterado. Para abrir este projeto, use a OXY {version}.",
        version = old_nodes::LAST_VERSION
    )]
    Nodes(NodesFound),
    /// A legacy 3D character cannot be converted without guessing.
    #[error(
        "Não foi possível converter Personagem 3D ‘{name}’ ({id}): {reason}. Documento original preservado."
    )]
    Character {
        name: String,
        id: String,
        reason: String,
    },
    #[error(transparent)]
    Serialize(serde_json::Error),
    #[error("Arquivo anterior inválido; salve uma cópia em outra pasta: {0}")]
    PreviousInvalid(serde_json::Error),
    #[error("Arquivo anterior sem versão; salve em outra pasta.")]
    PreviousWithoutVersion,
    #[error(
        "O arquivo de destino pertence a uma versão mais recente. Salve uma cópia em outra pasta."
    )]
    PreviousNewer,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
impl From<MigrationError> for String {
    fn from(error: MigrationError) -> Self {
        error.to_string()
    }
}

/// Why a document of the format `found` is not read: a newer OXY saved it, or no OXY did.
fn unsupported(found: u64) -> String {
    if found > u64::from(SCHEMA_VERSION) {
        format!(
            "O projeto foi salvo por uma OXY mais nova (formato {found}); esta OXY Engine lê até \
             o formato {SCHEMA_VERSION}. Atualize a OXY Engine para abri-lo. O arquivo foi \
             preservado."
        )
    } else {
        format!(
            "Versão de projeto {found} incompatível; esta OXY Engine lê 1 a {SCHEMA_VERSION}. O \
             arquivo foi preservado."
        )
    }
}

/// A name a document has that this version does not know: a field, or a value where one of a
/// list goes. Reads as "o campo `terreno`" or "o valor `Terreno`".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownName {
    /// Whether it is a field's name, else a value.
    pub field: bool,
    pub name: String,
}
impl std::fmt::Display for UnknownName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = if self.field { "campo" } else { "valor" };
        write!(f, "o {what} `{}`", self.name)
    }
}

/// The name `error`, of reading a document, says it does not know, when that is what it says:
/// in a document of the current format, the sign of a newer OXY (the format's number only
/// changes when older documents need converting).
pub fn unknown_name(error: &serde_json::Error) -> Option<UnknownName> {
    let message = error.to_string();
    let (what, name, _) = crate::command::unknown_name(&message)?;
    Some(UnknownName {
        field: what == "campo",
        name: name.to_owned(),
    })
}

/// What `error`, of reading a document, says, in Portuguese where the commands' translator
/// knows the phrase (a missing field, a wrong type or length); as serde wrote it otherwise.
pub fn explain(error: &serde_json::Error) -> String {
    crate::command::explain(&error.to_string())
}

/// Why the content of a document of a format this version reads could not be used; `current`
/// says whether the document says the current format, where an unknown name points to a newer
/// OXY.
fn unusable(error: &serde_json::Error, current: bool) -> MigrationError {
    match unknown_name(error) {
        Some(name) if current => MigrationError::UnknownName(name),
        Some(name) => MigrationError::InvalidContent(format!("{name} não é do formato dele")),
        None => MigrationError::InvalidContent(explain(error)),
    }
}

pub fn read(bytes: &[u8]) -> Result<Project, MigrationError> {
    read_report(bytes).map(|(project, _)| project)
}
pub fn read_report(bytes: &[u8]) -> Result<(Project, Option<u32>), MigrationError> {
    let mut value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(MigrationError::InvalidDocument)?;
    let version = value["schema_version"]
        .as_u64()
        .ok_or(MigrationError::MissingVersion)?;
    if !(1..=u64::from(SCHEMA_VERSION)).contains(&version) {
        return Err(MigrationError::UnsupportedVersion { found: version });
    }
    if version <= old_nodes::LAST_FORMAT {
        if let Some(found) = old_nodes::in_document(&value) {
            return Err(MigrationError::Nodes(found));
        }
        for_each_entity_list(&mut value, leave_out_graphs)?;
    }
    if version == 1 {
        let bindings = value["input_bindings"]
            .as_object()
            .ok_or(MigrationError::InvalidInputBindings)?;
        let labels: serde_json::Map<String, serde_json::Value> = bindings
            .keys()
            .map(|id| (id.clone(), crate::input_actions::legacy_label(id).into()))
            .collect();
        value["input_labels"] = labels.into();
    }
    if version < 4 {
        for_each_entity_list(&mut value, migrate_movement)?;
    }
    // 5 to 6 adds the objects' scripts, which documents leave out while there are none; 6 to 7
    // takes their graphs away, done above.
    value["schema_version"] = SCHEMA_VERSION.into();
    let project = serde_json::from_value(value)
        .map_err(|error| unusable(&error, version == u64::from(SCHEMA_VERSION)))?;
    Ok((
        project,
        (version < u64::from(SCHEMA_VERSION)).then_some(version as u32),
    ))
}
/// Converts the pieces of a model kept in its own file, written in the format `version`, as
/// [`read_report`] converts the pieces of a model inside a project file of that format; the
/// nodes they may have are asked for before (see [`old_nodes::in_pieces`]).
pub fn migrate_pieces(version: u64, pieces: &mut serde_json::Value) -> Result<(), MigrationError> {
    if !(1..=u64::from(SCHEMA_VERSION)).contains(&version) {
        return Err(MigrationError::UnsupportedVersion { found: version });
    }
    if version <= old_nodes::LAST_FORMAT {
        leave_out_graphs(pieces)?;
    }
    if version < 4 {
        migrate_movement(pieces)?;
    }
    Ok(())
}
/// Runs `migrate` on the entity list of every scene, then on the pieces of every model.
fn for_each_entity_list(
    document: &mut serde_json::Value,
    mut migrate: impl FnMut(&mut serde_json::Value) -> Result<(), MigrationError>,
) -> Result<(), MigrationError> {
    for (holders, field) in [("scenes", "entities"), ("assets", "model")] {
        let holders = document
            .get_mut(holders)
            .and_then(serde_json::Value::as_array_mut);
        for holder in holders.into_iter().flatten() {
            if let Some(entities) = holder.get_mut(field) {
                migrate(entities)?;
            }
        }
    }
    Ok(())
}
/// [`old_nodes::leave_out`], as a step of the conversion.
fn leave_out_graphs(entities: &mut serde_json::Value) -> Result<(), MigrationError> {
    old_nodes::leave_out(entities).map_err(|name| {
        MigrationError::InvalidContent(format!(
            "o campo `graph` de {name} não é o de um objeto da OXY"
        ))
    })
}
fn migrate_movement(value: &mut serde_json::Value) -> Result<(), MigrationError> {
    let Some(entities) = value.as_array_mut() else {
        return Ok(());
    };
    for entity in entities {
        if entity["character3d"].is_null() {
            continue;
        }
        let error = |reason: &str| MigrationError::Character {
            name: entity["name"].as_str().unwrap_or("?").to_owned(),
            id: entity["id"].as_str().unwrap_or("?").to_owned(),
            reason: reason.to_owned(),
        };
        if !entity["character3d"]["body"].is_null() {
            return Err(error(
                "o documento antigo já contém um corpo de movimento; conversão ambígua",
            ));
        }
        let collider: crate::physics3d::Collider3d =
            serde_json::from_value(entity["physics3d"].clone())
                .map_err(|_| error("cápsula de origem ausente ou inválida"))?;
        let crate::physics3d::CollisionShape::Capsule { height, .. } = collider.shape else {
            return Err(error(
                "a forma de origem não é a cápsula vertical suportada na versão anterior",
            ));
        };
        if collider.sensor
            || !glam::Vec3::from(collider.center).abs_diff_eq(glam::Vec3::Y * height * 0.5, 1e-5)
        {
            return Err(error(
                "a cápsula é uma área ou seu centro não corresponde à origem nos pés",
            ));
        }
        let body = crate::movement_body::MovementBody {
            standing: collider.shape,
            crouched: None,
            offset: [0.; 3],
            filter: collider.filter,
            surface: collider.surface,
            enabled: collider.enabled,
        };
        let mut config: crate::character::CharacterConfig =
            serde_json::from_value(entity["character3d"].clone())
                .map_err(|_| error("configuração de movimento inválida"))?;
        config.body = body;
        config
            .body
            .validate(config.crouch_height)
            .map_err(|e| error(&e))?;
        entity["character3d"] = serde_json::to_value(config).map_err(MigrationError::Serialize)?;
        entity["physics3d"] = serde_json::Value::Null;
    }
    Ok(())
}
/// The project file at `path` as a save that converts it to the current format must keep it: the
/// format it has and its bytes. None when there is none, or it is of the current format. Refused
/// when a save must not write over it: it cannot be read, it is of a newer format, or of an older
/// one this version does not convert (a project with nodes, for one).
pub fn older(path: &Path) -> Result<Option<(u64, Vec<u8>)>, MigrationError> {
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(path)?;
    Ok(older_format(&bytes)?.map(|format| (format, bytes)))
}
/// The format of `bytes`, those of a project file a save is about to write over, when it is older
/// than the current one. Refused as [`older`] refuses.
pub(crate) fn older_format(bytes: &[u8]) -> Result<Option<u64>, MigrationError> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(MigrationError::PreviousInvalid)?;
    let Some(version) = value["schema_version"].as_u64() else {
        return Err(MigrationError::PreviousWithoutVersion);
    };
    if version > u64::from(SCHEMA_VERSION) {
        return Err(MigrationError::PreviousNewer);
    }
    if version == u64::from(SCHEMA_VERSION) {
        return Ok(None);
    }
    // Unknown old versions must not be overwritten through a save operation either.
    read(bytes)?;
    Ok(Some(version))
}
