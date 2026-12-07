//! Operations about the game as a whole rather than one object: its variables, the progress
//! saved between runs, the scene running, the game's own pause, the cursor and quitting.
use super::*;
pub(super) fn definitions() -> Vec<OperationDef> {
    use PortType::*;
    // A connected Chave replaces the parameter; the empty key is the variable's own value.
    let key = || port("key", "Chave", Text);
    vec![
        OperationDef {
            id: "variable.get",
            label: "Ler variável do jogo",
            category: "Jogo",
            inputs: vec![key()],
            outputs: vec![port("value", "Valor", Any)],
            params: vec![text("variable", "Variável", ""), text("key", "Chave", "")],
        },
        OperationDef {
            id: "variable.set",
            label: "Alterar variável do jogo",
            category: "Jogo",
            inputs: vec![
                port("exec", "Executar", Exec),
                key(),
                port("value", "Novo valor", Any),
            ],
            outputs: vec![port("exec", "Continuar", Exec)],
            params: vec![
                text("variable", "Variável", ""),
                text("key", "Chave", ""),
                number("value", "Novo valor", 0.),
            ],
        },
        op(
            "save.write",
            "Salvar progresso",
            "Jogo",
            true,
            vec![],
            vec![],
        ),
        op(
            "save.clear",
            "Apagar progresso",
            "Jogo",
            true,
            vec![],
            vec![],
        ),
        op(
            "save.state",
            "Ler progresso salvo",
            "Jogo",
            false,
            vec![],
            vec![port("exists", "Existe", Bool)],
        ),
        op(
            "scene.current",
            "Cena atual",
            "Jogo",
            false,
            vec![],
            vec![port("scene", "Cena", Text), port("name", "Nome", Text)],
        ),
        op(
            "game.pause",
            "Pausar / retomar jogo",
            "Jogo",
            true,
            vec![text("mode", "Ação", "toggle")],
            vec![],
        ),
        op(
            "game.read",
            "Ler estado do jogo",
            "Jogo",
            false,
            vec![],
            vec![port("paused", "Pausado", Bool)],
        ),
        op(
            "game.cursor",
            "Mostrar / esconder cursor",
            "Jogo",
            true,
            vec![text("mode", "Ação", "show")],
            vec![],
        ),
        // Like Mudar de cena, nothing follows it.
        OperationDef {
            id: "game.quit",
            label: "Sair do jogo",
            category: "Jogo",
            inputs: vec![port("exec", "Executar", Exec)],
            outputs: vec![],
            params: vec![],
        },
    ]
}
/// Fixed values of the parameters of these operations.
pub fn game_choices(
    operation: &str,
    parameter: &str,
) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match (operation, parameter) {
        ("game.pause", "mode") => &[
            ("pause", "Pausar"),
            ("resume", "Retomar"),
            ("toggle", "Alternar"),
        ],
        ("game.cursor", "mode") => &[("show", "Mostrar"), ("hide", "Esconder")],
        _ => return None,
    })
}
