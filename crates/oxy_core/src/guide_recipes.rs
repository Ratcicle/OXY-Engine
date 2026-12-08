//! Human instructions and embedded, editable project documents for the offline guide.
use crate::{document::Project, persistence, script::ScriptSources};
use std::path::{Path, PathBuf};
/// A recipe in Luau: a project in folders (examples/guia-scripts).
pub struct ScriptRecipe {
    /// What names the recipe for good, whatever its place in the list: its folder in
    /// examples/guia-scripts.
    pub key: &'static str,
    pub title: &'static str,
    pub setup: &'static str,
    /// What the scripts do.
    pub script: &'static str,
    pub expected: &'static str,
    pub bytes: &'static [u8],
    /// Each script by its path from the project folder, with its text.
    pub scripts: &'static [(&'static str, &'static str)],
}
macro_rules! script_recipe {
    ($folder:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/guia-scripts/",
            $folder,
            "/project.oxy.json"
        ))
    };
    ($folder:literal, $path:literal) => {
        (
            $path,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../examples/guia-scripts/",
                $folder,
                "/",
                $path
            )),
        )
    };
}
pub fn script_recipes() -> &'static [ScriptRecipe] {
    static RECIPES: [ScriptRecipe; 7] = [
        ScriptRecipe {
            key: "01-primeira-mensagem",
            title: "Primeira mensagem",
            setup: "Um retângulo, o Objeto responsável, anexa o script mensagem.luau. Em Projeto › Ações de entrada, a ação Mostrar mensagem está ligada a K; o script a recebe pelo nome que a tabela mostra.",
            script: "on_input recebe o nome da ação e a fase: \"pressed\" ao apertar, \"released\" ao soltar. Quando Mostrar mensagem é apertada, print escreve a frase no Console, com o nome do objeto e a linha do script. Soltar a tecla não faz nada.",
            expected: "Clique Jogar, capture a entrada e pressione K: cada pressionamento registra Minha primeira ação funciona! no Console, com o nome do objeto e a linha do script que a escreveu. Manter K apertado não repete a mensagem.",
            bytes: script_recipe!("01-primeira-mensagem"),
            scripts: &[script_recipe!("01-primeira-mensagem", "mensagem.luau")],
        },
        ScriptRecipe {
            key: "02-porta-com-chave",
            title: "Porta com chave",
            setup: "Personagem: retângulo, controlador, colisor sólido e atributo booleano Chave. Porta: colisor sólido. Sua área filha detecta o visitante e anexa o script area_da_porta.luau. Chão sólido não invade a área. A/D movem; Espaço pula.",
            script: "on_area_enter recebe quem entrou (other). Se other tem o atributo Chave e ele é verdadeiro, o script desliga o colisor da porta, o pai da área (self.parent), e a esconde. Senão, print registra a recusa no Console.",
            expected: "Com Chave = verdadeiro, aproximar-se libera a passagem. Pare, altere Chave para falso e jogue novamente: a porta continua sólida e o Console registra a recusa. O atributo é lido do visitante, não do dono do script.",
            bytes: script_recipe!("02-porta-com-chave"),
            scripts: &[script_recipe!("02-porta-com-chave", "area_da_porta.luau")],
        },
        ScriptRecipe {
            key: "03-carta-e-energia",
            title: "Carta e energia",
            setup: "Estado da partida tem Energia = 3. Carta Raio é um botão de interface que anexa carta.luau, com os atributos que o script declara: Custo = 2, Dano = 20 e os objetos Estado e Alvo. O Alvo tem Vida = 50. Textos exibem os atributos pelo mesmo vínculo do runtime.",
            script: "on_click compara a Energia do Estado com o Custo desta carta. Se a energia basta, tira o Custo da Energia e o Dano da Vida do Alvo, sem passar de 0; senão, print explica e nada muda. Os atributos são lidos na hora do clique.",
            expected: "Primeiro clique: energia 1, vida 30. Segundo clique: energia e vida continuam 1 e 30; o Console explica energia insuficiente. Parar restaura 3 e 50.",
            bytes: script_recipe!("03-carta-e-energia"),
            scripts: &[script_recipe!("03-carta-e-energia", "carta.luau")],
        },
        ScriptRecipe {
            key: "04-ataque-por-marcador",
            title: "Ataque por marcador",
            setup: "Modelo animável tem o clip Ataque (0,6 s), uma trilha rígida do Braço e o marcador Impacto em 0,15 s, e anexa ataque.luau. Área de acerto é filha do modelo, começa desativada e anexa area_de_acerto.luau, com Dano = 15. O Alvo tem colisor sólido e Vida = 100. J aciona Atacar.",
            script: "No modelo: on_input toca o clip Ataque quando Atacar é pressionada; on_marker, no Impacto, liga o colisor da Área de acerto e chama self:after(ABERTA, Ataque.fechar), com ABERTA = 0.15 (0,15 s); fechar desliga o colisor. Na área: on_area_enter tira o Dano da Vida de quem entrou, se self:first_hit(other) disser que é o primeiro acerto nele nesta ativação.",
            expected: "O braço gira e cada golpe completo reduz 15 de vida, mesmo que o alvo permaneça na área. O marcador abre uma ativação nova; o temporizador guarda o nome da função e mantém o intervalo sem congelar o jogo. Pausar suspende o temporizador; Parar o cancela.",
            bytes: script_recipe!("04-ataque-por-marcador"),
            scripts: &[
                script_recipe!("04-ataque-por-marcador", "area_de_acerto.luau"),
                script_recipe!("04-ataque-por-marcador", "ataque.luau"),
            ],
        },
        ScriptRecipe {
            key: "05-passagem-entre-cenas",
            title: "Passagem entre cenas",
            setup: "Cena Entrada tem personagem com controlador, chão e uma área azul chamada Passagem, que anexa passagem.luau. Cena Destino é a segunda cena do mesmo projeto. A área não toca o chão; A/D movem o personagem.",
            script: "on_area_enter chama scene.change com o nome da cena, \"Destino\". É o nome que o projeto mostra. Ao renomear a cena, troque o texto no script: a conferência avisa de uma cena que o projeto não tem, e, no jogo, o script da passagem para com um erro que sugere o nome mais parecido.",
            expected: "Caminhar até a área abre Destino. Os temporizadores e as mensagens da cena anterior são cancelados. Parar volta ao contexto de edição sem guardar o estado do teste.",
            bytes: script_recipe!("05-passagem-entre-cenas"),
            scripts: &[script_recipe!("05-passagem-entre-cenas", "passagem.luau")],
        },
        ScriptRecipe {
            key: "13-menu-de-pausa",
            title: "Menu de pausa",
            setup: "O grupo Menu de pausa começa oculto e anexa menu_de_pausa.luau. Seus filhos: o Fundo da pausa, uma Imagem de interface sem imagem, que desenha um retângulo na Cor (com transparência); o título Pausa; e os botões Continuar, Reiniciar e Sair do jogo, que anexam botao_continuar.luau, botao_reiniciar.luau e botao_sair.luau. A/D movem; Espaço pula.",
            script: "No grupo, on_pause recebe paused e faz self.visible = paused: o grupo aparece ao pausar e some ao retomar, e os filhos o acompanham. Cada botão tem um on_click de uma linha: game.resume(), scene.restart() e game.quit().",
            expected: "Uma cena com on_pause ganha o Esc como menu de pausa: Esc pausa o jogo e abre o menu, o personagem para e o mouse fica livre. Continuar, ou Esc de novo, fecha o menu e o jogo segue de onde parou. Reiniciar recarrega a cena como no começo, já sem pausa. Sair do jogo para o teste no editor e fecha o jogo exportado.",
            bytes: script_recipe!("13-menu-de-pausa"),
            scripts: &[
                script_recipe!("13-menu-de-pausa", "menu_de_pausa.luau"),
                script_recipe!("13-menu-de-pausa", "botao_continuar.luau"),
                script_recipe!("13-menu-de-pausa", "botao_reiniciar.luau"),
                script_recipe!("13-menu-de-pausa", "botao_sair.luau"),
            ],
        },
        ScriptRecipe {
            key: "14-recorde-salvo",
            title: "Recorde salvo",
            setup: "A variável do jogo Melhor tempo (número, 0 = sem recorde) é Salva entre partidas. A cena se chama Fase 1. A área verde Chegada anexa chegada.luau, com o atributo Placar apontando para o Placar, que guarda Tempo e Recorde, os textos que a interface exibe. A/D movem; Espaço pula; a Parede segura o personagem.",
            script: "on_start guarda o momento da largada na memória do script (self.state.inicio = time.now()), porque só este script o lê, e mostra o recorde da cena, se houver. on_area_enter tira esse momento de time.now(), escreve o tempo com time.format no Tempo do Placar e lê Melhor tempo com a chave scene.current(), o nome da cena. Sem recorde, ou mais rápido, vars.set grava o tempo nessa chave, save.write() salva o progresso e o Recorde muda; senão, print diz que o recorde ficou.",
            expected: "Chegue à área: o tempo vira o recorde e o progresso é salvo, como Melhor tempo · Fase 1. Pare e jogue de novo: o recorde aparece desde o começo, porque o teste do editor guarda o progresso até você abrir outro projeto; no jogo exportado, ele volta na próxima partida. Mais devagar, o recorde fica, nada é salvo e o Console mostra o seu tempo; mais rápido, ele é trocado e salvo de novo.",
            bytes: script_recipe!("14-recorde-salvo"),
            scripts: &[script_recipe!("14-recorde-salvo", "chegada.luau")],
        },
    ];
    &RECIPES
}
/// The script recipe whose key is `key`.
pub fn script_recipe(key: &str) -> Option<&'static ScriptRecipe> {
    script_recipes().iter().find(|recipe| recipe.key == key)
}
/// The script recipe `key`: its project and its scripts, as a run takes them.
pub fn load_script_recipe(key: &str) -> Result<(Project, ScriptSources), String> {
    let recipe = script_recipe(key).ok_or("Receita não encontrada.")?;
    let project = crate::migration::read(recipe.bytes)?;
    crate::document::validate_project(&project)?;
    let scripts = ScriptSources::from_texts(recipe.scripts.iter().copied());
    Ok((project, scripts))
}
/// Writes a copy of the script recipe `key` in the new folder `folder`, as the guide opens it:
/// the project file and its scripts. Answers the project file.
pub fn write_script_recipe(key: &str, folder: &Path) -> Result<PathBuf, String> {
    let (project, sources) = load_script_recipe(key)?;
    let file = folder.join(persistence::PROJECT_FILE);
    persistence::save_project(&file, &project)?;
    for (path, script) in &sources.files {
        persistence::write_script(folder, path, &script.text, false)?;
    }
    Ok(file)
}
