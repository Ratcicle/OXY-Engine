//! Sound operations: one-shots, loops on the music and effects channels, and the run's volumes.
use super::*;
/// Where Tocar em loop plays.
pub const SOUND_CHANNELS: [(&str, &str); 2] = [("music", "Música"), ("effects", "Efeitos")];
/// What Parar som stops.
pub const STOP_CHANNELS: [(&str, &str); 3] = [
    ("music", "Música"),
    ("effects", "Efeitos"),
    ("all", "Todos"),
];
/// The volume Volume do canal sets and Ler volumes gives.
pub const VOLUME_CHANNELS: [(&str, &str); 3] = [
    ("master", "Geral"),
    ("music", "Música"),
    ("effects", "Efeitos"),
];
pub(super) fn definitions() -> Vec<OperationDef> {
    use PortType::*;
    let exec = || port("exec", "Executar", Exec);
    let next = || vec![port("exec", "Continuar", Exec)];
    let volume = || number("volume", "Volume", 1.).clamped(0., 1.);
    let fade = || number("fade", "Transição (s)", 0.).within(0., crate::audio::MAX_FADE);
    vec![
        // Moved from Ações unchanged, its output's label included.
        OperationDef {
            id: "action.sound",
            label: "Reproduzir WAV",
            category: "Som",
            inputs: vec![exec()],
            outputs: vec![exec()],
            params: vec![
                text("asset", "Áudio", ""),
                number("volume", "Volume (0 a 1)", 1.).clamped(0., 1.),
            ],
        },
        // A connected Volume replaces the parameter, as a menu bar or a variable gives it.
        OperationDef {
            id: "action.sound_loop",
            label: "Tocar em loop",
            category: "Som",
            inputs: vec![exec(), port("volume", "Volume", Number)],
            outputs: next(),
            params: vec![
                text("asset", "Áudio", ""),
                text("channel", "Canal", "music"),
                volume(),
                fade(),
            ],
        },
        OperationDef {
            id: "action.sound_stop",
            label: "Parar som",
            category: "Som",
            inputs: vec![exec()],
            outputs: next(),
            params: vec![
                text("asset", "Áudio", ""),
                text("channel", "Canal", "all"),
                fade(),
            ],
        },
        OperationDef {
            id: "action.volume",
            label: "Volume do canal",
            category: "Som",
            inputs: vec![exec(), port("volume", "Volume", Number)],
            outputs: next(),
            params: vec![text("channel", "Canal", "master"), volume()],
        },
        op(
            "audio.read",
            "Ler volumes",
            "Som",
            false,
            vec![],
            vec![
                port("master", "Geral", Number),
                port("music", "Música", Number),
                port("effects", "Efeitos", Number),
            ],
        ),
    ]
}
/// Fixed values of the parameters of these operations.
pub fn audio_choices(
    operation: &str,
    parameter: &str,
) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match (operation, parameter) {
        ("action.sound_loop", "channel") => &SOUND_CHANNELS,
        ("action.sound_stop", "channel") => &STOP_CHANNELS,
        ("action.volume", "channel") => &VOLUME_CHANNELS,
        _ => return None,
    })
}
