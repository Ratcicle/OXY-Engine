//! Modeling help: topics at the left, the shortcuts of the chosen topic at the right.
use super::*;
use crate::{theme, widgets};
use egui::{Align, Layout, RichText, Stroke};

struct Topic {
    title: &'static str,
    lead: &'static str,
    rows: &'static [(&'static [&'static str], &'static str)],
    note: &'static str,
}

const TOPICS: &[Topic] = &[
    Topic {
        title: "Selecionar",
        lead: "Escolha o que editar: a peça inteira ou partes dela.",
        rows: &[
            (&["1", "2", "3", "4"], "Objeto · Face · Aresta · Vértice"),
            (&["Clique"], "Seleciona um componente"),
            (&["Ctrl", "Clique"], "Adiciona ou tira da seleção"),
            (&["Shift", "Clique"], "Soma à seleção, sem tirar nada"),
            (
                &["Alt", "Clique"],
                "Loop: as arestas em sequência, a faixa de faces ou os vértices do loop",
            ),
            (
                &["Ctrl", "Alt", "Clique"],
                "Anel: as arestas lado a lado ao longo da faixa de faces",
            ),
            (
                &["Duplo clique"],
                "Tudo o que está ligado ao componente clicado",
            ),
            (
                &["Ctrl", "L"],
                "Leva a seleção a tudo o que está ligado a ela",
            ),
            (&["Arrastar"], "Caixa: substitui pelos componentes visíveis"),
            (
                &["Shift", "Arrastar"],
                "Caixa: soma os componentes visíveis",
            ),
            (
                &["Ctrl", "Arrastar"],
                "Caixa: soma todos os tocados, inclusive ocultos",
            ),
            (&["Shift", "X"], "Selecionar através da peça"),
            (&["Shift", "I"], "Inverter a seleção"),
        ],
        note: "Ctrl, Shift e Alt são lidos no início do gesto. O loop sai da aresta mais \
               próxima do ponteiro: nas arestas, para nos cantos onde não se encontram quatro \
               arestas e, numa borda aberta, contorna a abertura; nas faces, atravessa essa \
               aresta e segue pela faixa de faces de quatro lados. Com Shift, o loop, o anel \
               e o duplo clique somam à seleção. O menu Malha tem Selecionar conectado, loop \
               e anel; os dois últimos partem de uma única aresta selecionada. Sobre uma \
               alça, Alt continua suspendendo o encaixe do arrasto.",
    },
    Topic {
        title: "Transformar",
        lead: "Mover, girar e escalar o que está selecionado.",
        rows: &[
            (&["W", "E", "R"], "Mover · Girar · Escalar"),
            (&["Arrastar alça"], "Mostra a prévia; soltar aplica"),
            (
                &["Enter"],
                "Aplica um valor digitado (sair do campo também aplica)",
            ),
            (&["Esc"], "Cancela o gesto inteiro, mesmo com Alt ou Shift"),
            (&["Ctrl", "Z"], "Durante o gesto, só cancela"),
            (
                &["Shift", "D"],
                "Troca a diagonal das faces dobradas selecionadas",
            ),
        ],
        note: "Armar uma ferramenta não altera a peça. Com a edição proporcional (O), os pontos \
               em volta acompanham. Mover um vértice ou uma aresta pode dobrar as faces em volta \
               numa diagonal; borda interna e arredondar pedem faces planas.",
    },
    Topic {
        title: "Edição proporcional",
        lead: "Mover, girar ou escalar componentes levando junto os pontos em volta.",
        rows: &[
            (&["O"], "Liga ou desliga, também no meio do arrasto"),
            (
                &["Roda ao arrastar"],
                "Aumenta ou diminui o raio enquanto a alça é arrastada",
            ),
            (&["[", "]"], "Raio menor e maior fora do arrasto"),
            (
                &["Raio"],
                "Até onde os pontos acompanham, em metros do mundo; automático até você escolher",
            ),
            (
                &["Forma"],
                "Suave, Redonda ou Pontuda: como o movimento cai até a borda do raio",
            ),
            (
                &["Só a parte ligada"],
                "Só leva os pontos ligados à seleção pelas arestas",
            ),
            (
                &["Pontos"],
                "Mostram quem acompanha; os de trás da peça aparecem mais fracos",
            ),
        ],
        note: "Vale nos modos Face, Aresta e Vértice, para Mover, Girar e Escalar, pela alça ou \
               pelos campos. O botão Proporcional e a seta das opções ficam na primeira linha do \
               Estúdio. Numa vista pronta, o raio mede como a vista vê. Logo depois de aplicar, \
               [ e ] ajustam o raio da mesma operação. A escala precisa ser maior que zero. Em \
               peças simétricas, ajuste uma metade e use Espelhar geometria no fim.",
    },
    Topic {
        title: "Vistas e projeção",
        lead: "Olhar a peça de frente, de lado ou de cima, sem perspectiva.",
        rows: &[
            (
                &["Alt", "1 a 6"],
                "Frente · Trás · Direita · Esquerda · Topo · Base",
            ),
            (&["Alt", "0"], "Alterna entre Perspectiva e Ortográfica"),
            (
                &["Disco dos eixos"],
                "Clique num eixo para ver a peça daquele lado",
            ),
            (
                &["Visualização"],
                "Projeção, vistas prontas, Exibição, Fundo do Estúdio e Imagem de referência",
            ),
            (
                &["Exibição"],
                "Textura · Sólido, a forma sem a pintura · Aramado, só as arestas",
            ),
            (
                &["Arestas sobre a peça"],
                "Desenha as arestas da malha sobre a peça, em Textura e em Sólido",
            ),
            (
                &["Imagem de referência"],
                "Um PNG por vista pronta, atrás da peça, com Mostrar e Opacidade",
            ),
        ],
        note: "Uma vista pronta liga a projeção ortográfica. Girar a câmera sai da vista, e \
               trocar a projeção mantém o enquadramento. Com o NumLock ligado, o teclado \
               numérico também funciona com Alt. A exibição e a imagem de referência valem só \
               no Estúdio: não mudam o projeto nem o jogo. A imagem aparece enquanto a câmera \
               está na vista dela e fica onde foi posta, em volta da peça.",
    },
    Topic {
        title: "Extrudir e borda interna",
        lead: "Criar volume a partir das faces selecionadas.",
        rows: &[
            (&["Shift", "E"], "Extrudir"),
            (&["Shift", "U"], "Criar borda interna"),
            (
                &["Tamanho interno"],
                "Reduz em torno do centro: 50% é metade do tamanho",
            ),
            (
                &["Distância"],
                "Positiva ou negativa; Normal da face segue a orientação",
            ),
        ],
        note: "A moldura mantém o plano original. Funciona numa região plana e convexa ou em \
               cada face independente; buracos, regiões côncavas e interseções são recusados.",
    },
    Topic {
        title: "Corte e bisturi",
        lead: "Adicionar arestas na malha.",
        rows: &[
            (
                &["Corte em loop"],
                "Clique numa aresta, arraste para posicionar e solte",
            ),
            (&["Bisturi"], "Trace entre bordas da malha"),
            (&["Duplo clique"], "Termina o bisturi (Enter também)"),
        ],
        note: "Inverter orientação, triangular, trocar a diagonal, criar face ou aresta e \
               excluir são aplicados na hora.",
    },
    Topic {
        title: "Mesclar, dissolver e duplicar",
        lead: "Juntar vértices, tirar arestas sem abrir buraco e copiar faces.",
        rows: &[
            (
                &["Shift", "M"],
                "Mescla os vértices selecionados no centro deles",
            ),
            (
                &["Mesclar vértices"],
                "No menu Malha: no centro, no primeiro ou no último selecionado",
            ),
            (
                &["Por distância"],
                "Junta os vértices mais próximos que a distância; sem seleção, na peça inteira",
            ),
            (
                &["Ctrl", "Delete"],
                "Dissolve arestas, vértices ou faces vizinhas: as faces em volta viram uma",
            ),
            (
                &["Ctrl", "D"],
                "No modo Face, duplica as faces e deixa as cópias selecionadas, com Mover",
            ),
        ],
        note: "Mesclar pede dois vértices ou mais (uma aresta ou uma face já tem os seus) e a \
               linha de status diz quantos foram mesclados. A mescla é recusada quando \
               deixaria uma aresta com mais de duas faces ou um volume achatado. Dissolver \
               tira arestas que ficam entre duas faces e vértices cercados de faces ou no \
               meio de uma borda; o que está numa ponta sai com Excluir (Delete). As faces \
               duplicadas ficam no mesmo lugar e dividem a pintura com as originais. No modo \
               Objeto, Ctrl+D duplica a peça; nos modos Aresta e Vértice ele não duplica \
               nada, e a linha de status diz onde o atalho vale.",
    },
    Topic {
        title: "Espelhar e dar espessura",
        lead: "Operações da peça, no menu Malha.",
        rows: &[
            (
                &["Espelhar geometria"],
                "Cria a outra metade do outro lado do pivô, no eixo X, Y ou Z da peça",
            ),
            (
                &["Soldar no plano"],
                "Junta as metades nos vértices sobre o plano e tira as faces deitadas nele",
            ),
            (
                &["Dar espessura"],
                "Dá paredes a uma superfície aberta: positiva cresce para dentro, negativa para fora",
            ),
            (&["Enter"], "Aplica o cartão; Esc cancela"),
        ],
        note: "Esses cartões, e o de Mesclar por distância, abrem em prévia e só aplicam com \
               Aplicar ou Enter; aplicados, Última operação ainda ajusta os valores. Com a \
               solda, a peça precisa ficar de um lado só do plano do espelho: leve o pivô (P) \
               até a borda onde as metades se encontram. Numa peça que atravessa o plano, \
               como uma forma nova, centrada no pivô, o cartão abre com a solda desligada, e \
               ligá-la é recusado com o que fazer. Dar espessura vale para as faces \
               selecionadas, quando a seleção termina em bordas abertas, e para a peça \
               inteira no modo Objeto. A cópia do espelho divide a pintura com o original; o \
               verso e as paredes da espessura recebem espaço novo na textura.",
    },
    Topic {
        title: "Desenhar curvas",
        lead: "Clicar pontos por cima da imagem de referência e fazer deles uma peça.",
        rows: &[
            (
                &["Shift", "C"],
                "Abre a ferramenta; também em + Objeto e no menu Malha, seção Peça",
            ),
            (
                &["Clique"],
                "Põe um ponto no fim da curva; em cima de um ponto, escolhe esse ponto",
            ),
            (
                &["Clique no primeiro"],
                "Fecha o contorno, com 3 pontos ou mais",
            ),
            (&["Duplo clique no último"], "Termina a curva"),
            (
                &["Arrastar ponto"],
                "Move o ponto; Esc ou Ctrl+Z põe de volta",
            ),
            (
                &["Shift", "Clique na linha"],
                "Põe um ponto no meio do trecho",
            ),
            (&["V"], "Troca o ponto escolhido entre suave e canto"),
            (
                &["Arrastar a aba"],
                "Move a linha do meio ou o eixo; o campo Posição também",
            ),
            (&["Alt"], "Sem encaixe: nem na linha, nem na grade"),
            (&["Backspace"], "Tira o ponto escolhido, ou o último"),
            (
                &["Ctrl", "Z"],
                "Desfaz o último passo da curva; sem nenhum, cancela, e Reabrir traz de volta",
            ),
            (&["Enter"], "Aplica: a curva vira uma peça; Esc cancela"),
        ],
        note: "Funciona numa vista pronta (Alt+1 a Alt+6), num plano de frente para a câmera, \
               no centro da imagem de referência quando ela aparece; aberta fora de uma, o \
               cartão pede para escolher a vista. Fora dessa vista a curva continua à mostra, \
               mas os cliques só dizem como voltar. A linha passa por todos os pontos clicados; \
               um trecho entre dois cantos é reto. Placa preenche o contorno fechado e dá \
               espessura; uma espessura pequena demais sai como uma face só. Com Metade \
               espelhada, desenhe só um lado até a linha do meio, e o primeiro ponto já vai \
               para ela. Torno gira o perfil em volta do eixo; uma silhueta inteira, dos dois \
               lados do eixo, vira perfil com Usar a metade da direita ou Usar a da esquerda. \
               Na vista, o resultado aparece transparente, para a foto continuar visível por \
               dentro; os trechos em vermelho mostram onde a linha se cruza ou passa do eixo. \
               Uma face só tem a borda para mover; Anéis põe pontos por dentro, para arquear o \
               tampo com a edição proporcional. Destino Dentro põe a peça nova na peça aberta; \
               Solta a deixa separada, no mesmo nível dela, e o Estúdio passa a mostrá-la. \
               Encaixar na grade começa desligado. Até 256 pontos; Reabrir a última curva, no menu Malha, traz de volta a última aplicada \
               ou cancelada.",
    },
    Topic {
        title: "Separar e unir peças",
        lead: "Tirar faces de uma peça para outra, e juntar peças numa só.",
        rows: &[
            (
                &["Separar em nova peça"],
                "No menu Malha: as faces selecionadas viram outra peça, no mesmo lugar",
            ),
            (
                &["Ctrl", "J"],
                "Unir peças: as outras selecionadas entram na malha da primeira",
            ),
            (
                &["Unir peças"],
                "Também no menu da Hierarquia, com duas ou mais peças selecionadas",
            ),
            (&["Ctrl", "Z"], "Desfaz a separação ou a união de uma vez"),
        ],
        note: "Separar usa o modo Face e deixa a nova peça selecionada, ao lado da original \
               (dentro dela, quando a original é o objeto aberto no Estúdio). A nova peça \
               mostra a mesma pintura numa cópia da textura, para cada uma ser pintada sem \
               mexer na outra. Unir mantém cada peça onde está, mesmo girada, escalada ou \
               espelhada, e converte as formas em malha. Peças com a mesma textura continuam \
               nela; pinturas diferentes vão para uma textura nova, lado a lado, e as \
               texturas de antes ficam na Biblioteca. Uma peça sem textura ganha um quadrado \
               da cor dela. A peça unida fica com o nome, o pivô, o filtro e tudo o mais da \
               primeira selecionada; uma peça com filhos, scripts, animações, componentes ou \
               atributos não entra na malha de outra: a mensagem diz o que tirar antes, ou \
               selecione essa peça primeiro.",
    },
    Topic {
        title: "Última operação",
        lead: "Ajustar a operação que acabou de ser feita.",
        rows: &[
            (
                &["Propriedades"],
                "Recalcula a partir da origem e substitui o mesmo comando",
            ),
            (&["Ctrl", "Z"], "Volta ao estado anterior à operação"),
        ],
        note: "Outra edição ou a troca de peça encerra esse ajuste. UVs antigos mantêm a \
               pintura; se faltar espaço para as faces novas, escolha Criar cópia ampliada \
               (2×) ou cancele.",
    },
    Topic {
        title: "Forma e malha editável",
        lead: "Como uma forma pronta vira malha.",
        rows: &[
            (
                &["+ Objeto"],
                "Cubo, Esfera, Cilindro, Plano, Pirâmide, Cone, Tubo, Toro, Disco, Icosfera e Cubo chanfrado",
            ),
            (
                &["Modo Objeto"],
                "Mantém a forma paramétrica (lados, raio, chanfro…)",
            ),
            (
                &["Parâmetros da forma"],
                "Nas Propriedades: reabre o cartão da forma enquanto ela é paramétrica",
            ),
            (
                &["Primeira edição"],
                "Converte em malha editável; cancelar restaura os parâmetros",
            ),
            (
                &["Visualização"],
                "Grade, encaixe, seleção através e enquadrar",
            ),
        ],
        note: "A conversão mantém aparência, pivô, filhos, colisor e animações. Esconder a \
               grade não desliga o encaixe.",
    },
];

/// Key drawn as a small raised cap.
fn key_cap(ui: &mut egui::Ui, text: &str) {
    let font = egui::FontId::monospace(11.);
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), font, Color32::from_rgb(230, 230, 232));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(galley.size().x + 12., 20.), Sense::hover());
    ui.painter().rect(
        rect,
        4.,
        theme::BG_RAISED,
        Stroke::new(1., Color32::from_rgb(74, 74, 80)),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, theme::TEXT);
}

impl Editor {
    pub(in crate::app) fn mesh_help(&mut self, ctx: &egui::Context) {
        if !self.modeling.help {
            return;
        }
        let id = egui::Id::new("mesh_help_topic");
        let mut topic = ctx.data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
        let mut close = false;
        let response = egui::Modal::new(egui::Id::new("mesh_help")).show(ctx, |ui| {
            let width = (ctx.content_rect().width() - 48.).clamp(260., 720.);
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Ajuda da modelagem")
                        .font(theme::medium(15.))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close =
                        crate::icons::small(ui, crate::icons::Icon::Close, "Fechar", 26.).clicked();
                    ui.label(
                        RichText::new("Abra a qualquer momento com F1")
                            .size(12.)
                            .color(theme::TEXT_MUTED),
                    );
                });
            });
            ui.add_space(6.);
            let height = (ctx.content_rect().height() - 170.).clamp(140., 380.);
            let narrow = width < 520.;
            let body = |ui: &mut egui::Ui, topic: usize| {
                let current = &TOPICS[topic];
                egui::ScrollArea::vertical()
                    .id_salt("mesh_help_body")
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(current.title)
                                .font(theme::medium(14.))
                                .color(theme::TEXT),
                        );
                        widgets::hint(ui, current.lead);
                        ui.add_space(6.);
                        let keys = 168f32.min(ui.available_width() * 0.4);
                        for (caps, text) in current.rows {
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(keys, 22.),
                                    Layout::left_to_right(Align::Center).with_main_wrap(true),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.;
                                        for cap in *caps {
                                            key_cap(ui, cap);
                                        }
                                    },
                                );
                                ui.add(egui::Label::new(RichText::new(*text).size(12.5)).wrap());
                            });
                            let y = ui.cursor().top();
                            ui.painter().hline(
                                ui.max_rect().x_range(),
                                y,
                                Stroke::new(1., Color32::from_rgb(52, 52, 58)),
                            );
                            ui.add_space(4.);
                        }
                        ui.add_space(6.);
                        widgets::callout(ui, false, current.note);
                    });
            };
            if narrow {
                ui.horizontal_wrapped(|ui| {
                    for (i, t) in TOPICS.iter().enumerate() {
                        if ui.selectable_label(i == topic, t.title).clicked() {
                            topic = i;
                        }
                    }
                });
                ui.separator();
                body(ui, topic);
            } else {
                // Fixed rectangles: inside a modal the available height is unbounded, so a
                // vertical separator or a growing column would stretch to the whole screen.
                let (area, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
                let nav = Rect::from_min_size(area.min, Vec2::new(190., height));
                ui.painter().vline(
                    nav.right() + 8.,
                    area.y_range(),
                    Stroke::new(1., theme::CARD_BORDER),
                );
                let content =
                    Rect::from_min_max(egui::pos2(nav.right() + 20., area.top()), area.max);
                let mut right = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(content)
                        .layout(Layout::top_down(Align::Min)),
                );
                body(&mut right, topic);
                let mut left = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(nav)
                        .layout(Layout::top_down(Align::Min)),
                );
                // In a short window the topics scroll instead of running over the footer.
                egui::ScrollArea::vertical()
                    .id_salt("mesh_help_topics")
                    .max_height(height)
                    .show(&mut left, |ui| {
                        for (i, t) in TOPICS.iter().enumerate() {
                            let selected = i == topic;
                            let text = RichText::new(t.title).size(12.5).color(if selected {
                                Color32::WHITE
                            } else {
                                theme::TEXT_MUTED
                            });
                            if ui
                                .add_sized(
                                    [190., 28.],
                                    egui::Button::new(text)
                                        .fill(if selected {
                                            theme::ACCENT_SOFT
                                        } else {
                                            Color32::TRANSPARENT
                                        })
                                        .stroke(Stroke::NONE),
                                )
                                .clicked()
                            {
                                topic = i;
                            }
                        }
                    });
            }
            widgets::dialog_footer(ui, |ui| {
                close |= widgets::secondary_button(ui, "Fechar ajuda").clicked();
            });
        });
        ctx.data_mut(|d| d.insert_temp(id, topic));
        if close || response.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.modeling.help = false;
        }
    }
}
