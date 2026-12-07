//! Number and text operations: arithmetic, functions, limits, time formatting and random
//! draws.
use super::*;
pub const ARITHMETIC: [(&str, &str); 7] = [
    ("+", "Somar · A + B"),
    ("-", "Subtrair · A − B"),
    ("*", "Multiplicar · A × B"),
    ("/", "Dividir · A ÷ B"),
    ("%", "Resto · A mod B"),
    ("min", "Mínimo · menor entre A e B"),
    ("max", "Máximo · maior entre A e B"),
];
pub(super) fn definitions() -> Vec<OperationDef> {
    use PortType::*;
    let result = || vec![port("value", "Resultado", Number)];
    vec![
        op(
            "math.binary",
            "Operação aritmética",
            "Dados",
            false,
            vec![
                number("a", "A", 0.),
                number("b", "B", 1.),
                text("operator", "Operação", "+"),
            ],
            result(),
        ),
        op(
            "math.unary",
            "Função matemática",
            "Dados",
            false,
            vec![
                number("value", "Valor", 0.),
                text("operator", "Função", "floor"),
            ],
            result(),
        ),
        op(
            "math.clamp",
            "Limitar entre mínimo e máximo",
            "Dados",
            false,
            vec![
                number("value", "Valor", 0.),
                number("min", "Mínimo", 0.),
                number("max", "Máximo", 1.),
            ],
            result(),
        ),
        op(
            "text.time",
            "Formatar tempo",
            "Dados",
            false,
            vec![
                number("seconds", "Segundos", 0.),
                text("format", "Formato", "mm:ss.cc"),
            ],
            vec![port("text", "Texto", Text)],
        ),
    ]
}
/// The random draws, listed with the other actions: each execution draws once.
pub(super) fn actions() -> Vec<OperationDef> {
    use PortType::*;
    vec![
        op(
            "random.number",
            "Sortear número",
            "Ações",
            true,
            vec![
                number("min", "Mínimo", 0.),
                number("max", "Máximo", 1.),
                text("mode", "Modo", "real"),
            ],
            vec![port("value", "Valor", Number)],
        ),
        op(
            "random.seed",
            "Definir semente aleatória",
            "Ações",
            true,
            vec![number("seed", "Semente", 0.).within(0., crate::random::MAX_SEED as f64)],
            vec![],
        ),
    ]
}
pub fn math_choices(
    operation: &str,
    parameter: &str,
) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match (operation, parameter) {
        ("math.binary", "operator") => &ARITHMETIC,
        ("math.unary", "operator") => &[
            ("floor", "Piso"),
            ("ceil", "Teto"),
            ("round", "Arredondar"),
            ("trunc", "Truncar"),
            ("abs", "Valor absoluto"),
            ("sign", "Sinal"),
            ("sqrt", "Raiz quadrada"),
        ],
        ("text.time", "format") => &[
            ("mm:ss.cc", "mm:ss.cc · 01:23.45"),
            ("m:ss.cc", "m:ss.cc · 1:23.45"),
            ("mm:ss", "mm:ss · 01:23"),
            ("ss.cc", "ss.cc · 83.45 (segundos totais)"),
            ("h:mm:ss", "h:mm:ss · 0:01:23"),
            ("mm:ss.mmm", "mm:ss.mmm · 01:23.456"),
        ],
        ("random.number", "mode") => &[
            ("real", "Real entre mínimo e máximo"),
            ("integer", "Inteiro, extremos incluídos"),
        ],
        _ => return None,
    })
}
