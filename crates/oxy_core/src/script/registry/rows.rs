//! The rows of the API, area by area, and what plain Luau does of the nodes (design §5.5).
use super::{ApiFn, ApiKind, Area, Domain, Imp, NameKind, named, param};
use crate::script::{
    Callback, api, camera, character, game, handles, math, messages, objects, physics, sandbox,
    timers, views,
};

const V07: &str = "0.7.0";

/// Errors of timers shared by `after`, `every`, `sequence` and `schedule`.
const TIMER_ERRORS: &[&str] = &[
    "chamado em outro objeto que não `self`",
    "tempo que não é um número de 0 a 86400 segundos",
    "função criada na hora em vez de uma da tabela do módulo (`M.fechar`)",
    "dado que não é nil, número, texto (até 4.096 bytes), booleano, vetor, objeto nem superfície, \
     ou mais de 16 dados",
    "a fila sem lugar para mais temporizadores: o script para no objeto",
];

/// The names `set_param` and `get_param` take, as a Luau type (`character::PARAMETERS`).
pub(super) const CHARACTER_PARAMETERS: &str = "\"speed\" | \"sprint_speed\" | \"crouch_speed\" | \
     \"gravity\" | \"jump_speed\" | \"ground_acceleration\" | \"ground_braking\" | \
     \"ground_friction\" | \"air_acceleration\" | \"air_projected_limit\" | \"air_resistance\" | \
     \"horizontal_limit\" | \"jump_retention\" | \"landing_retention\" | \"coyote_ms\" | \
     \"jump_buffer_ms\" | \"slide_duration\" | \"slide_friction\" | \"slide_control\" | \
     \"angular_speed\"";

/// What plain Luau does of the node operations no row stands for (design §5.5): the constants,
/// the arithmetic, the comparison, Se / Senão, Sequência and the eight of vectors.
pub static SYNTAX: &[(&str, &str)] = &[
    ("value.number", "Um número escrito no código: `3`, `0.5`."),
    ("value.text", "Um texto escrito no código: `\"Porta\"`."),
    ("value.bool", "`true` e `false`."),
    (
        "math.binary",
        "`a + b`, `a - b`, `a * b`, `a / b`, `a % b` (não negativo com divisor positivo, como o \
         nó), `math.min(a, b)` e `math.max(a, b)`; dividir por zero dá `inf`, que a engine recusa \
         ao gravar.",
    ),
    (
        "math.unary",
        "`math.floor`, `math.ceil`, `math.round` (metades para longe do zero, como o nó), \
         `math.abs`, `math.sign`, `math.sqrt` e, para truncar, `(math.modf(x))`.",
    ),
    ("math.clamp", "`math.clamp(x, min, max)`."),
    ("condition.compare", "`==`, `~=`, `<`, `<=`, `>` e `>=`."),
    ("condition.branch", "`if … then … else … end`."),
    (
        "control.sequence",
        "Uma linha depois da outra, na mesma função.",
    ),
    (
        "value.vector2",
        "`vector.create(x, y, 0)`: um Vetor2 chega aos scripts como vetor com z 0.",
    ),
    ("vector2.make", "`vector.create(x, y, 0)`."),
    ("vector2.parts", "`v.x` e `v.y`."),
    (
        "vector2.math",
        "`a + b`, `a - b`, `a * s`, `vector.magnitude(a)`, `vector.dot(a, b)` e \
         `vmath.normalize_or_zero(a)`.",
    ),
    ("value.vector3", "`vector.create(x, y, z)`."),
    ("vector3.make", "`vector.create(x, y, z)`."),
    ("vector3.parts", "`v.x`, `v.y` e `v.z`."),
    (
        "vector3.math",
        "`a + b`, `a - b`, `a * s`, `vector.magnitude(a)` e `vector.dot(a, b)`; o normalizado com \
         zero seguro é `vmath.normalize_or_zero(a)`.",
    ),
];

/// The API, area by area.
pub static API: &[ApiFn] = &[
    // Events.
    ApiFn {
        name: "on_start",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[],
        returns: "()",
        summary: "A cena começou, ou uma cópia com o script surgiu.",
        doc: "Roda uma vez em cada objeto que anexa o script: no começo da cena, na ordem da \
              cena, depois que todos os objetos dela existem; numa cópia criada durante o jogo, \
              quando ela surge. As variáveis do jogo guardam o valor quando a cena reinicia: \
              zere aqui o que precisa recomeçar.",
        help_en: "Runs once per object when the scene starts (in scene order, once every object \
                  exists) or when a copy with the script appears.",
        errors: &[],
        example: "function M.on_start(self: Object)\n    self.attr.Vida = 3\nend",
        domain: Domain::Owner,
        since: V07,
        nodes: &["event.scene_start"],
        imp: Imp::Callback(Callback::Start),
    },
    ApiFn {
        name: "on_step",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[param("dt", "number", "a duração do passo, 1/60 s")],
        returns: "()",
        summary: "A cada passo de jogo, 60 vezes por segundo.",
        doc: "Não roda com o jogo pausado. Para esperar, use um temporizador (`self:after`) em \
              vez de somar `dt` todo passo.",
        help_en: "Runs every fixed step (1/60 s), not while the game is paused.",
        errors: &[],
        example: "function M.on_step(self: Object, dt: number)\n    self.position += \
                  vector.create(0, 0, 2 * dt)\nend",
        domain: Domain::Owner,
        since: V07,
        nodes: &["event.step"],
        imp: Imp::Callback(Callback::Step),
    },
    ApiFn {
        name: "on_input",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[
            named(
                "action",
                "string",
                NameKind::Action,
                "o nome da ação, como em Projeto > Ações de entrada",
            ),
            param(
                "phase",
                "\"pressed\" | \"released\"",
                "\"pressed\" ao apertar, \"released\" ao soltar",
            ),
        ],
        returns: "()",
        summary: "Uma ação de entrada foi apertada ou solta.",
        doc: "Chega a todos os objetos cujos scripts definem a função.",
        help_en: "An input action was pressed or released: its name as the person gave it and \
                  \"pressed\" or \"released\".",
        errors: &[],
        example: "function M.on_input(self: Object, action: string, phase: string)\n    if action \
                  == \"Pular\" and phase == \"pressed\" then\n        print(\"pulou\")\n    \
                  end\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["event.input"],
        imp: Imp::Callback(Callback::Input),
    },
    ApiFn {
        name: "on_click",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Um clique no objeto ou no botão de interface dele.",
        doc: "O objeto precisa ser clicável: um objeto visual ou um botão de interface.",
        help_en: "A click on the object or on its interface button.",
        errors: &[],
        example: "function M.on_click(self: Object)\n    audio.play(\"Bipe\")\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["event.click"],
        imp: Imp::Callback(Callback::Click),
    },
    ApiFn {
        name: "on_area_enter",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[param("other", "Object", "o objeto que entrou")],
        returns: "()",
        summary: "Outro objeto entrou na área do objeto.",
        doc: "A área é um colisor marcado como área (sensor), e o outro objeto precisa de um \
              colisor também. Qualquer objeto com colisor entra, como uma caixa de física: \
              confira um atributo dele antes de agir.",
        help_en: "Another object entered the object's area (a trigger collider).",
        errors: &[],
        example: "function M.on_area_enter(self: Object, other: Object)\n    if \
                  other:has_attribute(\"Vida\") then\n        other.attr.Vida -= 1\n    \
                  end\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["event.area_enter"],
        imp: Imp::Callback(Callback::AreaEnter),
    },
    ApiFn {
        name: "on_area_exit",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[param("other", "Object", "o objeto que saiu")],
        returns: "()",
        summary: "Outro objeto saiu da área do objeto.",
        doc: "Como `on_area_enter`, na saída.",
        help_en: "Another object left the object's area.",
        errors: &[],
        example: "function M.on_area_exit(self: Object, other: Object)\n    print(other.name, \
                  \"saiu\")\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["event.area_exit"],
        imp: Imp::Callback(Callback::AreaExit),
    },
    ApiFn {
        name: "on_marker",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[
            named("marker", "string", NameKind::Marker, "o nome do marcador"),
            named("clip", "string", NameKind::Clip, "o nome da animação"),
        ],
        returns: "()",
        summary: "Uma animação do objeto passou por um marcador.",
        doc: "Os nomes são os do Estúdio do modelo.",
        help_en: "An animation of the object passed a marker: the marker's and the clip's names.",
        errors: &[],
        example: "function M.on_marker(self: Object, marker: string, clip: string)\n    \
                  print(clip, marker)\nend",
        domain: Domain::Owner,
        since: V07,
        nodes: &["event.animation"],
        imp: Imp::Callback(Callback::Marker),
    },
    ApiFn {
        name: "on_character",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[param(
            "event",
            "CharacterEvent",
            "o que houve (`event.kind`) e os valores do evento",
        )],
        returns: "()",
        summary: "Um evento do personagem 3D do objeto: pulo, pouso e outros.",
        doc: "Só do personagem do próprio objeto: quem quer saber do personagem de outro objeto \
              recebe uma mensagem dele. O evento traz o estado do personagem com os nomes das \
              propriedades de `obj.character` (`own_velocity`, `support_point`); num \"side\", \
              `contact`, `contact_point` e `contact_normal` dizem onde ele encostou. Os nomes \
              antigos (`relative`, `horizontal`, `point`, `normal`) continuam valendo.",
        help_en: "An event of the object's own 3D character: event.kind is jump, land, leave, \
                  surface, posture or side; the other fields carry the character's state under \
                  obj.character's property names (own_velocity, horizontal_velocity, \
                  support_point, support_normal), impact on land, previous_surface on surface, \
                  and contact, contact_point, contact_normal on side. The node's names \
                  (relative, horizontal, point, normal) stay as synonyms.",
        errors: &[],
        example: "function M.on_character(self: Object, event: CharacterEvent)\n    if \
                  event.kind == \"land\" then\n        print(\"pousou\", event.impact)\n    \
                  end\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["event.character"],
        imp: Imp::Callback(Callback::Character),
    },
    ApiFn {
        name: "on_pause",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[param(
            "paused",
            "boolean",
            "true ao pausar, false ao retomar",
        )],
        returns: "()",
        summary: "O jogo entrou ou saiu da pausa dele.",
        doc: "Os temporizadores param com o jogo pausado e voltam a contar quando ele retoma.",
        help_en: "The game was paused (true) or resumed (false).",
        errors: &[],
        example: "function M.on_pause(self: Object, paused: boolean)\n    self.attr.Aviso = if \
                  paused then \"Pausado\" else \"\"\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["event.pause"],
        imp: Imp::Callback(Callback::Pause),
    },
    ApiFn {
        name: "on_message",
        area: Area::Events,
        kind: ApiKind::Callback,
        generics: "",
        params: &[
            param("name", "string", "o nome da mensagem"),
            param("value", "any", "uma cópia do valor mandado; nil sem valor"),
            param("from", "Object", "o objeto que mandou"),
        ],
        returns: "()",
        summary: "Uma mensagem que um objeto mandou com `obj:send`.",
        doc: "Chega na fase seguinte da lógica, depois dos eventos e temporizadores dela, na \
              ordem em que as mensagens foram mandadas. Mandar a um objeto sem `on_message` em \
              nenhum script gera um aviso, uma vez por linha que manda.",
        help_en: "A message another object (or the object itself) sent with obj:send: its name, \
                  a copy of its value and the sender.",
        errors: &[],
        example: "function M.on_message(self: Object, name: string, value: any, from: \
                  Object)\n    print(from.name, name, value)\nend",
        domain: Domain::Message,
        since: V07,
        nodes: &[],
        imp: Imp::Callback(Callback::Message),
    },
    // Objects.
    ApiFn {
        name: "Object.id",
        area: Area::Object,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "string",
        summary: "O ID do objeto: fixo no projeto e, numa cópia feita no jogo, derivado do \
                  original.",
        doc: "Só leitura. Dois objetos podem ter o mesmo nome, nunca o mesmo ID: serve de chave \
              para guardar algo por objeto. Para mostrar um objeto a quem joga, use `name`.",
        help_en: "The object's ID (read only): fixed in the project and, for a copy made in the \
                  game, derived from the original; a key, never shown to players.",
        errors: &["o objeto não existe mais"],
        example: "print(self.name, self.id)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Id),
    },
    ApiFn {
        name: "Object.name",
        area: Area::Object,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "string",
        summary: "O nome do objeto na cena.",
        doc: "Só leitura. `print` e `tostring` mostram um objeto por esse nome. A raiz de uma \
              cópia de `obj:clone` leva \" (cópia)\" no fim do nome, como as do nó Criar cópia \
              de objeto, e o que está nela fica com os nomes do original; as cópias de \
              `scene.spawn_model` ficam com os nomes do modelo.",
        help_en: "The object's name in the scene (read only); the root of an obj:clone copy ends \
                  in \" (cópia)\", while scene.spawn_model copies keep the model's names.",
        errors: &["o objeto não existe mais"],
        example: "print(self.name)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Name),
    },
    ApiFn {
        name: "Object.parent",
        area: Area::Object,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Object?",
        summary: "O pai do objeto na Hierarquia, ou nil num objeto da raiz.",
        doc: "Só leitura. Um script compartilhado por vários objetos alcança o grupo de cada um \
              por aqui, sem uma referência fixa.",
        help_en: "The object's parent in the hierarchy, or nil at the root (read only).",
        errors: &["o objeto não existe mais"],
        example: "local pai = self.parent\nif pai then\n    print(pai.name)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Parent),
    },
    ApiFn {
        name: "Object:children",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[],
        returns: "{ Object }",
        summary: "Os filhos diretos do objeto, na ordem da cena.",
        doc: "Uma lista nova a cada chamada: guardá-la ou mudá-la não muda a cena.",
        help_en: "The object's direct children, in scene order, as a new list.",
        errors: &["o objeto não existe mais"],
        example: "for _, filho in self:children() do\n    print(filho.name)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Method(objects::children),
    },
    ApiFn {
        name: "Object:find_child",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            named("name", "string", NameKind::Object, "o nome do filho"),
            param(
                "deep",
                "boolean?",
                "true procura em tudo o que está abaixo do objeto, não só nos filhos",
            ),
        ],
        returns: "Object?",
        summary: "O primeiro filho com o nome, na ordem da cena, ou nil.",
        doc: "Para quando a ausência é esperada; um filho fixo de um modelo se pega com \
              `get_child`, que dá um erro claro quando ele falta.",
        help_en: "The first child with that name in scene order (with deep, anything below), or \
                  nil.",
        errors: &["o nome não é um texto", "o objeto não existe mais"],
        example: "local alca = self:find_child(\"Maçaneta\")\nif alca then\n    alca.visible = \
                  false\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Method(objects::find_child),
    },
    ApiFn {
        name: "Object:get_child",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            named("name", "string", NameKind::Object, "o nome do filho"),
            param(
                "deep",
                "boolean?",
                "true procura em tudo o que está abaixo do objeto, não só nos filhos",
            ),
        ],
        returns: "Object",
        summary: "O primeiro filho com o nome, na ordem da cena; um erro se não houver.",
        doc: "Como `find_child`, mas o filho é certo: o erro diz o nome mais parecido e os \
              filhos que existem (um filho renomeado quebra o script na linha, e não depois).",
        help_en: "The first child with that name (with deep, anything below); an error naming \
                  the children there are when none has it.",
        errors: &[
            "nenhum filho com o nome (o erro lista os filhos)",
            "o nome não é um texto",
            "o objeto não existe mais",
        ],
        example: "self:get_child(\"Maçaneta\").visible = false",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Method(objects::get_child),
    },
    ApiFn {
        name: "Object:exists",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Diz se o objeto ainda está na cena.",
        doc: "Um objeto removido continua sendo um valor no script (num atributo, na memória ou \
              numa mensagem), mas ler ou escrever nele é um erro; confira antes com `exists`.",
        help_en: "Whether the object is still in the scene.",
        errors: &[],
        example: "if self:exists() then\n    print(\"ainda aqui\")\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::FastMethod(handles::FastMethod::Exists),
    },
    ApiFn {
        name: "Object.visible",
        area: Area::Object,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o objeto aparece: false o esconde, true o mostra.",
        doc: "Como o nó Ativar / desativar componente (Visibilidade). Esconder um grupo esconde \
              o que está nele, mas o `visible` dos filhos continua true; um botão escondido (ou \
              num grupo escondido) não recebe cliques.",
        help_en: "Whether the object shows: false hides it, as action.component visible; a \
                  hidden group hides its children without changing theirs.",
        errors: &[
            "escrever outra coisa que true ou false",
            "o objeto não existe mais",
        ],
        example: "self.visible = false",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.component"],
        imp: Imp::Property(handles::Property::Visible),
    },
    ApiFn {
        name: "Object.logic_enabled",
        area: Area::Object,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se a lógica de nós (o grafo) do objeto roda; os scripts dele seguem.",
        doc: "Como o nó Ativar / desativar componente (Comportamento visual): false para o grafo \
              e descarta as esperas dele; um erro no grafo também o põe em false. Os scripts têm \
              o próprio liga e desliga.",
        help_en: "Whether the object's node graph runs (action.component behavior); its scripts \
                  run either way.",
        errors: &[
            "escrever outra coisa que true ou false",
            "o objeto não existe mais",
        ],
        example: "self.logic_enabled = false",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.component"],
        imp: Imp::Property(handles::Property::LogicEnabled),
    },
    ApiFn {
        name: "Object:has_component",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "kind",
            "\"animation\" | \"area\" | \"camera\" | \"character\" | \"collider\" | \
             \"controller\" | \"platform\" | \"ui\"",
            "o componente: animation (tem animações), area (colisor marcado como área), camera, \
             character (Personagem 3D), collider (colisor 2D ou 3D, área incluída), controller \
             (Movimento 2D), platform (plataforma móvel) ou ui (elemento de interface)",
        )],
        returns: "boolean",
        summary: "Diz se o objeto tem o componente, ligado ou não.",
        doc: "Confira antes de agir sobre outro objeto, como o que entrou numa área: um \
              personagem, uma caixa de física.",
        help_en: "Whether the object has the component (animation, area, camera, character, \
                  collider, controller, platform or ui), on or off.",
        errors: &[
            "um componente que não é um dos da lista (o erro lista os nomes)",
            "o objeto não existe mais",
        ],
        example: "if self:has_component(\"collider\") then\n    print(\"tem colisor\")\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Method(objects::has_component),
    },
    ApiFn {
        name: "Object:destroy",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Tira o objeto e tudo o que está nele da cena, na hora.",
        doc: "Como o nó Remover objeto. Os temporizadores, as mensagens e a memória dele vão \
              junto. `self:destroy()` encerra a chamada em silêncio no próximo uso de `self`; \
              o que vem antes vale.",
        help_en: "Removes the object and everything under it from the scene at once, as \
                  action.remove; self:destroy() ends the call quietly at the next use of self.",
        errors: &["o objeto não existe mais"],
        example: "self:destroy()",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.remove"],
        imp: Imp::Method(objects::destroy),
    },
    ApiFn {
        name: "Object:clone",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "options",
            "SpawnOptions?",
            "`{ offset = v }` ou `{ position = v }`, e `rotation`, `parent` e `attributes`",
        )],
        returns: "Object",
        summary: "Copia o objeto e tudo o que está nele, como está agora, e devolve a cópia.",
        doc: "Como o nó Criar cópia de objeto: a cópia fica no mesmo pai e no mesmo lugar do \
              original (`offset` a desloca nos eixos do pai; `position` a põe num lugar), com os \
              atributos, os scripts e a lógica dele; a memória dos scripts nasce com os valores \
              declarados, e o `on_start` deles roda depois desta chamada. Um clipe com Tocar ao \
              iniciar já toca na cópia, desde o começo: se ele move a cópia, ponha-a no lugar \
              com `position` (onde ela começa o percurso) ou `offset` aqui na chamada, porque \
              escrever `copia.position` depois para com erro. Os IDs da cópia saem deste objeto, deste script e de quantas cópias ele já fez: a mesma partida dá os \
              mesmos IDs.",
        help_en: "Copies the object and its hierarchy as it is now (action.spawn) and returns \
                  the copy; options offset or position, rotation, parent, attributes. The \
                  copy's on_start runs after this call. A clip with play_on_start already \
                  plays on the copy, from its beginning: if it moves the copy, place it with \
                  position (where its way begins) or offset in this call, since writing \
                  copy.position afterwards is an error.",
        errors: &[
            "uma opção desconhecida, offset com position, ou um valor de outro tipo",
            "um atributo em `attributes` que a cópia não tem, ou de outro tipo (nada é criado)",
            "o objeto não existe mais",
        ],
        example: "if self.attr.Vida == 3 then\n    local copia = self:clone({ offset = \
                  vector.create(2, 0, 0) })\n    copia.attr.Vida = 1\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["action.spawn"],
        imp: Imp::Method(objects::clone),
    },
    ApiFn {
        name: "Object:first_hit",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[param("other", "Object", "o objeto atingido")],
        returns: "boolean",
        summary: "true só na primeira vez que `other` é atingido nesta ativação da área do \
                  objeto.",
        doc: "A regra \"Uma vez por ativação\" do nó Aplicar dano, sem o dano: a área conta quem \
              já atingiu até ser desligada e ligada de novo, e os acertos do grafo e dos \
              scripts somam juntos. Em `on_area_enter` e `on_area_exit` da própria área, conta \
              na ativação do evento, como o nó, mesmo que a área tenha desligado depois; fora \
              deles, na ativação de agora, e uma área desligada dá false. O dano vira uma \
              conta: `other.attr.Vida -= 25`.",
        help_en: "True only the first time other is hit in this activation of the object's area \
                  (action.damage's once rule, without the damage); in the area's own \
                  on_area_enter/on_area_exit it counts in that event's activation, and an area \
                  that is off gives false elsewhere.",
        errors: &[
            "o objeto não é uma área (um colisor marcado como área)",
            "other não é um objeto ou não existe mais",
        ],
        example: "function M.on_area_enter(self: Object, other: Object)\n    if \
                  other:has_attribute(\"Vida\") and self:first_hit(other) then\n        \
                  other.attr.Vida -= 1\n    end\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["action.damage"],
        imp: Imp::Method(objects::first_hit),
    },
    ApiFn {
        name: "Object:send",
        area: Area::Object,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param("name", "string", "o nome da mensagem, de 1 a 256 bytes"),
            param(
                "value",
                "any?",
                "o valor, copiado: nil, números, textos, booleanos, vetores, objetos e tabelas \
                 desses valores, até 4 KB",
            ),
        ],
        returns: "()",
        summary: "Manda uma mensagem ao objeto: `on_message` dos scripts dele a recebe.",
        doc: "A mensagem chega na fase seguinte da lógica, como `on_message(self, name, value, \
              from)`. Um script pode mandar até 1.024 mensagens de um objeto por passo, e os \
              scripts da cena, 4.096.",
        help_en: "Sends a message to the object: on_message(self, name, value, from) of its \
                  scripts gets it in the next logic phase, the value copied.",
        errors: &[
            "o alvo não é um objeto ou não existe mais",
            "nome vazio ou com mais de 256 bytes",
            "valor que uma mensagem não leva (função, tabela com metatabela, mais de 4 KB)",
            "mais de 1.024 mensagens do objeto no passo: o script para no objeto",
            "mais de 4.096 mensagens na cena no passo: só esta chamada falha",
        ],
        example: "self:send(\"abrir\", 2)",
        domain: Domain::Message,
        since: V07,
        nodes: &[],
        imp: Imp::Method(messages::send),
    },
    // Scene.
    ApiFn {
        name: "scene.find",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "name",
            "string",
            NameKind::Object,
            "o nome do objeto, como na Hierarquia",
        )],
        returns: "Object?",
        summary: "O primeiro objeto da cena com o nome, na ordem da cena, ou nil.",
        doc: "O nome é o exato, com maiúsculas e espaços. Para apontar um objeto que pode ser \
              renomeado, prefira um atributo Objeto (`param.object()`), escolhido nas \
              Propriedades.",
        help_en: "The first object of the scene with that exact name, in scene order, or nil.",
        errors: &["o nome não é um texto"],
        example: "local porta = scene.find(\"Porta\")\nif porta then\n    print(porta.name)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(objects::scene_find),
    },
    ApiFn {
        name: "scene.get",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "name",
            "string",
            NameKind::Object,
            "o nome do objeto, como na Hierarquia",
        )],
        returns: "Object",
        summary: "O primeiro objeto da cena com o nome; um erro se não houver.",
        doc: "Como `scene.find`, para um objeto que tem de existir: o erro diz o nome mais \
              parecido da cena.",
        help_en: "The first object of the scene with that exact name; an error with the nearest \
                  name when none has it.",
        errors: &[
            "nenhum objeto com o nome (com o nome mais parecido)",
            "o nome não é um texto",
        ],
        example: "scene.get(\"Porta\").attr.Vida = 2",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(objects::scene_get),
    },
    ApiFn {
        name: "scene.find_all",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "name",
            "string",
            NameKind::Object,
            "o nome dos objetos, como na Hierarquia",
        )],
        returns: "{ Object }",
        summary: "Todos os objetos da cena com o nome, na ordem da cena.",
        doc: "Uma lista nova a cada chamada, vazia quando nenhum tem o nome.",
        help_en: "Every object of the scene with that exact name, in scene order.",
        errors: &["o nome não é um texto"],
        example: "for _, porta in scene.find_all(\"Porta\") do\n    porta.attr.Vida = 3\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(objects::scene_find_all),
    },
    ApiFn {
        name: "scene.with_attribute",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "name",
            "string",
            NameKind::Attribute,
            "o nome do atributo",
        )],
        returns: "{ Object }",
        summary: "Todos os objetos da cena que têm o atributo, na ordem da cena.",
        doc: "Um atributo serve de marca: os inimigos de uma onda, os interruptores de uma porta.",
        help_en: "Every object of the scene that has the attribute, in scene order.",
        errors: &["o nome não é um texto"],
        example: "for _, alvo in scene.with_attribute(\"Vida\") do\n    alvo.attr.Vida -= 1\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(objects::scene_with_attribute),
    },
    ApiFn {
        name: "scene.spawn_model",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            named(
                "model",
                "string",
                NameKind::Model,
                "o nome do modelo na Biblioteca, ou o caminho do arquivo dele",
            ),
            param(
                "options",
                "SpawnOptions?",
                "`{ position = v }`, e `rotation`, `parent` e `attributes`",
            ),
        ],
        returns: "Object",
        summary: "Põe uma cópia de um modelo da Biblioteca na cena e devolve a raiz dela.",
        doc: "O nome do modelo vale sem diferenciar maiúsculas; um texto que não é o nome de \
              um modelo vale como o caminho do arquivo dele (`\"Pista/Torre.modelo.json\"`), que \
              muda quando o modelo vai para outra pasta. A cópia, com os nomes que os \
              objetos têm no modelo, vai para a raiz da cena (ou para `parent`), na posição \
              salva no modelo (ou em `position`, nos eixos do pai); o `on_start` dos scripts \
              dela roda depois desta chamada. Um clipe com Tocar ao iniciar já toca na cópia, \
              desde o começo: se ele move a raiz, ponha a cópia no lugar com `position` aqui na \
              chamada, porque escrever `copia.position` depois para com erro. Os IDs saem deste \
              objeto, deste script e de quantas cópias ele já fez, como em `obj:clone`.",
        help_en: "Places a copy of a model of the project (by name, any case, else by its file \
                  as Pista/Torre.modelo.json) in the scene and returns its root; options \
                  position, rotation, parent, attributes. Its on_start runs after this call. A \
                  clip with play_on_start already plays on the copy, from its beginning: if it \
                  moves the root, place the copy with position in this call, since writing \
                  copy.position afterwards is an error.",
        errors: &[
            "um modelo que o projeto não tem (o erro lista os modelos)",
            "um modelo de formas 2D numa cena 3D, ou o contrário",
            "uma opção desconhecida ou um valor de outro tipo",
            "um atributo em `attributes` que a raiz da cópia não tem (nada é criado)",
            "um modelo com uma peça que anexa um script que falta na pasta do projeto (o erro \
             diz a peça e o arquivo; nada é colocado)",
        ],
        example: "local bala = scene.spawn_model(\"Bala\", { position = vector.create(0, 1, 0) \
                  })\nprint(bala.name)",
        domain: Domain::Match,
        since: V07,
        nodes: &[],
        imp: Imp::Function(objects::scene_spawn_model),
    },
    ApiFn {
        name: "scene.current",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "string",
        summary: "O nome da cena que está rodando.",
        doc: "O mesmo nome que `scene.change` recebe.",
        help_en: "The name of the scene running.",
        errors: &[],
        example: "print(scene.current())",
        domain: Domain::Pure,
        since: V07,
        nodes: &["scene.current"],
        imp: Imp::Function(objects::scene_current),
    },
    ApiFn {
        name: "scene.change",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "name",
            "string",
            NameKind::Scene,
            "o nome da cena, como no projeto",
        )],
        returns: "()",
        summary: "Abre outra cena quando a função termina.",
        doc: "O nome vale sem diferenciar maiúsculas. O resto da função ainda roda na cena \
              atual; depois ela fecha, com os temporizadores e as mensagens dela, e a nova \
              começa, como no nó Mudar de cena. Chamar de novo na mesma função troca o destino. \
              As variáveis do jogo continuam.",
        help_en: "Opens another scene (by name, any case) when the function ends; the rest of \
                  the function runs in this one.",
        errors: &[
            "uma cena que o projeto não tem (com o nome mais parecido e a lista)",
            "duas cenas com o mesmo nome",
            "o nome não é um texto",
        ],
        example: "scene.change(\"Menu\")",
        domain: Domain::Authority,
        since: V07,
        nodes: &["action.scene", "value.scene"],
        imp: Imp::Function(objects::scene_change),
    },
    ApiFn {
        name: "scene.restart",
        area: Area::Scene,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Começa a cena atual de novo quando a função termina.",
        doc: "Como `scene.change(scene.current())`. As variáveis do jogo guardam o valor: zere \
              no `on_start` o que precisa recomeçar.",
        help_en: "Starts the current scene again when the function ends; game variables keep \
                  their values.",
        errors: &[],
        example: "if vars.get(\"Pontos\") == 0 then\n    vars.set(\"Pontos\", 1)\n    \
                  scene.restart()\nend",
        domain: Domain::Authority,
        since: V07,
        nodes: &["action.scene", "scene.current"],
        imp: Imp::Function(objects::scene_restart),
    },
    // Transform.
    ApiFn {
        name: "Object.position",
        area: Area::Transform,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A posição do objeto em metros, nos eixos do pai, como as Propriedades mostram.",
        doc: "Escrever move o objeto, como o nó Mover / girar / escalar objeto, e recusa o que \
              ele recusa: um personagem 3D (mova-o pelo personagem) e um objeto que uma \
              animação tocando posiciona.",
        help_en: "The object's position in metres, in its parent's axes, as Properties shows \
                  it; writing moves it.",
        errors: &[
            "escrever outra coisa que um vetor",
            "mover um personagem 3D ou um objeto que uma animação tocando posiciona",
            "o objeto não existe mais",
        ],
        example: "self.position = vector.create(0, 2, 0)",
        domain: Domain::Target,
        since: V07,
        nodes: &["transform.read", "transform.write"],
        imp: Imp::Property(handles::Property::Position),
    },
    ApiFn {
        name: "Object.world_position",
        area: Area::Transform,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A posição do pivô do objeto no mundo, em metros.",
        doc: "Num personagem 3D, a origem dele. Escrever move o objeto como `position`.",
        help_en: "The position of the object's pivot in the world, in metres; writing moves it.",
        errors: &[
            "escrever outra coisa que um vetor",
            "mover um personagem 3D ou um objeto que uma animação tocando posiciona",
            "o objeto não existe mais",
        ],
        example: "print(self.world_position)",
        domain: Domain::Target,
        since: V07,
        nodes: &["transform.read", "transform.write"],
        imp: Imp::Property(handles::Property::WorldPosition),
    },
    ApiFn {
        name: "Object.rotation",
        area: Area::Transform,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A rotação do objeto em graus, nos eixos X, Y e Z do pai, como as Propriedades \
                  mostram.",
        doc: "Escrever gira o objeto, como o nó Mover / girar / escalar objeto, e recusa o que \
              ele recusa. Para girar aos poucos ou combinar giros, use `orientation` e `quat`.",
        help_en: "The object's rotation in degrees about its parent's X, Y and Z, as Properties \
                  shows it; writing turns it.",
        errors: &[
            "escrever outra coisa que um vetor",
            "girar um personagem 3D ou um objeto que uma animação tocando posiciona",
            "o objeto não existe mais",
        ],
        example: "self.rotation = vector.create(0, 90, 0)",
        domain: Domain::Target,
        since: V07,
        nodes: &["transform.read", "transform.write"],
        imp: Imp::Property(handles::Property::Rotation),
    },
    ApiFn {
        name: "Object.orientation",
        area: Area::Transform,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "Quat",
        summary: "A rotação do objeto como quatérnio, nos eixos do pai.",
        doc: "Escrever gira o objeto como `rotation`, com os ângulos mais perto dos de agora. \
              As funções de `quat` combinam e interpolam giros.",
        help_en: "The object's rotation in its parent's axes as a quaternion; writing turns it \
                  as rotation does.",
        errors: &[
            "escrever outra coisa que um quatérnio",
            "girar um personagem 3D ou um objeto que uma animação tocando posiciona",
            "o objeto não existe mais",
        ],
        example: "self.orientation = quat.from_euler(0, 45, 0)",
        domain: Domain::Target,
        since: V07,
        nodes: &["transform.read", "transform.write"],
        imp: Imp::Property(handles::Property::Orientation),
    },
    ApiFn {
        name: "Object.scale",
        area: Area::Transform,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A escala do objeto em X, Y e Z, relativa ao pai, como as Propriedades mostram.",
        doc: "Escrever muda o tamanho, como o nó Mover / girar / escalar objeto: cada eixo fica \
              acima de 0,00001 em valor absoluto.",
        help_en: "The object's scale on X, Y and Z, relative to its parent; writing resizes it.",
        errors: &[
            "escrever outra coisa que um vetor",
            "uma escala que chega a zero",
            "escalar um personagem 3D ou um objeto que uma animação tocando posiciona",
            "o objeto não existe mais",
        ],
        example: "self.scale = vector.create(2, 2, 2)",
        domain: Domain::Target,
        since: V07,
        nodes: &["transform.write"],
        imp: Imp::Property(handles::Property::Scale),
    },
    ApiFn {
        name: "Object.yaw",
        area: Area::Transform,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "number",
        summary: "O giro horizontal do objeto no mundo, em graus: para onde a frente (-Z) aponta.",
        doc: "Só leitura, como o Giro horizontal do nó Ler posição e orientação: 0 olha para -Z e \
              90 para -X. Um personagem 3D gira com o giro do personagem.",
        help_en: "The object's horizontal turn in the world in degrees (read only): where its \
                  front (-Z) points, 0 to -Z and 90 to -X.",
        errors: &["o objeto não existe mais"],
        example: "print(self.yaw)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["transform.read"],
        imp: Imp::Property(handles::Property::Yaw),
    },
    ApiFn {
        name: "Object:jump_to",
        area: Area::Transform,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "position",
            "vector",
            "onde o pivô do objeto fica, no mundo, em metros",
        )],
        returns: "()",
        summary: "Leva o objeto para uma posição do mundo de uma vez, como um salto.",
        doc: "Como escrever `world_position`, mas as plataformas móveis do objeto e do que está \
              nele soltam quem está em cima, sem lançá-lo (o modo Salto do nó Mover / girar / \
              escalar objeto).",
        help_en: "Moves the object's pivot to a world position at once, as a jump: moving \
                  platforms in it drop their riders without launching them.",
        errors: &[
            "a posição não é um vetor",
            "mover um personagem 3D ou um objeto que uma animação tocando posiciona",
            "o objeto não existe mais",
        ],
        example: "self:jump_to(vector.create(0, 5, 0))",
        domain: Domain::Target,
        since: V07,
        nodes: &["transform.write"],
        imp: Imp::Method(objects::jump_to),
    },
    ApiFn {
        name: "Object:to_world_direction",
        area: Area::Transform,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "direction",
            "vector",
            "uma direção nos eixos do objeto, como vector.create(0, 0, -1), a frente",
        )],
        returns: "vector",
        summary: "Uma direção nos eixos do objeto, girada para os eixos do mundo.",
        doc: "Só a rotação conta (a escala e a posição não): a frente do objeto no mundo é \
              `self:to_world_direction(vector.create(0, 0, -1))`.",
        help_en: "A direction in the object's axes turned into the world's (rotation only), as \
                  vector.direction local to world.",
        errors: &["a direção não é um vetor", "o objeto não existe mais"],
        example: "print(self:to_world_direction(vector.create(0, 0, -1)))",
        domain: Domain::Pure,
        since: V07,
        nodes: &["vector.direction"],
        imp: Imp::Method(objects::to_world_direction),
    },
    ApiFn {
        name: "Object:to_local_direction",
        area: Area::Transform,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "direction",
            "vector",
            "uma direção nos eixos do mundo",
        )],
        returns: "vector",
        summary: "Uma direção do mundo, girada para os eixos do objeto.",
        doc: "O contrário de `to_world_direction`: só a rotação conta.",
        help_en: "A world direction turned into the object's axes (rotation only), as \
                  vector.direction world to local.",
        errors: &["a direção não é um vetor", "o objeto não existe mais"],
        example: "print(self:to_local_direction(vector.create(0, 0, -1)))",
        domain: Domain::Pure,
        since: V07,
        nodes: &["vector.direction"],
        imp: Imp::Method(objects::to_local_direction),
    },
    // Math.
    ApiFn {
        name: "vmath.lerp",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("a", "vector", "o vetor de partida"),
            param("b", "vector", "o vetor de chegada"),
            param("t", "number", "0 dá a, 1 dá b; fora disso, além deles"),
        ],
        returns: "vector",
        summary: "O vetor entre `a` e `b` na fração `t`: a + (b - a) * t.",
        doc: "O mesmo que o `vector.lerp` do Luau; `math.lerp` faz o mesmo com números.",
        help_en: "The vector between a and b at fraction t (a + (b - a) * t), as Luau's \
                  vector.lerp.",
        errors: &["a ou b que não é um vetor, t que não é um número"],
        example: "print(vmath.lerp(vector.zero, vector.one, 0.5))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::vmath_lerp),
    },
    ApiFn {
        name: "vmath.distance",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("a", "vector", "um ponto"),
            param("b", "vector", "outro ponto"),
        ],
        returns: "number",
        summary: "A distância entre dois pontos, em metros.",
        doc: "O comprimento de `b - a`, em precisão dupla.",
        help_en: "The distance between two points, in metres.",
        errors: &["a ou b que não é um vetor"],
        example: "print(vmath.distance(self.position, vector.create(0, 0, 0)))",
        domain: Domain::Pure,
        since: V07,
        nodes: &["vector3.math"],
        imp: Imp::Function(math::vmath_distance),
    },
    ApiFn {
        name: "vmath.normalize_or_zero",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("v", "vector", "o vetor")],
        returns: "vector",
        summary: "O vetor com comprimento 1, ou zero quando ele não tem direção.",
        doc: "Como o A normalizado (zero seguro) do nó Operações com Vetor3: um vetor zero dá \
              zero, sem NaN (o `vector.normalize` do Luau dá NaN).",
        help_en: "The vector with length 1, or zero for a zero vector (Luau's vector.normalize \
                  gives NaN).",
        errors: &["v que não é um vetor"],
        example: "print(vmath.normalize_or_zero(vector.create(3, 0, 4)))",
        domain: Domain::Pure,
        since: V07,
        nodes: &["vector3.math"],
        imp: Imp::Function(math::vmath_normalize_or_zero),
    },
    ApiFn {
        name: "vmath.flat",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("v", "vector", "o vetor")],
        returns: "vector",
        summary: "O vetor no chão: o mesmo com y = 0.",
        doc: "Para direções e distâncias no plano, sem a altura.",
        help_en: "The vector with y = 0.",
        errors: &["v que não é um vetor"],
        example: "print(vmath.flat(vector.create(1, 2, 3)))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::vmath_flat),
    },
    ApiFn {
        name: "vmath.yaw_of",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("direction", "vector", "a direção, no mundo")],
        returns: "number",
        summary: "O giro horizontal, em graus, que aponta a frente de um objeto para a direção.",
        doc: "O mesmo giro de `obj.yaw`: 0 olha para -Z e 90 para -X; a altura não conta, e uma \
              direção vertical ou zero dá 0. `obj.rotation = vector.create(0, vmath.yaw_of(d), \
              0)` vira o objeto para `d`.",
        help_en: "The horizontal turn in degrees that points an object's front at a direction, \
                  as obj.yaw reads it (0 for a vertical or zero direction).",
        errors: &["direction que não é um vetor"],
        example: "self.rotation = vector.create(0, vmath.yaw_of(vector.create(-1, 0, 0)), 0)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::vmath_yaw_of),
    },
    ApiFn {
        name: "quat.identity",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "Quat",
        summary: "O quatérnio sem giro.",
        doc: "Um quatérnio nunca muda; feito no topo do script, é uma constante.",
        help_en: "The quaternion with no rotation.",
        errors: &[],
        example: "self.orientation = quat.identity()",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_identity),
    },
    ApiFn {
        name: "quat.from_euler",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("x", "number", "graus em X"),
            param("y", "number", "graus em Y"),
            param("z", "number", "graus em Z"),
        ],
        returns: "Quat",
        summary: "O giro dos ângulos X, Y e Z em graus, na ordem das Propriedades.",
        doc: "`quat.from_euler(0, 90, 0)` é o mesmo giro que `rotation = vector.create(0, 90, \
              0)`.",
        help_en: "The rotation of the X, Y and Z angles in degrees, in Properties' order.",
        errors: &["um ângulo que não é um número"],
        example: "self.orientation = quat.from_euler(0, 90, 0)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_from_euler),
    },
    ApiFn {
        name: "quat.from_axis_angle",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("axis", "vector", "o eixo do giro (qualquer comprimento)"),
            param("degrees", "number", "o ângulo, em graus"),
        ],
        returns: "Quat",
        summary: "O giro de `degrees` graus em volta de um eixo.",
        doc: "Visto da ponta do eixo, um ângulo positivo gira no sentido anti-horário.",
        help_en: "The rotation of degrees about an axis.",
        errors: &[
            "axis que não é um vetor ou é zero",
            "degrees que não é um número",
        ],
        example: "self.orientation = quat.from_axis_angle(vector.create(0, 1, 0), 90)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_from_axis_angle),
    },
    ApiFn {
        name: "quat.look_at",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("forward", "vector", "para onde a frente (-Z) deve olhar"),
            param(
                "up",
                "vector?",
                "para onde o topo (+Y) deve ficar; +Y sem ele",
            ),
        ],
        returns: "Quat",
        summary: "O giro que aponta a frente de um objeto (-Z) para uma direção.",
        doc: "O topo fica o mais perto possível de `up`.",
        help_en: "The rotation that points an object's front (-Z) along forward, its top as \
                  close to up (default +Y) as it gets.",
        errors: &[
            "forward ou up que não é um vetor, forward zero",
            "forward na mesma direção de up",
        ],
        example: "self.orientation = quat.look_at(vector.create(1, 0, 0))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_look_at),
    },
    ApiFn {
        name: "quat.slerp",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("a", "Quat", "o giro de partida"),
            param("b", "Quat", "o giro de chegada"),
            param("t", "number", "0 dá a, 1 dá b"),
        ],
        returns: "Quat",
        summary: "O giro entre `a` e `b` na fração `t`, pelo caminho mais curto.",
        doc: "Para girar aos poucos: chame a cada passo com `t` crescendo.",
        help_en: "The rotation between a and b at fraction t, along the shortest way.",
        errors: &["a ou b que não é um quatérnio, t que não é um número"],
        example: "self.orientation = quat.slerp(quat.identity(), quat.from_euler(0, 90, 0), 0.5)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_slerp),
    },
    ApiFn {
        name: "quat.multiply",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("a", "Quat", "o giro de fora"),
            param("b", "Quat", "o giro aplicado primeiro"),
        ],
        returns: "Quat",
        summary: "O giro `b` seguido do giro `a`.",
        doc: "O operador `a * b` faz o mesmo, mas os tipos do VS Code não o conhecem: com \
              `--!strict`, use a função.",
        help_en: "The rotation b followed by a (also a * b at runtime).",
        errors: &["a ou b que não é um quatérnio"],
        example: "self.orientation = quat.multiply(self.orientation, quat.from_euler(0, 10, 0))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_multiply),
    },
    ApiFn {
        name: "quat.rotate",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("q", "Quat", "o giro"),
            param("v", "vector", "o vetor a girar"),
        ],
        returns: "vector",
        summary: "O vetor `v` girado por `q`.",
        doc: "O operador `q * v` faz o mesmo, mas os tipos do VS Code não o conhecem: com \
              `--!strict`, use a função.",
        help_en: "The vector v turned by q (also q * v at runtime).",
        errors: &["q que não é um quatérnio ou v que não é um vetor"],
        example: "print(quat.rotate(quat.from_euler(0, 90, 0), vector.create(0, 0, -1)))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_rotate),
    },
    ApiFn {
        name: "quat.inverse",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("q", "Quat", "o giro")],
        returns: "Quat",
        summary: "O giro contrário de `q`.",
        doc: "`quat.multiply(quat.inverse(q), q)` não gira nada.",
        help_en: "The rotation opposite to q.",
        errors: &["q que não é um quatérnio"],
        example: "self.orientation = quat.inverse(self.orientation)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_inverse),
    },
    ApiFn {
        name: "quat.to_euler",
        area: Area::Math,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("q", "Quat", "o giro")],
        returns: "vector",
        summary: "Os ângulos X, Y e Z em graus do giro, na ordem das Propriedades.",
        doc: "O contrário de `quat.from_euler`. É o que a memória, os temporizadores e as \
              mensagens guardam de um giro: eles não guardam quatérnios.",
        help_en: "The X, Y and Z angles in degrees of the rotation, in Properties' order.",
        errors: &["q que não é um quatérnio"],
        example: "print(quat.to_euler(self.orientation))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(math::quat_to_euler),
    },
    // Attributes.
    ApiFn {
        name: "Object.attr",
        area: Area::Attributes,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "@attr",
        summary: "Os atributos do objeto, pelo nome.",
        doc: "`obj.attr.Vida` lê o atributo, ou nil quando o objeto não o tem; `obj.attr.Vida = \
              2` escreve um atributo que o objeto tem, com um valor do mesmo tipo. Um Vetor2 lê \
              como vetor com z = 0 e recebe o x e o y de um vetor; um atributo Objeto lê o \
              objeto, e um Superfície, a superfície (com `.name`), ou nil quando vazios, e \
              recebem nil para ficar vazios. Nomes com espaços vão entre colchetes: \
              `obj.attr[\"Ponto de retorno\"]`. Quando a chamada para num erro com nil, o erro \
              diz o último atributo que ela leu como nil.",
        help_en: "The object's attributes by name: reading one it lacks gives nil; writing needs \
                  an attribute it has, with a value of its type.",
        errors: &[
            "escrever num atributo que o objeto não tem (o erro diz como criá-lo)",
            "escrever um valor de outro tipo",
            "escrever infinito ou NaN",
            "o objeto não existe mais",
        ],
        example: "self.attr.Vida -= 1",
        domain: Domain::Target,
        since: V07,
        nodes: &["attribute.get", "attribute.set"],
        imp: Imp::Property(handles::Property::Attr),
    },
    ApiFn {
        name: "Object:has_attribute",
        area: Area::Attributes,
        kind: ApiKind::Method,
        generics: "",
        params: &[named(
            "name",
            "string",
            NameKind::Attribute,
            "o nome do atributo",
        )],
        returns: "boolean",
        summary: "Diz se o objeto tem o atributo.",
        doc: "Confira antes de agir sobre outro objeto, como o que entrou numa área.",
        help_en: "Whether the object has the attribute.",
        errors: &["o nome não é um texto", "o objeto não existe mais"],
        example: "if self:has_attribute(\"Vida\") then\n    print(\"tem vida\")\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::FastMethod(handles::FastMethod::HasAttribute),
    },
    ApiFn {
        name: "attributes",
        area: Area::Attributes,
        kind: ApiKind::Declaration,
        generics: "",
        params: &[],
        returns: "{ [string]: any }",
        summary: "Os atributos que o script espera no objeto, com o valor padrão de cada um.",
        doc: "O tipo sai do padrão: número, texto, booleano ou vetor (Vetor3); para os tipos \
              sem valor literal, `param.object()`, `param.surface(nome?)` e `param.vector2(x, \
              y)`. Anexar o script cria no objeto, no mesmo passo de desfazer, os que ele não \
              tem; um que ele tem com outro tipo fica como está, com um aviso, e dois scripts do \
              objeto que declaram o mesmo nome com tipos diferentes também geram um aviso. Um \
              atributo declarado depois de anexar aparece ao anexar o script de novo, que só \
              cria o que falta (o botão Criar atributos que faltam, nas Propriedades, o Anexar da \
              Biblioteca e o arrastar também; um agente usa o `create_missing_attributes` do \
              `oxy_apply`).",
        help_en: "Module.attributes = {Name = default}: the attributes attach_script gives an \
                  object that lacks them (param.object(), param.surface(name?) and \
                  param.vector2(x, y) for the types with no literal); oxy_apply \
                  create_missing_attributes gives them to objects that already attach it.",
        errors: &[
            "um padrão que não é número, texto, booleano, vetor nem marcador `param`: anexar \
             avisa e não cria nenhum",
            "`param.surface` com o nome de uma superfície que o projeto não tem: anexar avisa e \
             não cria nenhum",
        ],
        example: "M.attributes = { Velocidade = 90, Aviso = \"\", Alvo = param.object(), Piso = \
                  param.surface() }",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Declaration,
    },
    ApiFn {
        name: "param.object",
        area: Area::Attributes,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "Object?",
        summary: "Declara um atributo Objeto, vazio até alguém escolher o objeto.",
        doc: "Em `Modulo.attributes = { Alvo = param.object() }`: anexar cria o atributo vazio, \
              e o objeto se escolhe nas Propriedades (ou com `set_attribute` pelo MCP), o que \
              sobrevive a renomear o objeto. Lido no script, é o objeto ou nil. Em \
              `Modulo.state`, declara um campo de objeto que começa vazio.",
        help_en: "Declares an Object attribute in Module.attributes (or a memory field in \
                  Module.state), empty until one is picked; scripts read the object or nil.",
        errors: &[],
        example: "M.attributes = { Alvo = param.object() }",
        domain: Domain::Pure,
        since: V07,
        nodes: &["value.object"],
        imp: Imp::Function(api::param_object),
    },
    ApiFn {
        name: "param.surface",
        area: Area::Attributes,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "name",
            "string?",
            NameKind::Surface,
            "o nome de uma superfície do projeto; sem ele, a superfície padrão",
        )],
        returns: "Surface?",
        summary: "Declara um atributo Superfície, com a superfície do projeto de nome `name`.",
        doc: "Em `Modulo.attributes = { Piso = param.surface(\"Gelo\") }`: anexar procura a \
              superfície pelo nome (sem diferenciar maiúsculas) e avisa, sem criar nada, quando \
              o projeto não a tem. Lido no script, é a superfície (com `.name`) ou nil para a \
              padrão. Em `Modulo.state`, só `param.surface()`: um campo que começa vazio.",
        help_en: "Declares a Surface attribute in Module.attributes, the project's surface of \
                  that name (none: the default); scripts read the surface or nil.",
        errors: &["um nome que não é um texto"],
        example: "M.attributes = { Piso = param.surface(\"Gelo\") }",
        domain: Domain::Pure,
        since: V07,
        nodes: &["value.surface"],
        imp: Imp::Function(api::param_surface),
    },
    ApiFn {
        name: "param.vector2",
        area: Area::Attributes,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("x", "number", "o x padrão"),
            param("y", "number", "o y padrão"),
        ],
        returns: "vector",
        summary: "Declara um atributo Vetor2 com o valor padrão (x, y).",
        doc: "Em `Modulo.attributes = { Tamanho = param.vector2(1, 1) }`, e num campo de \
              `Modulo.state`. Lido no script, um Vetor2 é um vetor com z = 0; escrito, recebe o x \
              e o y de um vetor.",
        help_en: "Declares a Vector2 attribute in Module.attributes with the default (x, y); \
                  scripts read it as a vector with z 0.",
        errors: &[
            "x ou y que não é um número, ou que um Vetor2 não guarda (infinito, NaN, além de \
             ±3,4e38)",
        ],
        example: "M.attributes = { Tamanho = param.vector2(1, 1) }",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(api::param_vector2),
    },
    // Memory.
    ApiFn {
        name: "state",
        area: Area::Memory,
        kind: ApiKind::Declaration,
        generics: "",
        params: &[],
        returns: "{ [string]: any }",
        summary: "Os campos da memória do script em cada objeto, com o valor inicial de cada um.",
        doc: "Valores: booleano, número, texto, vetor, objeto, superfície e tabelas desses \
              valores, com chaves inteiras ou de texto, até 4 níveis e 1.024 entradas por \
              tabela; até 64 KB por objeto. Um campo precisa de um valor inicial de verdade (um \
              nil some da tabela); um campo de objeto ou de superfície que começa vazio e um \
              Vetor2 se declaram com os marcadores: `alvo = param.object()`, `piso = \
              param.surface()`, `tamanho = param.vector2(1, 1)`.",
        help_en: "Module.state = {field = initial}: the script's memory on each object, kept by \
                  the engine (it outlives a reload), read and written in self.state.",
        errors: &[
            "um valor que a memória não guarda (função, tabela com metatabela, quatérnio, \
             marcador `param` dentro de uma tabela, `param.surface` com nome): o script não \
             carrega",
            "mais de 64 KB: o script não carrega",
        ],
        example: "M.state = { pulos = 0, nomes = {} :: { string }, alvo = param.object() }",
        domain: Domain::Owner,
        since: V07,
        nodes: &[],
        imp: Imp::Declaration,
    },
    ApiFn {
        name: "Object.state",
        area: Area::Memory,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "@state",
        summary: "A memória deste script neste objeto, com os campos de `Modulo.state`.",
        doc: "Só em `self`. Um campo simples (número, texto, booleano, vetor, objeto, \
              superfície) é lido e gravado na engine na hora, conferido na linha; um campo de \
              objeto ou de superfície recebe nil para ficar vazio. Uma tabela é montada na \
              primeira leitura da chamada e gravada de volta quando a chamada termina, com ou \
              sem erro. O primeiro nível não se percorre nem se mede (`pairs`, `#`, \
              `table.clone`): guarde listas num campo.",
        help_en: "This script's memory on the object, the fields Module.state declares (self \
                  only); tables are written back when the call ends.",
        errors: &[
            "o script não declara `Modulo.state`",
            "um campo que `Modulo.state` não declara",
            "um valor de outro tipo que o do campo",
            "a memória de outro objeto: só `self.state` existe",
            "mais de 64 KB no objeto: o script para no objeto",
        ],
        example: "self.state.contagem += 1",
        domain: Domain::Owner,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::State),
    },
    // Timers.
    ApiFn {
        name: "Object:after",
        area: Area::Timers,
        kind: ApiKind::Method,
        generics: "<X...>",
        params: &[
            param("seconds", "number", "segundos de jogo, de 0 a 86400"),
            param(
                "fn",
                "(@self, X...) -> ()",
                "uma função da tabela do módulo, como `M.fechar`",
            ),
            param("...", "X...", "os dados que `fn` recebe depois de `self`"),
        ],
        returns: "number",
        summary: "Chama `fn(self, ...)` depois de `seconds` segundos de jogo.",
        doc: "No mínimo no passo seguinte, como o nó Esperar sem bloquear: os dois, começados no \
              mesmo passo com o mesmo tempo, disparam no mesmo passo. A engine guarda o nome da \
              função e os dados, então o temporizador atravessa a recarga do script. Devolve o \
              número que `cancel` recebe.",
        help_en: "Calls Module.f(self, ...) after that many seconds of game time, at least on the \
                  next step, as control.wait; returns the id cancel takes.",
        errors: TIMER_ERRORS,
        example: "self:after(2, M.fechar)",
        domain: Domain::Owner,
        since: V07,
        nodes: &["control.wait"],
        imp: Imp::Method(timers::after),
    },
    ApiFn {
        name: "Object:every",
        area: Area::Timers,
        kind: ApiKind::Method,
        generics: "<X...>",
        params: &[
            param("seconds", "number", "o intervalo em segundos de jogo"),
            param(
                "fn",
                "(@self, X...) -> ()",
                "uma função da tabela do módulo, como `M.mostrar`",
            ),
            param("...", "X...", "os dados que `fn` recebe depois de `self`"),
        ],
        returns: "number",
        summary: "Chama `fn(self, ...)` a cada `seconds` segundos de jogo, até `cancel`.",
        doc: "A primeira chamada sai depois de `seconds`. As regras de `after` valem aqui.",
        help_en: "Calls Module.f(self, ...) every that many seconds of game time until cancel.",
        errors: TIMER_ERRORS,
        example: "self:every(1, M.mostrar, 1)",
        domain: Domain::Owner,
        since: V07,
        nodes: &["control.wait"],
        imp: Imp::Method(timers::every),
    },
    ApiFn {
        name: "Object:sequence",
        area: Area::Timers,
        kind: ApiKind::Method,
        generics: "<T>",
        params: &[
            param(
                "interval",
                "number",
                "segundos de jogo entre um item e o seguinte",
            ),
            param(
                "fn",
                "(@self, T) -> ()",
                "uma função da tabela do módulo, que recebe cada item",
            ),
            param("items", "{ T }", "a lista de itens, até 1.024"),
        ],
        returns: "number",
        summary: "Chama `fn(self, item)` com cada item da lista, um a cada `interval` segundos.",
        doc: "O item k sai aos (k-1) × `interval` segundos da chamada, como `self:after` \
              chamaria: o primeiro no passo seguinte, como `self:after(0)`, e os outros na grade \
              das esperas do grafo. O estado que precisa valer já neste passo, grave direto \
              antes; o primeiro item o grava de novo, e um efeito dele (um som) sairia duas \
              vezes.",
        help_en: "Calls Module.f(self, item) with item k (k-1) x interval seconds after the \
                  call, the first on the next step.",
        errors: TIMER_ERRORS,
        example: "self:sequence(1, M.mostrar, { 3, 2, 1 })",
        domain: Domain::Owner,
        since: V07,
        nodes: &["control.wait"],
        imp: Imp::Method(timers::sequence),
    },
    ApiFn {
        name: "Object:schedule",
        area: Area::Timers,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "steps",
            "{ Step }",
            "os passos `{ atraso, M.f, dado? }`, até 1.024",
        )],
        returns: "number",
        summary: "Passos com atrasos próprios: `{ {atraso, M.f, dado?}, ... }`.",
        doc: "Cada atraso conta do passo anterior; o primeiro, da chamada, no mínimo o passo \
              seguinte.",
        help_en: "Steps with delays of their own, { {delay, Module.f, data?}, ... }, each delay \
                  counted from the step before.",
        errors: TIMER_ERRORS,
        example: "self:schedule({ { 0.5, M.mostrar, 1 }, { 1, M.fechar } })",
        domain: Domain::Owner,
        since: V07,
        nodes: &["control.wait"],
        imp: Imp::Method(timers::schedule),
    },
    ApiFn {
        name: "Object:cancel",
        area: Area::Timers,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "id",
            "number",
            "o número que `after`, `every`, `sequence` ou `schedule` devolveu",
        )],
        returns: "boolean",
        summary: "Cancela o que falta de um temporizador do objeto; diz se ainda faltava algo.",
        doc: "Vale para os temporizadores de qualquer script do mesmo objeto.",
        help_en: "Cancels what is left of one of the object's timers; whether anything was left.",
        errors: &[
            "chamado em outro objeto que não `self`",
            "o id não é um número",
        ],
        example: "local id = self:after(5, M.fechar)\nself:cancel(id)",
        domain: Domain::Owner,
        since: V07,
        nodes: &[],
        imp: Imp::Method(timers::cancel),
    },
    // Character.
    ApiFn {
        name: "Object.character",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Character",
        summary: "O Personagem 3D do objeto: o estado e os comandos dele.",
        doc: "Só leitura, num objeto com Personagem 3D; num objeto sem ele, é um erro (confira \
              antes com `obj:has_component(\"character\")`). O personagem anda pelos comandos \
              (`move`, `jump`, `teleport`…), não pela `position` do objeto.",
        help_en: "The object's 3D character, its state and commands; an error on an object \
                  without one.",
        errors: &["o objeto não tem Personagem 3D", "o objeto não existe mais"],
        example: "print(self.character.grounded)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Character),
    },
    ApiFn {
        name: "Character.position",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A posição dos pés do personagem no mundo, em metros.",
        doc: "Só leitura, como a Posição de Ler personagem 3D: a origem do corpo, nos pés. Para \
              mover o personagem, use `move`, `set_velocity` ou `teleport`.",
        help_en: "Where the character's feet are in the world, in metres (character.state \
                  position).",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.position)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("position")),
    },
    ApiFn {
        name: "Character.velocity",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A velocidade total do personagem, em m/s, com a do apoio.",
        doc: "Só leitura, como a Velocidade total de Ler personagem 3D: sobre uma plataforma que \
              anda, inclui a velocidade dela.",
        help_en: "The character's total velocity in m/s, its support's included.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.velocity)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("velocity")),
    },
    ApiFn {
        name: "Character.own_velocity",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A velocidade própria do personagem, em m/s: o embalo, sem a do apoio.",
        doc: "Só leitura, como a Velocidade própria de Ler personagem 3D.",
        help_en: "The character's own velocity in m/s, its momentum without its support's.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.own_velocity)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("relative")),
    },
    ApiFn {
        name: "Character.horizontal_velocity",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A velocidade total do personagem no plano, em m/s: a mesma com y = 0.",
        doc: "Só leitura, como a Velocidade horizontal de Ler personagem 3D.",
        help_en: "The character's total velocity with y = 0, in m/s.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.horizontal_velocity)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("horizontal")),
    },
    ApiFn {
        name: "Character.speed",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "number",
        summary: "A rapidez horizontal do personagem, em m/s.",
        doc: "Só leitura, como a Rapidez horizontal de Ler personagem 3D: o comprimento de \
              `horizontal_velocity`.",
        help_en: "The character's horizontal speed in m/s.",
        errors: &["o objeto não existe mais"],
        example: "self.attr.Aviso = string.format(\"%.1f m/s\", self.character.speed)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("speed")),
    },
    ApiFn {
        name: "Character.grounded",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o personagem está no chão, num apoio em que pode ficar em pé.",
        doc: "Só leitura, como No chão de Ler personagem 3D; uma parede não é apoio.",
        help_en: "Whether the character stands on a support it can stand on.",
        errors: &["o objeto não existe mais"],
        example: "if self.character.grounded then\n    print(\"no chão\")\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("grounded")),
    },
    ApiFn {
        name: "Character.rising",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o personagem está no ar, subindo.",
        doc: "Só leitura, como Subindo de Ler personagem 3D.",
        help_en: "Whether the character is in the air, going up.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.rising)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("rising")),
    },
    ApiFn {
        name: "Character.falling",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o personagem está no ar, caindo.",
        doc: "Só leitura, como Caindo de Ler personagem 3D.",
        help_en: "Whether the character is in the air, going down.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.falling)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("falling")),
    },
    ApiFn {
        name: "Character.posture",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "\"standing\" | \"crouched\" | \"sliding\"",
        summary: "A postura do personagem: \"standing\" (em pé), \"crouched\" (agachado) ou \
                  \"sliding\" (deslizando).",
        doc: "Só leitura; muda com `set_posture`. A Postura de Ler personagem 3D é a mesma, em \
              português.",
        help_en: "The character's posture: \"standing\", \"crouched\" or \"sliding\".",
        errors: &["o objeto não existe mais"],
        example: "if self.character.posture == \"crouched\" then\n    print(\"agachado\")\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::Posture),
    },
    ApiFn {
        name: "Character.support",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Object?",
        summary: "O objeto em que o personagem pisa, ou nil no ar.",
        doc: "Só leitura, como Apoio de Ler personagem 3D.",
        help_en: "The object the character stands on, or nil in the air.",
        errors: &["o objeto não existe mais"],
        example: "local chao = self.character.support\nif chao then\n    print(chao.name)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("support")),
    },
    ApiFn {
        name: "Character.surface",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Surface?",
        summary: "A superfície física em que o personagem pisa, ou nil no ar ou na padrão.",
        doc: "Só leitura, como Superfície de Ler personagem 3D: a do apoio, e não a do corpo do \
              personagem (`body_surface`).",
        help_en: "The physical surface the character stands on, or nil (in the air or the \
                  default one).",
        errors: &["o objeto não existe mais"],
        example: "local piso = self.character.surface\nif piso then\n    print(piso.name)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("surface")),
    },
    ApiFn {
        name: "Character.body_surface",
        area: Area::Character,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "Surface?",
        summary: "A superfície física do corpo do personagem, ou nil para a padrão.",
        doc: "Como Ler superfície do colisor e Aplicar superfície ao colisor num Personagem 3D: \
              a do corpo, e não a do chão em que ele pisa (`surface`). Recebe uma superfície (de \
              um atributo Superfície, de um colisor) ou nil; o nome de uma superfície do projeto \
              também serve, mas os tipos do VS Code só conhecem a superfície. Vale só durante a \
              partida.",
        help_en: "The physical surface of the character's body, or nil for the default; takes a \
                  surface, a surface's name or nil (surface.get, surface.apply).",
        errors: &[
            "uma superfície que o projeto não tem",
            "escrever outra coisa que uma superfície, um nome ou nil",
            "o objeto não existe mais",
        ],
        example: "local antes = self.character.body_surface\nself.character.body_surface = \
                  nil\nself.character.body_surface = antes",
        domain: Domain::Target,
        since: V07,
        nodes: &["surface.get", "surface.apply"],
        imp: Imp::Property(handles::Property::Surface),
    },
    ApiFn {
        name: "Character.support_point",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "O ponto de apoio sob os pés, no mundo, em metros; zero no ar.",
        doc: "Só leitura, como Ponto de apoio de Ler personagem 3D.",
        help_en: "The point of support under the feet in the world, in metres; zero in the air.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.support_point)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("point")),
    },
    ApiFn {
        name: "Character.support_normal",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "Para onde o chão sob os pés aponta (a normal do apoio); zero no ar.",
        doc: "Só leitura, como Normal de apoio de Ler personagem 3D: num chão plano, (0, 1, 0).",
        help_en: "The normal of the support under the feet; zero in the air.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.support_normal)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("normal")),
    },
    ApiFn {
        name: "Character.support_velocity",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A velocidade do apoio, em m/s, como a de uma plataforma que anda; zero no ar.",
        doc: "Só leitura, como Velocidade do apoio de Ler personagem 3D.",
        help_en: "The support's velocity in m/s (a moving platform's); zero in the air.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.support_velocity)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("support_velocity")),
    },
    ApiFn {
        name: "Character.movement_blocked",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se algum motivo bloqueia o movimento do personagem.",
        doc: "Só leitura; os motivos vêm de `block`, e `block_reasons(\"movement\")` os lista.",
        help_en: "Whether some reason blocks the character's movement (see block).",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.movement_blocked)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("movement_blocked")),
    },
    ApiFn {
        name: "Character.look_blocked",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se algum motivo bloqueia o olhar do personagem.",
        doc: "Só leitura; os motivos vêm de `block`, e `block_reasons(\"look\")` os lista.",
        help_en: "Whether some reason blocks the character's look (see block).",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.look_blocked)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Property(handles::Property::CharacterState("look_blocked")),
    },
    ApiFn {
        name: "Character.aim",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A direção da mira do personagem no mundo, de comprimento 1, vinda da entrada do \
                  jogo.",
        doc: "Só leitura: o giro e a inclinação do olhar que a entrada deu ao personagem (o \
              mouse, pela câmera que o acompanha), e não a imagem da câmera, que pode estar \
              suavizada ou em transição. Para mirar e atirar, dá o mesmo em toda máquina.",
        help_en: "The character's aim in the world, length 1, from the simulated input's look \
                  (not from the camera's image).",
        errors: &["o objeto não existe mais"],
        example: "local alvo = physics.raycast(self.character.position + vector.create(0, 1.6, \
                  0), self.character.aim, 50, { exclude = self })\nif alvo then\n    \
                  print(alvo.object.name)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Aim),
    },
    ApiFn {
        name: "Character.look",
        area: Area::Character,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "O olhar do personagem em graus: x é o giro (0 olha para -Z, 90 para -X) e y a \
                  inclinação (positiva para cima).",
        doc: "Só leitura; z é 0. É o que `teleport` recebe em `look`: guarde-o com a posição \
              para o jogador voltar a um ponto olhando para o mesmo lado.",
        help_en: "The character's look in degrees: x the turn (0 to -Z), y the pitch; what \
                  teleport takes in look.",
        errors: &["o objeto não existe mais"],
        example: "print(self.character.look)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Look),
    },
    ApiFn {
        name: "Character:block_reasons",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "channel",
            "\"movement\" | \"look\"",
            "\"movement\" (o movimento) ou \"look\" (o olhar)",
        )],
        returns: "{ string }",
        summary: "Os motivos que bloqueiam o movimento ou o olhar do personagem, em ordem.",
        doc: "Uma lista nova a cada chamada, vazia sem bloqueio; os motivos vêm de `block`. Ler \
              personagem 3D dá os mesmos, juntos num texto.",
        help_en: "The reasons that block the character's movement or look, in order.",
        errors: &[
            "um canal que não é movement nem look",
            "o objeto não existe mais",
        ],
        example: "for _, motivo in self.character:block_reasons(\"movement\") do\n    \
                  print(motivo)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.state"],
        imp: Imp::Method(character::block_reasons),
    },
    ApiFn {
        name: "Character:move",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "axis",
            "vector",
            "x para a direita e y para a frente, de comprimento até 1 (z não conta)",
        )],
        returns: "()",
        summary: "Pede ao personagem que ande no próximo passo: x para a direita, y para a frente.",
        doc: "Como Definir intenção para este passo: vale só no próximo passo de movimento, \
              então renove a cada passo (`on_step`); um vetor mais longo que 1 é encurtado. A \
              direção segue a referência do personagem (eixos da cena, do corpo ou da câmera). \
              O pedido vence as teclas naquele passo; `input.movement()` dá o eixo das teclas, e \
              com as ações automáticas desligadas (`set_option`) o personagem só anda assim.",
        help_en: "Asks the character to walk on the next movement step: x right, y forward \
                  (character.intent); renew it every step.",
        errors: &["axis que não é um vetor finito", "o objeto não existe mais"],
        example: "function M.on_step(self: Object)\n    self.character:move(input.movement())\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.intent"],
        imp: Imp::Method(character::intent),
    },
    ApiFn {
        name: "Character:jump",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Pede um pulo ao personagem, como a tecla de pular.",
        doc: "Como Pedir pulo: pula no chão ou logo depois da borda; no ar, o pedido espera pela \
              antecipação do pulo. Vários pedidos no mesmo passo são um pulo só; a altura vem da \
              velocidade de pulo (`get_param(\"jump_speed\")`).",
        help_en: "Asks the character to jump, as the jump key does (character.jump).",
        errors: &["o objeto não existe mais"],
        example: "if self.character.grounded then\n    self.character:jump()\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.jump"],
        imp: Imp::Method(character::jump),
    },
    ApiFn {
        name: "Character:set_posture",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param(
                "kind",
                "\"sprint\" | \"crouch\" | \"slide\"",
                "\"sprint\" (correr), \"crouch\" (agachar) ou \"slide\" (deslizar)",
            ),
            param("on", "boolean", "true liga, false desliga"),
        ],
        returns: "()",
        summary: "Liga ou desliga correr, agachar ou deslizar.",
        doc: "Como Correr / agachar / deslizar, e vale até mudar de novo. Ficar em pé pede espaço \
              acima; deslizar pede o deslize permitido no personagem e embalo, e desligá-lo \
              levanta o personagem se couber.",
        help_en: "Turns sprinting, crouching or sliding on or off (character.posture).",
        errors: &[
            "um comando que não é sprint, crouch nem slide",
            "deslizar num personagem com o deslize desligado",
            "o objeto não existe mais",
        ],
        example: "self.character:set_posture(\"crouch\", true)",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.posture"],
        imp: Imp::Method(character::posture),
    },
    ApiFn {
        name: "Character:add_velocity",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "velocity",
            "vector",
            "a velocidade somada, no mundo, em m/s",
        )],
        returns: "()",
        summary: "Soma uma velocidade em m/s, no mundo, ao embalo do personagem.",
        doc: "Como o modo Adicionar de Adicionar / definir velocidade: preserva o embalo, e para \
              cima tira o personagem do chão. Não é força: `vector.create(0, 8, 0)` é um impulso \
              de 8 m/s para cima.",
        help_en: "Adds a world velocity in m/s to the character's momentum (character.velocity \
                  add).",
        errors: &[
            "velocity que não é um vetor finito",
            "o objeto não existe mais",
        ],
        example: "self.character:add_velocity(vector.create(0, 8, 0))",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.velocity"],
        imp: Imp::Method(character::add_velocity),
    },
    ApiFn {
        name: "Character:set_velocity",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "velocity",
            "vector",
            "a nova velocidade total, no mundo, em m/s",
        )],
        returns: "()",
        summary: "Troca a velocidade total do personagem por esta, em m/s, no mundo.",
        doc: "Como o modo Definir de Adicionar / definir velocidade: o embalo vira o que falta \
              para a velocidade total, contando a do apoio.",
        help_en: "Sets the character's total world velocity in m/s (character.velocity set).",
        errors: &[
            "velocity que não é um vetor finito",
            "o objeto não existe mais",
        ],
        example: "self.character:set_velocity(vector.zero)",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.velocity"],
        imp: Imp::Method(character::set_velocity),
    },
    ApiFn {
        name: "Character:block",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param(
                "channel",
                "\"movement\" | \"look\"",
                "\"movement\" (o movimento) ou \"look\" (o olhar)",
            ),
            param("reason", "string", "o motivo, de 1 a 256 bytes"),
            param("on", "boolean", "true bloqueia, false libera o motivo"),
        ],
        returns: "()",
        summary: "Bloqueia ou libera o movimento ou o olhar do personagem por um motivo.",
        doc: "Como Bloquear / liberar entrada por motivo: os motivos se somam, e liberar um não \
              libera os outros. Não desliga a gravidade, a colisão nem a câmera.",
        help_en: "Blocks or frees the character's movement or look for a reason; reasons add \
                  up (character.block).",
        errors: &[
            "um canal que não é movement nem look",
            "um motivo vazio ou de mais de 256 bytes",
            "o objeto não existe mais",
        ],
        example: "self.character:block(\"movement\", \"diálogo\", true)",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.block"],
        imp: Imp::Method(character::block),
    },
    ApiFn {
        name: "Character:apply_profile",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param(
                "profile",
                "\"direct\" | \"agile\" | \"chained\"",
                "\"direct\" (Direto), \"agile\" (Ágil com embalo) ou \"chained\" (Saltos \
                 encadeados)",
            ),
            param(
                "allow_limit",
                "boolean?",
                "true deixa um limite horizontal novo reduzir o embalo de agora",
            ),
        ],
        returns: "()",
        summary: "Aplica ao personagem um perfil de movimento pronto.",
        doc: "Como Aplicar perfil de movimento, com os valores do botão do editor; o nome antigo \
              `\"parkour\"` vale como `\"agile\"`. Não teleporta nem zera a velocidade; um \
              limite horizontal menor que o embalo de agora é recusado sem `allow_limit`. Vale \
              só durante a partida.",
        help_en: "Applies a ready movement profile: direct, agile (the old parkour) or chained \
                  (character.profile).",
        errors: &[
            "um perfil que não é direct, agile nem chained",
            "um limite horizontal que reduziria o embalo, sem allow_limit",
            "o objeto não existe mais",
        ],
        example: "self.character:apply_profile(\"agile\")",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.profile"],
        imp: Imp::Method(character::profile),
    },
    ApiFn {
        name: "Character:set_param",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param(
                "name",
                CHARACTER_PARAMETERS,
                "o parâmetro, pelo nome que Alterar parâmetro do personagem dá",
            ),
            param("value", "number", "o valor, na unidade do parâmetro"),
            param(
                "allow_limit",
                "boolean?",
                "true deixa um limite horizontal novo reduzir o embalo de agora",
            ),
        ],
        returns: "()",
        summary: "Muda um valor do motor do personagem durante a partida.",
        doc: "Como Alterar parâmetro do personagem: velocidades em m/s (`speed`, `sprint_speed`, \
              `crouch_speed`, `jump_speed`, `air_projected_limit`, `horizontal_limit`), \
              acelerações em m/s² (`gravity`, `ground_acceleration`, `ground_braking`, \
              `air_acceleration`, `slide_control`), atritos e resistência por segundo, \
              conservações de 0 a 1, tolerâncias em milissegundos (`coyote_ms`, \
              `jump_buffer_ms`), o deslize em segundos e o giro em graus por segundo. Um valor \
              que o personagem não aceita é um erro e nada muda. Vale só durante a partida.",
        help_en: "Changes a value of the character's motor during the game, by \
                  character.parameter's names.",
        errors: &[
            "um parâmetro que o personagem não tem (o erro lista os nomes)",
            "um valor que o personagem não aceita",
            "um limite horizontal que reduziria o embalo, sem allow_limit",
            "o objeto não existe mais",
        ],
        example: "self.character:set_param(\"speed\", 3)",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.parameter"],
        imp: Imp::Method(character::set_param),
    },
    ApiFn {
        name: "Character:get_param",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[param(
            "name",
            CHARACTER_PARAMETERS,
            "o parâmetro, como `set_param` o nomeia",
        )],
        returns: "number",
        summary: "Lê um valor do motor do personagem, como está na partida.",
        doc: "Os nomes e as unidades de `set_param`; dá o valor de agora, com o que \
              `set_param` e `apply_profile` mudaram.",
        help_en: "Reads a value of the character's motor as it is in the game.",
        errors: &[
            "um parâmetro que o personagem não tem (o erro lista os nomes)",
            "o objeto não existe mais",
        ],
        example: "print(self.character:get_param(\"jump_speed\"))",
        domain: Domain::Pure,
        since: V07,
        nodes: &["character.parameter"],
        imp: Imp::Method(character::get_param),
    },
    ApiFn {
        name: "Character:set_option",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param(
                "name",
                "\"automatic_input\" | \"slide_enabled\" | \"crouch_toggle\" | \
                 \"automatic_jump\" | \"face_look\"",
                "a opção",
            ),
            param("on", "boolean", "true liga, false desliga"),
        ],
        returns: "()",
        summary: "Liga ou desliga uma opção do personagem durante a partida.",
        doc: "Como Alterar opção do personagem: `automatic_input` (as teclas movem o personagem; \
              desligada, só `move`, `jump` e `set_posture`), `slide_enabled` (deslize permitido), \
              `crouch_toggle` (a tecla de agachar alterna), `automatic_jump` (pular ao segurar) \
              e `face_look` (o corpo vira para o olhar). Vale só durante a partida.",
        help_en: "Turns an option of the character on or off during the game \
                  (character.option).",
        errors: &[
            "uma opção que o personagem não tem (o erro lista os nomes)",
            "o objeto não existe mais",
        ],
        example: "self.character:set_option(\"automatic_input\", false)",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.option"],
        imp: Imp::Method(character::option),
    },
    ApiFn {
        name: "Character:set_yaw",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[param("degrees", "number", "o giro no mundo, em graus")],
        returns: "()",
        summary: "Gira o corpo do personagem para um giro horizontal do mundo, em graus.",
        doc: "Como Definir giro horizontal do personagem: 0 olha para -Z e 90 para -X, como \
              `obj.yaw` lê. Se o corpo girado ocupar um obstáculo, nada muda e é um erro; em \
              primeira pessoa, a câmera que o segue gira junto.",
        help_en: "Turns the character's body to a world yaw in degrees (character.yaw).",
        errors: &[
            "degrees que não é um número finito",
            "o corpo girado ocuparia um obstáculo",
            "o objeto não existe mais",
        ],
        example: "self.character:set_yaw(90)",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.yaw"],
        imp: Imp::Method(character::set_yaw),
    },
    ApiFn {
        name: "Character:teleport",
        area: Area::Character,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param("feet", "vector", "onde os pés ficam, no mundo, em metros"),
            param(
                "options",
                "TeleportOptions?",
                "`{ search = 1, keep_velocity = true, yaw = 90, look = character.look }`",
            ),
        ],
        returns: "(boolean, string?, vector?)",
        summary: "Põe os pés do personagem num ponto do mundo, se houver espaço; devolve ok, o \
                  motivo da recusa e o destino usado.",
        doc: "Como Teleportar com segurança. Opções: `search`, até quantos metros procurar um \
              lugar livre perto (0 a 2; sem ela, um destino ocupado é recusado); \
              `keep_velocity` (sem ela, a velocidade zera); `yaw`, o giro do corpo em graus, e \
              `look`, o olhar como `character.look` o dá (sem eles, ficam como estão). Uma \
              recusa não é erro: `ok` é false, o segundo valor diz por quê e o personagem fica \
              onde estava. Os eventos do trajeto abandonado que ainda não rodaram caem, como no \
              nó.",
        help_en: "Puts the character's feet at a world point if there is room; returns ok, the \
                  refusal reason and the destination used (character.teleport).",
        errors: &[
            "feet que não é um vetor",
            "uma opção desconhecida ou de outro tipo",
            "o objeto não existe mais",
        ],
        example: "local ok, motivo = self.character:teleport(vector.create(0, 2, 0), { search = \
                  1 })\nif not ok then\n    warn(motivo)\nend",
        domain: Domain::Match,
        since: V07,
        nodes: &["character.teleport"],
        imp: Imp::Method(character::teleport),
    },
    // Physics.
    ApiFn {
        name: "Object.collider",
        area: Area::Physics,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Collider",
        summary: "O colisor do objeto: 2D, 3D ou área.",
        doc: "Só leitura, num objeto com colisor ou área; num objeto sem eles, é um erro \
              (confira antes com `obj:has_component(\"collider\")`). O corpo de um Personagem 3D \
              não é um colisor: use `obj.character` (a superfície do corpo é \
              `obj.character.body_surface`).",
        help_en: "The object's collider (2D, 3D or area); an error on an object without one.",
        errors: &[
            "o objeto não tem colisor nem área",
            "o objeto não existe mais",
        ],
        example: "print(self.collider.enabled)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Collider),
    },
    ApiFn {
        name: "Collider.enabled",
        area: Area::Physics,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o colisor (ou a área) está ligado.",
        doc: "Como Ativar / desativar componente (Colisor): desligado, não colide nem sente quem \
              entra. Religar uma área começa uma ativação nova: quem está dentro entra de novo \
              (`on_area_enter`), e `first_hit` recomeça.",
        help_en: "Whether the collider or area is on (action.component collider); turning an \
                  area back on starts a new activation.",
        errors: &[
            "escrever outra coisa que true ou false",
            "o objeto não existe mais",
        ],
        example: "self.collider.enabled = false",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.component"],
        imp: Imp::Property(handles::Property::Enabled),
    },
    ApiFn {
        name: "Collider.is_area",
        area: Area::Physics,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o colisor é uma área (sensor), que sente quem entra sem colidir.",
        doc: "Só leitura, como as Propriedades marcam.",
        help_en: "Whether the collider is an area (a sensor).",
        errors: &["o objeto não existe mais"],
        example: "print(self.collider.is_area)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::IsArea),
    },
    ApiFn {
        name: "Collider.surface",
        area: Area::Physics,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "Surface?",
        summary: "A superfície física do colisor 3D, ou nil para a padrão.",
        doc: "Como Ler superfície do colisor e Aplicar superfície ao colisor: recebe uma \
              superfície (de um atributo Superfície, de outro colisor) ou nil; o nome de uma \
              superfície do projeto também serve, mas os tipos do VS Code só conhecem a \
              superfície. Só um colisor 3D tem superfície; a do corpo de um personagem é \
              `obj.character.body_surface`. Vale só durante a partida.",
        help_en: "The physical surface of the 3D collider, or nil for the default; takes a \
                  surface, a surface's name or nil (surface.get, surface.apply).",
        errors: &[
            "um colisor 2D, que não tem superfície",
            "uma superfície que o projeto não tem",
            "escrever outra coisa que uma superfície, um nome ou nil",
            "o objeto não existe mais",
        ],
        example: "local antes = self.collider.surface\nself.collider.surface = nil\nself.collider.\
                  surface = antes",
        domain: Domain::Target,
        since: V07,
        nodes: &["surface.get", "surface.apply"],
        imp: Imp::Property(handles::Property::Surface),
    },
    ApiFn {
        name: "Object.platform",
        area: Area::Physics,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Platform",
        summary: "A plataforma móvel do objeto.",
        doc: "Só leitura, num objeto com plataforma móvel; num objeto sem ela, é um erro \
              (confira antes com `obj:has_component(\"platform\")`).",
        help_en: "The object's moving platform; an error on an object without one.",
        errors: &[
            "o objeto não tem plataforma móvel",
            "o objeto não existe mais",
        ],
        example: "print(self.platform.enabled)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Platform),
    },
    ApiFn {
        name: "Platform.enabled",
        area: Area::Physics,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se a plataforma móvel leva quem está em cima.",
        doc: "Como Ativar / desativar componente (Plataforma móvel).",
        help_en: "Whether the moving platform carries its riders (action.component platform).",
        errors: &[
            "escrever outra coisa que true ou false",
            "o objeto não existe mais",
        ],
        example: "self.platform.enabled = false",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.component"],
        imp: Imp::Property(handles::Property::Enabled),
    },
    ApiFn {
        name: "Object.controller",
        area: Area::Physics,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Controller",
        summary: "O Movimento 2D do objeto.",
        doc: "Só leitura, num objeto com Movimento 2D; num objeto sem ele, é um erro (confira \
              antes com `obj:has_component(\"controller\")`).",
        help_en: "The object's 2D movement; an error on an object without one.",
        errors: &["o objeto não tem Movimento 2D", "o objeto não existe mais"],
        example: "print(self.controller.enabled)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Controller),
    },
    ApiFn {
        name: "Controller.enabled",
        area: Area::Physics,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o Movimento 2D do objeto obedece às teclas.",
        doc: "Como Ativar / desativar componente (Controlador).",
        help_en: "Whether the object's 2D movement follows the keys (action.component \
                  controller).",
        errors: &[
            "escrever outra coisa que true ou false",
            "o objeto não existe mais",
        ],
        example: "self.controller.enabled = false",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.component"],
        imp: Imp::Property(handles::Property::Enabled),
    },
    ApiFn {
        name: "physics.raycast",
        area: Area::Physics,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param(
                "origin",
                "vector",
                "de onde o raio sai, no mundo, em metros",
            ),
            param(
                "direction",
                "vector",
                "para onde ele vai, no mundo (qualquer comprimento)",
            ),
            param("distance", "number", "até onde ele vai, em metros"),
            param(
                "options",
                "QueryOptions?",
                "`{ exclude = obj, areas = true, mask = { \"Personagens\" } }`",
            ),
        ],
        returns: "(Hit?, string?)",
        summary: "Lança um raio e devolve o primeiro contato, ou nil.",
        doc: "Como Consultar raio. Sem contato, devolve nil; uma consulta recusada (cena 2D, mais \
              de 256 consultas no passo, direção zero) devolve nil e o motivo. Um raio que sai de \
              dentro de um corpo o atinge na distância 0: ponha o objeto em `exclude`. Não move \
              nada.",
        help_en: "Casts a ray and returns the first hit or nil; a refused query returns nil and \
                  the reason (query.ray).",
        errors: &[
            "origin ou direction que não é um vetor, distance que não é um número de 0 ou mais",
            "uma opção desconhecida ou de outro tipo, um grupo de colisão que não existe",
        ],
        example: "local hit = physics.raycast(self.world_position, vector.create(0, -1, 0), 10, \
                  { exclude = self })\nif hit then\n    print(hit.object.name, hit.distance)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &["query.ray"],
        imp: Imp::Function(physics::raycast),
    },
    ApiFn {
        name: "physics.sphere_cast",
        area: Area::Physics,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param(
                "origin",
                "vector",
                "o centro da esfera na partida, no mundo",
            ),
            param("radius", "number", "o raio da esfera, em metros"),
            param("direction", "vector", "para onde ela vai, no mundo"),
            param("distance", "number", "até onde ela vai, em metros"),
            param("options", "QueryOptions?", "as opções de `raycast`"),
        ],
        returns: "(Hit?, string?)",
        summary: "Varre uma esfera e devolve o primeiro contato, ou nil.",
        doc: "Como Varrer esfera, com as regras de `raycast`: uma esfera que já toca algo na \
              partida o atinge na distância 0.",
        help_en: "Sweeps a sphere and returns the first hit or nil (query.sphere).",
        errors: &[
            "um argumento de outro tipo, uma opção desconhecida, um grupo de colisão que \
                   não existe",
        ],
        example: "local hit = physics.sphere_cast(self.world_position, 0.5, vector.create(0, 0, \
                  -1), 5, { exclude = self })\nprint(hit ~= nil)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["query.sphere"],
        imp: Imp::Function(physics::sphere_cast),
    },
    ApiFn {
        name: "physics.capsule_cast",
        area: Area::Physics,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param(
                "origin",
                "vector",
                "o centro da cápsula na partida, no mundo",
            ),
            param("radius", "number", "o raio da cápsula, em metros"),
            param(
                "height",
                "number",
                "a altura total da cápsula em pé, em metros",
            ),
            param("direction", "vector", "para onde ela vai, no mundo"),
            param("distance", "number", "até onde ela vai, em metros"),
            param("options", "QueryOptions?", "as opções de `raycast`"),
        ],
        returns: "(Hit?, string?)",
        summary: "Varre uma cápsula em pé e devolve o primeiro contato, ou nil.",
        doc: "Como Varrer cápsula, com as regras de `raycast`: serve para saber se um corpo do \
              tamanho de um personagem passa por um vão.",
        help_en: "Sweeps a standing capsule and returns the first hit or nil (query.capsule).",
        errors: &[
            "um argumento de outro tipo, uma opção desconhecida, um grupo de colisão que \
                   não existe",
        ],
        example: "local hit = physics.capsule_cast(self.world_position + vector.create(0, 1, 0), \
                  0.3, 1.8, vector.create(0, 0, -1), 2, { exclude = self })\nprint(hit == nil)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["query.capsule"],
        imp: Imp::Function(physics::capsule_cast),
    },
    ApiFn {
        name: "physics.capsule_fits",
        area: Area::Physics,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("position", "vector", "o centro da cápsula, no mundo"),
            param("radius", "number", "o raio da cápsula, em metros"),
            param(
                "height",
                "number",
                "a altura total da cápsula em pé, em metros",
            ),
            param("options", "QueryOptions?", "as opções de `raycast`"),
        ],
        returns: "(boolean, Hit?, string?)",
        summary: "Diz se uma cápsula em pé cabe num lugar, sem mover nada.",
        doc: "Como Testar espaço livre para cápsula: true quando ela não toca nada; senão, \
              false e o contato (a distância é a penetração, negativa). Uma consulta recusada dá \
              false, nil e o motivo.",
        help_en: "Whether a standing capsule fits at a place; false with the contact, or false, \
                  nil and the reason for a refused query (query.space).",
        errors: &[
            "um argumento de outro tipo, uma opção desconhecida, um grupo de colisão que \
                   não existe",
        ],
        example: "local cabe = physics.capsule_fits(self.world_position + vector.create(0, 3, \
                  0), 0.3, 1.8, { exclude = self })\nprint(cabe)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["query.space"],
        imp: Imp::Function(physics::capsule_fits),
    },
    // Animation.
    ApiFn {
        name: "Object.animation",
        area: Area::Animation,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "Animation",
        summary: "As animações (clipes) do objeto.",
        doc: "Só leitura, num objeto com clipes; num objeto sem eles, é um erro (confira antes \
              com `obj:has_component(\"animation\")`).",
        help_en: "The object's animation clips; an error on an object without any.",
        errors: &["o objeto não tem animações", "o objeto não existe mais"],
        example: "print(self.animation.clip)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Animation),
    },
    ApiFn {
        name: "Animation:play",
        area: Area::Animation,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            named(
                "clip",
                "string",
                NameKind::Clip,
                "o nome do clipe, como no Estúdio",
            ),
            param(
                "restart",
                "boolean?",
                "false deixa um clipe que já toca seguir de onde está (padrão: recomeça)",
            ),
        ],
        returns: "()",
        summary: "Toca um clipe do objeto pelo nome.",
        doc: "Como Reproduzir animação: o nome vale sem diferenciar maiúsculas. Os marcadores do \
              clipe chegam a `on_marker`; um objeto que um clipe tocando posiciona não aceita \
              `position` até ele parar. Um clipe com Tocar ao iniciar ligado no Estúdio já \
              começa sozinho, sem script.",
        help_en: "Plays a clip of the object by name, any case (action.animation); restart \
                  false lets a clip already playing go on. A clip with play_on_start (set_clip) \
                  starts with the scene, with no script.",
        errors: &[
            "um clipe que o objeto não tem (o erro lista os clipes)",
            "o objeto não existe mais",
        ],
        example: "self.animation:play(\"Abrir\")",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.animation"],
        imp: Imp::Method(views::animation_play),
    },
    ApiFn {
        name: "Animation.playing",
        area: Area::Animation,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o clipe do objeto está tocando: false pausa onde está, true retoma.",
        doc: "Como Ativar / desativar componente (Animação). Antes de algum clipe tocar, é false \
              e true não faz nada: comece com `play`.",
        help_en: "Whether the object's clip plays: false pauses it where it is, true resumes it \
                  (action.component animation).",
        errors: &[
            "escrever outra coisa que true ou false",
            "o objeto não existe mais",
        ],
        example: "self.animation.playing = false",
        domain: Domain::Target,
        since: V07,
        nodes: &["action.component"],
        imp: Imp::Property(handles::Property::Playing),
    },
    ApiFn {
        name: "Animation.clip",
        area: Area::Animation,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "string?",
        summary: "O nome do clipe que toca (ou que parou), ou nil se nenhum tocou.",
        doc: "Só leitura; um clipe que acabou ou foi pausado continua sendo o clipe, com \
              `playing` false.",
        help_en: "The name of the clip playing (or stopped), or nil when none played.",
        errors: &["o objeto não existe mais"],
        example: "if self.animation.clip == \"Abrir\" then\n    print(\"abrindo\")\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Clip),
    },
    // Camera.
    ApiFn {
        name: "camera.active",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "Object?",
        summary: "A câmera de jogo ativa, ou nil.",
        doc: "A que `camera.activate` escolheu, ou a primeira marcada como ativa na ordem da \
              cena.",
        help_en: "The active game camera, or nil (camera.read camera).",
        errors: &[],
        example: "local ativa = camera.active()\nif ativa then\n    print(ativa.name)\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.read"],
        imp: Imp::Function(camera::active),
    },
    ApiFn {
        name: "camera.look",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "vector",
        summary: "O olhar da câmera ativa em graus: x é o giro (0 olha para -Z) e y a \
                  inclinação.",
        doc: "O da simulação, sem a suavização da imagem; z é 0. Numa câmera Fixa, vem da \
              rotação do objeto câmera.",
        help_en: "The active camera's look in degrees: x turn, y pitch (camera.read look).",
        errors: &["nenhuma câmera ativa, ou o Controle de câmera dela ainda não começou"],
        example: "function M.on_step(self: Object)\n    self.attr.Aviso = tostring(camera.look())\n\
                  end",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.read"],
        imp: Imp::Function(camera::look),
    },
    ApiFn {
        name: "camera.forward",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A direção do olhar da câmera ativa no mundo, de comprimento 1.",
        doc: "A da simulação, como `camera.look`. Para mirar pelo personagem, que vale igual em \
              toda máquina, use `obj.character.aim`.",
        help_en: "The direction the active camera looks, length 1 (camera.read forward).",
        errors: &["nenhuma câmera ativa, ou o Controle de câmera dela ainda não começou"],
        example: "function M.on_step(self: Object)\n    self.attr.Aviso = \
                  tostring(camera.forward())\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.read"],
        imp: Imp::Function(camera::forward),
    },
    ApiFn {
        name: "camera.mode",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "string?",
        summary: "O modo da câmera ativa: \"first_person\", \"third_person\" ou \"fixed\"; nil \
                  sem câmera ativa.",
        doc: "Uma câmera sem Controle de câmera é sempre \"fixed\".",
        help_en: "The active camera's mode: first_person, third_person or fixed; nil without \
                  one (camera.read mode).",
        errors: &[],
        example: "if camera.mode() == \"first_person\" then\n    print(\"primeira pessoa\")\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.read"],
        imp: Imp::Function(camera::mode),
    },
    ApiFn {
        name: "camera.activate",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("camera", "AnyObject", "o objeto com Câmera"),
            param(
                "seconds",
                "number?",
                "a transição, em segundos (padrão 0,25; 0 corta seco)",
            ),
        ],
        returns: "()",
        summary: "Torna uma câmera a câmera de jogo ativa, com uma transição.",
        doc: "Como Ativar câmera de jogo: a câmera mantém o modo e quem acompanha.",
        help_en: "Makes a camera the active game camera, with a transition (camera.activate).",
        errors: &[
            "um objeto sem Câmera",
            "seconds negativo ou que não é um número",
        ],
        example: "camera.activate(self, 0)",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.activate"],
        imp: Imp::Function(camera::activate),
    },
    ApiFn {
        name: "camera.set_mode",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("camera", "AnyObject", "o objeto com Controle de câmera"),
            param(
                "mode",
                "\"first_person\" | \"third_person\" | \"fixed\" | \"fixed_object\"",
                "\"first_person\", \"third_person\", \"fixed\" (parada na vista de agora) ou \
                 \"fixed_object\" (parada no objeto câmera)",
            ),
            param(
                "seconds",
                "number?",
                "a transição, em segundos (padrão 0,25)",
            ),
        ],
        returns: "()",
        summary: "Troca o modo de uma câmera com Controle de câmera.",
        doc: "Como Trocar modo da câmera: `\"fixed\"` para a câmera onde a vista está (mover o \
              objeto câmera depois move a vista), e `\"fixed_object\"` leva a vista ao objeto \
              câmera como ele está.",
        help_en: "Switches the mode of a camera with Controle de câmera (camera.mode).",
        errors: &[
            "um objeto sem Controle de câmera",
            "um modo desconhecido",
            "seconds negativo ou que não é um número",
        ],
        example: "camera.set_mode(self, \"third_person\", 0.5)",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.mode"],
        imp: Imp::Function(camera::set_mode),
    },
    ApiFn {
        name: "camera.follow",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("camera", "AnyObject", "o objeto com Controle de câmera"),
            param("target", "AnyObject", "o objeto que ela passa a acompanhar"),
        ],
        returns: "()",
        summary: "Troca o objeto que uma câmera com Controle de câmera acompanha.",
        doc: "Como Definir personagem acompanhado, normalmente um personagem 3D; a câmera segue \
              no modo em que está. Vale só durante a partida.",
        help_en: "Changes the object a camera with Controle de câmera follows (camera.target).",
        errors: &[
            "um objeto sem Controle de câmera",
            "a própria câmera como alvo",
            "um alvo que não existe mais",
        ],
        example: "local jogador = scene.find(\"Jogador\")\nif jogador then\n    \
                  camera.follow(self, jogador)\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.target"],
        imp: Imp::Function(camera::follow),
    },
    ApiFn {
        name: "camera.look_at",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param(
                "camera",
                "AnyObject",
                "o objeto com Controle de câmera, ativo",
            ),
            param(
                "target",
                "vector | AnyObject",
                "um ponto do mundo, em metros, ou um objeto",
            ),
        ],
        returns: "()",
        summary: "Vira uma câmera para um ponto ou um objeto e a mantém assim, até \
                  `release_look`.",
        doc: "Como Olhar assistido: o mouse não gira a câmera até `camera.release_look`. A \
              câmera precisa estar ativa.",
        help_en: "Turns a camera toward a point or an object and keeps it so until \
                  release_look (camera.look_at).",
        errors: &[
            "um objeto sem Controle de câmera",
            "uma câmera que não está ativa",
            "um alvo que não é vetor nem objeto",
        ],
        example: "function M.on_step(self: Object)\n    camera.look_at(self, vector.create(0, 0, \
                  -10))\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.look_at"],
        imp: Imp::Function(camera::look_at),
    },
    ApiFn {
        name: "camera.release_look",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[param(
            "camera",
            "AnyObject",
            "o objeto com Controle de câmera",
        )],
        returns: "()",
        summary: "Devolve o olhar de uma câmera ao jogador, da vista de agora.",
        doc: "Como Liberar olhar ao jogador, do nó Olhar assistido / liberar olhar.",
        help_en: "Gives a camera's look back to the player (camera.look_at clear).",
        errors: &[
            "um objeto sem Controle de câmera",
            "uma câmera que não está ativa",
        ],
        example: "function M.on_step(self: Object)\n    camera.release_look(self)\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.look_at"],
        imp: Imp::Function(camera::release_look),
    },
    ApiFn {
        name: "camera.set",
        area: Area::Camera,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("camera", "AnyObject", "o objeto com Câmera"),
            param(
                "setting",
                "\"fov\" | \"distance\" | \"shoulder\"",
                "\"fov\" (campo de visão vertical, 10° a 150°), \"distance\" (distância em \
                 terceira pessoa, m) ou \"shoulder\" (deslocamento do ombro, m)",
            ),
            param("value", "number", "o valor, na unidade do ajuste"),
            param(
                "seconds",
                "number?",
                "a suavização, em segundos (padrão 0,15)",
            ),
        ],
        returns: "()",
        summary: "Ajusta o enquadramento de uma câmera: campo de visão, distância ou ombro.",
        doc: "Como Ajustar enquadramento da câmera: a distância e o ombro pedem Controle de \
              câmera, e o campo de visão vale para qualquer câmera. Diante de uma parede, a \
              câmera chega mais perto que a distância pedida.",
        help_en: "Adjusts a camera's framing: fov, distance or shoulder (camera.setting).",
        errors: &[
            "um objeto sem Câmera (ou sem Controle de câmera, para distance e shoulder)",
            "um ajuste desconhecido",
            "um valor que a câmera não aceita",
        ],
        example: "camera.set(self, \"fov\", 75, 0.3)",
        domain: Domain::Local,
        since: V07,
        nodes: &["camera.setting"],
        imp: Imp::Function(camera::set),
    },
    // Interface.
    ApiFn {
        name: "Object.ui",
        area: Area::Interface,
        kind: ApiKind::Property { write: false },
        generics: "",
        params: &[],
        returns: "UiElement",
        summary: "O elemento de interface do objeto: texto, imagem, botão ou barra.",
        doc: "Só leitura, num elemento de interface; num objeto que não é um, é um erro (confira \
              antes com `obj:has_component(\"ui\")`).",
        help_en: "The object's interface element; an error on an object that is none.",
        errors: &[
            "o objeto não é um elemento de interface",
            "o objeto não existe mais",
        ],
        example: "print(self.ui.text)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Ui),
    },
    ApiFn {
        name: "UiElement.text",
        area: Area::Interface,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "string",
        summary: "O texto do elemento; um valor vinculado ainda entra no lugar de `{valor}`.",
        doc: "Escrever troca o texto durante a partida, até 4.096 bytes. Num elemento vinculado \
              a um atributo, o valor dele continua aparecendo em `{valor}` (ou depois do texto, \
              sem a marca); ler dá o texto escrito, sem o valor. Com `time.format`, dispensa um \
              atributo só para o texto.",
        help_en: "The element's text; writing changes it during the game, a bound value still \
                  filling {valor}.",
        errors: &[
            "escrever outra coisa que um texto, ou mais de 4.096 bytes",
            "o objeto não existe mais",
        ],
        example: "self.ui.text = \"Tempo: \" .. time.format(time.now(), \"mm:ss\")",
        domain: Domain::Local,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Text),
    },
    ApiFn {
        name: "UiElement.color",
        area: Area::Interface,
        kind: ApiKind::Property { write: true },
        generics: "",
        params: &[],
        returns: "vector",
        summary: "A cor do elemento: vermelho, verde e azul de 0 a 1, em x, y e z.",
        doc: "Escrever recusa um componente fora de 0 a 1; a opacidade fica como está.",
        help_en: "The element's color, red, green and blue from 0 to 1 as x, y and z; the \
                  opacity stays.",
        errors: &[
            "escrever outra coisa que um vetor, ou um componente fora de 0 a 1",
            "o objeto não existe mais",
        ],
        example: "self.ui.color = vector.create(1, 0.2, 0.2)",
        domain: Domain::Local,
        since: V07,
        nodes: &[],
        imp: Imp::Property(handles::Property::Color),
    },
    // Audio.
    ApiFn {
        name: "audio.play",
        area: Area::Audio,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            named(
                "name",
                "string",
                NameKind::Sound,
                "o nome do som na Biblioteca",
            ),
            param(
                "options",
                "PlayOptions?",
                "`{ volume = 0.5, audience = obj }`",
            ),
        ],
        returns: "()",
        summary: "Toca uma vez o som `name`, pelo nome que ele tem na Biblioteca.",
        doc: "O nome vale também sem diferenciar maiúsculas nem os espaços das pontas. \
              `audience` é aceito desde já, mas só vai escolher quem ouve quando houver rede e \
              vários jogadores: hoje o único jogador ouve todo som.",
        help_en: "Plays a sound of the project once, by its name in the Biblioteca \
                  ({volume?, audience?}; audience changes nothing until there is networking).",
        errors: &[
            "o nome não é um texto",
            "um som que o projeto não tem (o erro lista os sons)",
            "dois sons com o mesmo nome",
            "uma opção que não é volume nem audience, ou um volume que não é número",
            "audience que não é um objeto ou não existe mais",
        ],
        example: "audio.play(\"Bipe\", { volume = 0.5 })",
        domain: Domain::Local,
        since: V07,
        nodes: &["action.sound"],
        imp: Imp::Function(api::audio_play),
    },
    ApiFn {
        name: "audio.loop",
        area: Area::Audio,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            named(
                "name",
                "string",
                NameKind::Sound,
                "o nome do som na Biblioteca",
            ),
            param(
                "options",
                "LoopOptions?",
                "`{ channel = \"effects\", volume = 0.5, fade = 1 }`",
            ),
        ],
        returns: "()",
        summary: "Toca um som em loop, na música ou nos efeitos.",
        doc: "Como Tocar em loop: na música (o padrão), o mesmo som continua ao trocar ou \
              reiniciar a cena, e outro entra com a transição enquanto o anterior sai; nos \
              efeitos, o loop acaba com a cena (até 32, um por som). Pedir um loop que já toca só \
              muda o volume dele. A pausa do jogo congela os efeitos e deixa a música.",
        help_en: "Plays a sound of the project in a loop on music (default) or effects, with \
                  volume and fade (action.sound_loop).",
        errors: &[
            "um som que o projeto não tem (o erro lista os sons)",
            "uma opção desconhecida, um canal que não é music nem effects, fade fora de 0 a 60",
            "mais de 32 loops nos efeitos",
        ],
        example: "audio.loop(\"Bipe\", { channel = \"music\", fade = 1 })",
        domain: Domain::Local,
        since: V07,
        nodes: &["action.sound_loop"],
        imp: Imp::Function(api::audio_loop),
    },
    ApiFn {
        name: "audio.stop",
        area: Area::Audio,
        kind: ApiKind::Function,
        generics: "",
        params: &[param(
            "options",
            "StopOptions?",
            "`{ sound = \"Trilha\", channel = \"music\", fade = 2 }`",
        )],
        returns: "()",
        summary: "Para os loops de um som, ou todos os de um canal.",
        doc: "Como Parar som: sem `sound`, para todos os loops do canal; o canal padrão é \
              \"all\", a música e os efeitos. Parar um som que não toca não faz nada, e os sons \
              de `audio.play` não param: acabam sozinhos.",
        help_en: "Stops the loops of a sound, or every loop of a channel (default all), with a \
                  fade (action.sound_stop).",
        errors: &[
            "um som que o projeto não tem",
            "uma opção desconhecida, um canal que não é music, effects nem all, fade fora de 0 \
             a 60",
        ],
        example: "audio.stop({ channel = \"music\", fade = 2 })",
        domain: Domain::Local,
        since: V07,
        nodes: &["action.sound_stop"],
        imp: Imp::Function(api::audio_stop),
    },
    ApiFn {
        name: "audio.set_volume",
        area: Area::Audio,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param(
                "channel",
                "\"master\" | \"music\" | \"effects\"",
                "\"master\" (geral), \"music\" ou \"effects\"",
            ),
            param("volume", "number", "de 0 a 1"),
        ],
        returns: "()",
        summary: "Muda o volume geral, da música ou dos efeitos, de 0 a 1.",
        doc: "Como Volume do canal: vale para a partida toda, também depois de trocar a cena, e \
              fora de 0 a 1 fica no limite. Cada som toca no volume geral vezes o do canal vezes \
              o dele; para lembrar a escolha, guarde-a numa variável salva entre partidas.",
        help_en: "Sets the master, music or effects volume from 0 to 1 (action.volume).",
        errors: &[
            "um canal que não é master, music nem effects",
            "um volume que não é um número finito",
        ],
        example: "audio.set_volume(\"music\", 0.5)",
        domain: Domain::Local,
        since: V07,
        nodes: &["action.volume"],
        imp: Imp::Function(api::audio_set_volume),
    },
    ApiFn {
        name: "audio.volume",
        area: Area::Audio,
        kind: ApiKind::Function,
        generics: "",
        params: &[param(
            "channel",
            "\"master\" | \"music\" | \"effects\"",
            "\"master\" (geral), \"music\" ou \"effects\"",
        )],
        returns: "number",
        summary: "O volume de agora de um canal, de 0 a 1.",
        doc: "Como Ler volumes: começa em 1 em cada partida e muda só com `audio.set_volume`.",
        help_en: "The current volume of a channel, 0 to 1 (audio.read).",
        errors: &["um canal que não é master, music nem effects"],
        example: "audio.set_volume(\"effects\", math.clamp(audio.volume(\"effects\") + 0.1, 0, \
                  1))",
        domain: Domain::Pure,
        since: V07,
        nodes: &["audio.read"],
        imp: Imp::Function(api::audio_volume),
    },
    // Game.
    ApiFn {
        name: "game.pause",
        area: Area::Game,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Pausa o jogo: o mundo para; a interface, a entrada e a lógica seguem.",
        doc: "Como Pausar / retomar jogo (pausar): `on_pause` roda nos objetos que o ouvem, e \
              `on_step`, os temporizadores, os personagens e as animações param até \
              `game.resume`; cliques, ações de entrada e mensagens seguem chegando. Pausar um \
              jogo já pausado não faz nada.",
        help_en: "Pauses the game: the world stands still while the interface, input and logic \
                  go on (game.pause pause).",
        errors: &[],
        example: "game.pause()",
        domain: Domain::Authority,
        since: V07,
        nodes: &["game.pause"],
        imp: Imp::Function(game::game_pause),
    },
    ApiFn {
        name: "game.resume",
        area: Area::Game,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Retoma o jogo pausado.",
        doc: "Como Pausar / retomar jogo (retomar): `on_pause` roda de novo, com `paused` false. \
              O que a lógica pediu aos personagens durante a pausa cai.",
        help_en: "Resumes the paused game (game.pause resume).",
        errors: &[],
        example: "game.resume()",
        domain: Domain::Authority,
        since: V07,
        nodes: &["game.pause"],
        imp: Imp::Function(game::game_resume),
    },
    ApiFn {
        name: "game.paused",
        area: Area::Game,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se o jogo está pausado.",
        doc: "Como Ler estado do jogo. Alternar a pausa, como o modo Alternar do nó, é \
              `if game.paused() then game.resume() else game.pause() end`.",
        help_en: "Whether the game is paused (game.read).",
        errors: &[],
        example: "if game.paused() then\n    game.resume()\nelse\n    game.pause()\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &["game.read"],
        imp: Imp::Function(game::game_paused),
    },
    ApiFn {
        name: "game.show_cursor",
        area: Area::Game,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Mostra o cursor do mouse e o solta da câmera.",
        doc: "Como Mostrar / esconder cursor (mostrar): o mouse fica livre e visível, para \
              clicar na interface, e o olhar com o mouse para. Uma cena começa com ele escondido.",
        help_en: "Shows the mouse cursor and frees it from the camera (game.cursor show).",
        errors: &[],
        example: "game.show_cursor()",
        domain: Domain::Local,
        since: V07,
        nodes: &["game.cursor"],
        imp: Imp::Function(game::game_show_cursor),
    },
    ApiFn {
        name: "game.hide_cursor",
        area: Area::Game,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Esconde o cursor do mouse e o devolve à câmera.",
        doc: "Como Mostrar / esconder cursor (esconder).",
        help_en: "Hides the mouse cursor and gives the mouse back to the camera (game.cursor \
                  hide).",
        errors: &[],
        example: "game.hide_cursor()",
        domain: Domain::Local,
        since: V07,
        nodes: &["game.cursor"],
        imp: Imp::Function(game::game_hide_cursor),
    },
    ApiFn {
        name: "game.quit",
        area: Area::Game,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Sai do jogo: o jogo exportado fecha e o teste do editor para.",
        doc: "Como Sair do jogo; uma simulação termina. O resto da função ainda roda.",
        help_en: "Quits the game: the exported game closes, the editor test stops (game.quit).",
        errors: &[],
        example: "if self.attr.Vida <= 0 then\n    game.quit()\nend",
        domain: Domain::Local,
        since: V07,
        nodes: &["game.quit"],
        imp: Imp::Function(game::game_quit),
    },
    // Variables and saved progress.
    ApiFn {
        name: "vars.get",
        area: Area::Variables,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            named(
                "name",
                "string",
                NameKind::Variable,
                "o nome da variável do jogo",
            ),
            param(
                "key",
                "string?",
                "a chave, numa variável com um valor por chave",
            ),
        ],
        returns: "any",
        summary: "Lê uma variável do jogo pelo nome.",
        doc: "O nome vale sem diferenciar maiúsculas. Com `key`, o valor daquela chave; numa \
              chave nunca gravada, o valor inicial da variável, como o nó Ler variável do jogo, \
              e nunca nil. Um Vetor2 lê como vetor com z = 0. As variáveis guardam o valor \
              quando a cena reinicia: zere no `on_start` o que precisa recomeçar.",
        help_en: "Reads a game variable by name (any case); a key never written reads the \
                  variable's initial value.",
        errors: &[
            "uma variável que o projeto não tem (com o nome mais próximo e a lista)",
            "nome ou chave que não é texto",
        ],
        example: "print(vars.get(\"Pontos\"))",
        domain: Domain::Pure,
        since: V07,
        nodes: &["variable.get"],
        imp: Imp::Function(api::vars_get),
    },
    ApiFn {
        name: "vars.set",
        area: Area::Variables,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            named(
                "name",
                "string",
                NameKind::Variable,
                "o nome da variável do jogo",
            ),
            param("value", "VarValue", "um valor do tipo da variável"),
            param(
                "key",
                "string?",
                "a chave, numa variável com um valor por chave",
            ),
        ],
        returns: "()",
        summary: "Grava uma variável do jogo pelo nome, com um valor do tipo dela.",
        doc: "Com `key`, grava o valor daquela chave, até 1.024 chaves por variável. Uma \
              variável Vetor2 recebe o x e o y de um vetor.",
        help_en: "Writes a game variable by name with a value of its type; with key, that key's \
                  value.",
        errors: &[
            "uma variável que o projeto não tem (com o nome mais próximo e a lista)",
            "um valor de outro tipo que o da variável",
            "nome ou chave que não é texto, ou chave de mais de 4.096 bytes",
            "mais de 1.024 chaves na variável",
        ],
        example: "vars.set(\"Pontos\", 10)",
        domain: Domain::Scope,
        since: V07,
        nodes: &["variable.set"],
        imp: Imp::Function(api::vars_set),
    },
    ApiFn {
        name: "save.write",
        area: Area::Variables,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Salva o progresso: os valores de agora das variáveis salvas entre partidas.",
        doc: "Como Salvar progresso, com os valores das chaves: a próxima partida começa com \
              eles. As variáveis que não são salvas entre partidas (Projeto > Variáveis do jogo) \
              ficam de fora.",
        help_en: "Saves the progress: the current values of the variables kept between runs \
                  (save.write).",
        errors: &[],
        example: "vars.set(\"Pontos\", 10)\nsave.write()",
        domain: Domain::Player,
        since: V07,
        nodes: &["save.write"],
        imp: Imp::Function(game::save_write),
    },
    ApiFn {
        name: "save.clear",
        area: Area::Variables,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Apaga o progresso salvo e volta as variáveis salvas ao valor inicial.",
        doc: "Como Apagar progresso: as chaves delas também somem.",
        help_en: "Deletes the saved progress and resets the saved variables (save.clear).",
        errors: &[],
        example: "save.clear()",
        domain: Domain::Player,
        since: V07,
        nodes: &["save.clear"],
        imp: Imp::Function(game::save_clear),
    },
    ApiFn {
        name: "save.exists",
        area: Area::Variables,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "boolean",
        summary: "Se há progresso salvo.",
        doc: "Como Ler progresso salvo: o que a partida recebeu ao começar, depois do que \
              `save.write` e `save.clear` fizeram.",
        help_en: "Whether there is saved progress (save.state).",
        errors: &[],
        example: "if save.exists() then\n    print(\"continuar\")\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["save.state"],
        imp: Imp::Function(game::save_exists),
    },
    // Input.
    ApiFn {
        name: "input.pressed",
        area: Area::Input,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "action",
            "string",
            NameKind::Action,
            "o nome da ação, como em Projeto > Ações de entrada",
        )],
        returns: "boolean",
        summary: "Se a ação de entrada foi apertada neste passo.",
        doc: "Como Ler ação de entrada (Pressionada): verdadeiro só no passo em que a tecla \
              desce. Lê sem consumir: outros scripts, o grafo e o personagem veem o mesmo. O \
              nome vale sem diferenciar maiúsculas; um segundo argumento, o jogador, chega com a \
              rede e hoje é um erro.",
        help_en: "Whether the input action was pressed in this step, by its name (input.read \
                  pressed); a player argument comes with networking and several players.",
        errors: &[
            "uma ação que o projeto não tem (o erro lista as ações)",
            "um segundo argumento (o jogador chega com a rede)",
        ],
        example: "function M.on_step(self: Object)\n    if input.pressed(\"Pular\") then\n        \
                  print(\"pulou\")\n    end\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["input.read"],
        imp: Imp::Function(game::input_pressed),
    },
    ApiFn {
        name: "input.held",
        area: Area::Input,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "action",
            "string",
            NameKind::Action,
            "o nome da ação, como em Projeto > Ações de entrada",
        )],
        returns: "boolean",
        summary: "Se a ação de entrada está segura neste passo.",
        doc: "Como Ler ação de entrada (Mantida), com as regras de `input.pressed`.",
        help_en: "Whether the input action is held in this step (input.read held).",
        errors: &[
            "uma ação que o projeto não tem (o erro lista as ações)",
            "um segundo argumento (o jogador chega com a rede)",
        ],
        example: "function M.on_step(self: Object)\n    if input.held(\"Atacar\") then\n        \
                  self.attr.Aviso = \"carregando\"\n    end\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["input.read"],
        imp: Imp::Function(game::input_held),
    },
    ApiFn {
        name: "input.released",
        area: Area::Input,
        kind: ApiKind::Function,
        generics: "",
        params: &[named(
            "action",
            "string",
            NameKind::Action,
            "o nome da ação, como em Projeto > Ações de entrada",
        )],
        returns: "boolean",
        summary: "Se a ação de entrada foi solta neste passo.",
        doc: "Como Ler ação de entrada (Solta): verdadeiro só no passo em que a tecla sobe, com \
              as regras de `input.pressed`.",
        help_en: "Whether the input action was released in this step (input.read released).",
        errors: &[
            "uma ação que o projeto não tem (o erro lista as ações)",
            "um segundo argumento (o jogador chega com a rede)",
        ],
        example: "function M.on_step(self: Object)\n    if input.released(\"Atacar\") then\n        \
                  self.attr.Aviso = \"\"\n    end\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["input.read"],
        imp: Imp::Function(game::input_released),
    },
    ApiFn {
        name: "input.movement",
        area: Area::Input,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "vector",
        summary: "O eixo de movimento deste passo: x para a direita e y para a frente, de \
                  comprimento até 1.",
        doc: "Como Ler eixos de entrada (Movimento), com z 0: as teclas de movimento do \
              Personagem 3D do objeto que roda o script, ou as do projeto (Mover à esquerda, à \
              direita, para frente e para trás) num objeto sem ele. É o que `character:move` \
              recebe.",
        help_en: "The movement axis of this step, x right and y forward, length up to 1, from \
                  the object's character's movement actions (input.axes movement).",
        errors: &["um argumento (o jogador chega com a rede)"],
        example: "function M.on_step(self: Object)\n    local eixo = input.movement()\n    \
                  self.position += vector.create(eixo.x, 0, -eixo.y) * 0.1\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["input.axes"],
        imp: Imp::Function(game::input_movement),
    },
    ApiFn {
        name: "input.look",
        area: Area::Input,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "vector",
        summary: "Quanto o mouse andou neste passo: x para a direita e y para baixo.",
        doc: "Como Ler eixos de entrada (Olhar), com z 0: em unidades do dispositivo, não em \
              graus. Com o cursor à mostra ou o jogo pausado, o olhar fica parado.",
        help_en: "How far the mouse moved in this step, x right and y down, in device units \
                  (input.axes look).",
        errors: &["um argumento (o jogador chega com a rede)"],
        example: "function M.on_step(self: Object)\n    self.attr.Aviso = \
                  tostring(input.look().x)\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["input.axes"],
        imp: Imp::Function(game::input_look),
    },
    ApiFn {
        name: "input.wheel",
        area: Area::Input,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "number",
        summary: "Quanto a roda do mouse girou neste passo, em linhas: positivo para cima.",
        doc: "Como Ler eixos de entrada (Roda).",
        help_en: "How far the mouse wheel turned in this step, in lines, up positive \
                  (input.axes wheel).",
        errors: &["um argumento (o jogador chega com a rede)"],
        example: "function M.on_step(self: Object)\n    if input.wheel() > 0 then\n        \
                  print(\"roda para cima\")\n    end\nend",
        domain: Domain::Player,
        since: V07,
        nodes: &["input.axes"],
        imp: Imp::Function(game::input_wheel),
    },
    // Time and draws.
    ApiFn {
        name: "time.now",
        area: Area::Time,
        kind: ApiKind::Function,
        generics: "",
        params: &[],
        returns: "number",
        summary: "O tempo de jogo, em segundos desde o começo da partida.",
        doc: "Como Ler tempo da simulação: para na pausa do jogo e atravessa o reinício da \
              cena. Guarde momentos (`self.state.pronto_em = time.now() + 0.5`) em vez de somar \
              `dt` a cada passo.",
        help_en: "The game time in seconds since the run started; it stops in the game pause \
                  (time.read).",
        errors: &[],
        example: "self.attr.Aviso = time.format(time.now(), \"mm:ss\")",
        domain: Domain::Pure,
        since: V07,
        nodes: &["time.read"],
        imp: Imp::Function(game::time_now),
    },
    ApiFn {
        name: "time.dt",
        area: Area::Time,
        kind: ApiKind::Constant,
        generics: "",
        params: &[],
        returns: "number",
        summary: "A duração de um passo de jogo, 1/60 s.",
        doc: "Um número, não uma função: o mesmo `dt` que `on_step` recebe, como a Duração do \
              passo de Ler tempo da simulação.",
        help_en: "The length of a game step, 1/60 s (time.read dt).",
        errors: &[],
        example: "self.position += vector.create(0, 0, 2 * time.dt)",
        domain: Domain::Pure,
        since: V07,
        nodes: &["time.read"],
        imp: Imp::Constant(crate::runtime::FIXED_DT as f64),
    },
    ApiFn {
        name: "time.format",
        area: Area::Time,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("seconds", "number", "os segundos"),
            param(
                "format",
                "\"mm:ss\" | \"mm:ss.cc\" | \"m:ss.cc\" | \"ss.cc\" | \"mm:ss.mmm\" | \
                 \"h:mm:ss\"",
                "o formato, como em Formatar tempo",
            ),
        ],
        returns: "string",
        summary: "Escreve segundos como tempo: `time.format(75.5, \"mm:ss.cc\")` dá \"01:15.50\".",
        doc: "Como Formatar tempo: corta (não arredonda) no último dígito do formato, e os \
              minutos passam de 59 sem `h:mm:ss`. Não mexe no mundo: o topo do script pode \
              usá-la.",
        help_en: "Writes seconds as a time text in a fixed format (text.time).",
        errors: &[
            "seconds que não é um número finito",
            "um formato desconhecido (o erro lista os formatos)",
        ],
        example: "self.attr.Aviso = time.format(75.5, \"mm:ss.cc\")",
        domain: Domain::Pure,
        since: V07,
        nodes: &["text.time"],
        imp: Imp::Function(game::time_format),
    },
    ApiFn {
        name: "random.number",
        area: Area::Time,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("min", "number", "o menor valor"),
            param("max", "number", "o maior, que nunca sai (salvo min = max)"),
        ],
        returns: "number",
        summary: "Sorteia um número real de min até max, sem max.",
        doc: "Como Sortear número (Real), da sequência do objeto e do script: outro script ou \
              outro objeto sorteando a mais não muda estes números, e a mesma semente dá os \
              mesmos em toda máquina.",
        help_en: "Draws a real number from min up to max (excluded) from the object's and \
                  script's own sequence (random.number real).",
        errors: &["min ou max que não é um número finito", "min maior que max"],
        example: "self.attr.Vida = random.number(1, 10)",
        domain: Domain::Match,
        since: V07,
        nodes: &["random.number"],
        imp: Imp::Function(game::random_number),
    },
    ApiFn {
        name: "random.integer",
        area: Area::Time,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("min", "number", "o menor inteiro"),
            param("max", "number", "o maior inteiro, que também pode sair"),
        ],
        returns: "number",
        summary: "Sorteia um inteiro de min até max, os dois incluídos.",
        doc: "Como Sortear número (Inteiro), com as regras de `random.number`: `random.integer(1, \
              6)` é um dado.",
        help_en: "Draws a whole number from min to max, both included (random.number integer).",
        errors: &[
            "min ou max que não é um número finito",
            "nenhum inteiro de min a max",
            "min ou max além de 2^53",
        ],
        example: "self.attr.Vida = random.integer(1, 6)",
        domain: Domain::Match,
        since: V07,
        nodes: &["random.number"],
        imp: Imp::Function(game::random_integer),
    },
    ApiFn {
        name: "random.seed",
        area: Area::Time,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("seed", "number", "um inteiro de 0 a 2^53")],
        returns: "()",
        summary: "Troca a semente dos sorteios: todas as sequências recomeçam.",
        doc: "Como Definir semente aleatória: vale para o grafo e para todos os scripts, e a \
              mesma semente repete os mesmos números.",
        help_en: "Sets the seed of the draws; every sequence, graph and scripts, starts over \
                  (random.seed).",
        errors: &["uma semente que não é um inteiro de 0 a 2^53"],
        example: "random.seed(42)",
        domain: Domain::Authority,
        since: V07,
        nodes: &["random.seed"],
        imp: Imp::Function(game::random_seed),
    },
    ApiFn {
        name: "random.stream",
        area: Area::Time,
        kind: ApiKind::Function,
        generics: "",
        params: &[param(
            "name",
            "string",
            "o nome da sequência, de 1 a 256 bytes",
        )],
        returns: "RandomStream",
        summary: "Uma sequência de sorteios com nome, independente da do script.",
        doc: "Os sorteios dela não mudam os de `random.number` nem os de outra sequência: um \
              sorteio a mais nos inimigos não muda as cartas. A sequência é do objeto e do \
              script que sorteiam. Não mexe no mundo: o topo do script pode guardá-la num local.",
        help_en: "A named sequence of draws, apart from the script's own and from any other.",
        errors: &["um nome vazio ou de mais de 256 bytes"],
        example: "local ondas = random.stream(\"ondas\")\nself.attr.Vida = ondas:integer(1, 3)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(game::random_stream),
    },
    ApiFn {
        name: "RandomStream:number",
        area: Area::Time,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param("min", "number", "o menor valor"),
            param("max", "number", "o maior, que nunca sai (salvo min = max)"),
        ],
        returns: "number",
        summary: "Sorteia um número real de min até max, sem max, desta sequência.",
        doc: "Como `random.number`, na sequência de `random.stream`.",
        help_en: "Draws a real number from min up to max (excluded) from this sequence \
                  (random.number real).",
        errors: &["min ou max que não é um número finito", "min maior que max"],
        example: "local cartas = random.stream(\"cartas\")\nprint(cartas:number(0, 1))",
        domain: Domain::Match,
        since: V07,
        nodes: &["random.number"],
        imp: Imp::Method(game::stream_number),
    },
    ApiFn {
        name: "RandomStream:integer",
        area: Area::Time,
        kind: ApiKind::Method,
        generics: "",
        params: &[
            param("min", "number", "o menor inteiro"),
            param("max", "number", "o maior inteiro, que também pode sair"),
        ],
        returns: "number",
        summary: "Sorteia um inteiro de min até max, os dois incluídos, desta sequência.",
        doc: "Como `random.integer`, na sequência de `random.stream`.",
        help_en: "Draws a whole number from min to max, both included, from this sequence \
                  (random.number integer).",
        errors: &[
            "min ou max que não é um número finito",
            "nenhum inteiro de min a max",
        ],
        example: "local cartas = random.stream(\"cartas\")\nprint(cartas:integer(1, 52))",
        domain: Domain::Match,
        since: V07,
        nodes: &["random.number"],
        imp: Imp::Method(game::stream_integer),
    },
    // Diagnostics.
    ApiFn {
        name: "print",
        area: Area::Diagnostics,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("...", "any", "os valores, separados por espaço")],
        returns: "()",
        summary: "Escreve uma linha no Console, com o nome do objeto e a linha do script.",
        doc: "Objetos saem pelo nome e tabelas com o primeiro nível. O `oxy_simulate` e o \
              `oxy_console` trazem as linhas com o arquivo e a linha. Cada arquivo escreve até 50 \
              linhas por passo, somando `print` e `warn` de todos os objetos; as outras são \
              cortadas, e o Console diz quantas no fim do passo. Os erros nunca são cortados.",
        help_en: "Logs a line with the object's name and the script line.",
        errors: &[],
        example: "print(\"vida\", self.attr.Vida)",
        domain: Domain::Local,
        since: V07,
        nodes: &["debug.message"],
        imp: Imp::Function(sandbox::print),
    },
    ApiFn {
        name: "warn",
        area: Area::Diagnostics,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("...", "any", "os valores, separados por espaço")],
        returns: "()",
        summary: "Escreve um aviso no Console, com o nome do objeto e a linha do script.",
        doc: "Como `print`, com \"aviso:\" antes do texto.",
        help_en: "Logs a warning line with the object's name and the script line.",
        errors: &[],
        example: "warn(\"sem alvo\")",
        domain: Domain::Local,
        since: V07,
        nodes: &["debug.message"],
        imp: Imp::Function(sandbox::warn),
    },
    ApiFn {
        name: "error",
        area: Area::Diagnostics,
        kind: ApiKind::Function,
        generics: "",
        params: &[param("message", "string", "o que deu errado")],
        returns: "()",
        summary: "Para a chamada com um erro: a mensagem vai ao Console com o arquivo e a linha.",
        doc: "A função do próprio Luau. Como qualquer erro de script, só aquela chamada para: o \
              que ela fez até ali fica, e o erro aparece uma vez, com um contador. Use para o \
              que nunca deveria acontecer; uma falha esperada (um teleporte sem espaço) se \
              confere pelo que a função devolve.",
        help_en: "Luau's own error: stops the call, logging the message with the file and line.",
        errors: &[],
        example: "if self.attr.Vida < 0 then\n    error(\"Vida negativa em \" .. self.name)\nend",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Luau,
    },
    ApiFn {
        name: "assert",
        area: Area::Diagnostics,
        kind: ApiKind::Function,
        generics: "",
        params: &[
            param("value", "any", "o que deve ser verdadeiro"),
            param("message", "string?", "a mensagem do erro"),
        ],
        returns: "any",
        summary: "Para a chamada com um erro quando o valor é false ou nil; senão, devolve-o.",
        doc: "A função do próprio Luau, com as regras de `error`: `assert(scene.find(\"Porta\"), \
              \"falta a Porta\")` dá a Porta ou para ali.",
        help_en: "Luau's own assert: stops the call when the value is false or nil, else \
                  returns it.",
        errors: &[],
        example: "assert(self.attr.Vida >= 0, \"Vida negativa\")",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Luau,
    },
    // Modules.
    ApiFn {
        name: "require",
        area: Area::Modules,
        kind: ApiKind::Function,
        generics: "",
        params: &[param(
            "path",
            "string",
            "o caminho do arquivo sem `.luau`: `@project/` a partir da pasta do projeto, `./` a \
             partir da pasta deste script, `../` da pasta de cima",
        )],
        returns: "any",
        summary: "Carrega um módulo (outro `.luau` do projeto) e devolve o que ele devolve.",
        doc: "`require(\"@project/Pista/dados\")` lê `Pista/dados.luau` de qualquer script; num \
              script de `Pista/Checkpoints/`, `require(\"../dados\")` lê o mesmo arquivo, e \
              `require(\"./sons\")`, `Pista/Checkpoints/sons.luau`. O caminho nunca sai da pasta \
              do projeto, e o que começa com ponto fica fora dos scripts. Pedido pelos dois \
              caminhos, o módulo é um só: roda na primeira vez que um script o pede, e todos \
              recebem a mesma tabela, travada: ninguém a muda depois. Costuma ficar no topo do \
              script (`local Dados = require(\"@project/Pista/dados\")`), e `@project/` continua \
              certo quando o script muda de pasta. `@native/` fica reservado para os módulos em \
              Rust de um jogo, que ainda não existem.",
        help_en: "Loads a module, another .luau file of the project, by its path without \
                  .luau: @project/ from the project folder, ./ or ../ from this script's folder; \
                  every script gets the same frozen table.",
        errors: &[
            "um caminho que não começa com `@project/`, `./` nem `../`, ou que sai da pasta do \
             projeto",
            "um caminho que termina em `.luau` (tire o `.luau`)",
            "um arquivo que não existe, ou escrito com outras maiúsculas (a mensagem diz o nome \
             certo)",
            "um arquivo que não pode ser script (maior que 1 MB, que não é texto)",
            "um erro no módulo, com o arquivo e a linha dele",
            "um módulo que pede, direta ou indiretamente, o script que o pediu (require \
             circular)",
            "outro apelido com `@`, como `@self` ou os do `.luaurc` (`@native/` está reservado)",
        ],
        example: "local dados = require(\"@project/Pista/dados\")\nprint(dados.custo)",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Function(sandbox::require),
    },
    // Kept for the network.
    ApiFn {
        name: "players",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Os jogadores da partida, quando houver rede.",
        doc: "Hoje há um jogador só, o de quem joga: ler `players` é um erro que diz que ele \
              chega com a rede e vários jogadores.",
        help_en: "The players of the match, once there is networking; an error until then.",
        errors: &["qualquer uso (chega com a rede)"],
        example: "print(pcall(function()\n    return players\nend))",
        domain: Domain::Match,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "Player",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Um jogador da partida, quando houver rede.",
        doc: "O nome fica guardado para o tipo e a tabela dos jogadores; hoje, ler `Player` é \
              um erro que diz que ele chega com a rede e vários jogadores.",
        help_en: "A player of the match, once there is networking; an error until then.",
        errors: &["qualquer uso (chega com a rede)"],
        example: "print(pcall(function()\n    return Player\nend))",
        domain: Domain::Match,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "session",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[],
        returns: "()",
        summary: "A sessão da partida, quando houver rede.",
        doc: "Ainda não há rede: ler `session` é um erro que diz que ela chega com a rede e \
              vários jogadores.",
        help_en: "The network session, once there is networking; an error until then.",
        errors: &["qualquer uso (chega com a rede)"],
        example: "print(pcall(function()\n    return session\nend))",
        domain: Domain::Match,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "game.online",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Se a partida é online, quando houver rede.",
        doc: "Hoje toda partida é local: ler `game.online` é um erro que diz que ele chega com \
              a rede e vários jogadores.",
        help_en: "Whether the match is online, once there is networking; an error until then.",
        errors: &["qualquer uso (chega com a rede)"],
        example: "print(pcall(function()\n    return game.online\nend))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "game.is_host",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Se esta máquina hospeda a partida, quando houver rede.",
        doc: "Ler `game.is_host` hoje é um erro que diz que ele chega com a rede e vários \
              jogadores.",
        help_en: "Whether this machine hosts the match, once there is networking; an error until \
                  then.",
        errors: &["qualquer uso (chega com a rede)"],
        example: "print(pcall(function()\n    return game.is_host\nend))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "game.is_server",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[],
        returns: "()",
        summary: "Se o script roda na autoridade da partida, quando houver rede.",
        doc: "Ler `game.is_server` hoje é um erro que diz que ele chega com a rede e vários \
              jogadores.",
        help_en: "Whether the script runs on the match's authority, once there is networking; an \
                  error until then.",
        errors: &["qualquer uso (chega com a rede)"],
        example: "print(pcall(function()\n    return game.is_server\nend))",
        domain: Domain::Pure,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "on_request",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[
            param("player", "any", "o jogador que pede"),
            param("name", "string", "o nome do pedido"),
            param("value", "any", "o valor do pedido"),
        ],
        returns: "()",
        summary: "Um jogador pediu algo à partida, quando houver rede.",
        doc: "Com a rede, uma mensagem de um script local para a partida chega aqui. A engine \
              ainda não chama esta função, e a conferência avisa.",
        help_en: "A player's request to the match, once there is networking; never called until \
                  then, with a warning.",
        errors: &[],
        example: "function M.on_request(self: Object, player: any, name: string, value: any)\n    \
                  print(name)\nend",
        domain: Domain::Authority,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "on_player_join",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[param("player", "any", "o jogador que entrou")],
        returns: "()",
        summary: "Um jogador entrou na partida, quando houver rede.",
        doc: "A engine ainda não chama esta função, e a conferência avisa.",
        help_en: "A player joined the match, once there is networking; never called until then, \
                  with a warning.",
        errors: &[],
        example: "function M.on_player_join(self: Object, player: any)\n    print(\"entrou\")\nend",
        domain: Domain::Authority,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
    ApiFn {
        name: "on_player_leave",
        area: Area::Reserved,
        kind: ApiKind::Reserved,
        generics: "",
        params: &[param("player", "any", "o jogador que saiu")],
        returns: "()",
        summary: "Um jogador saiu da partida, quando houver rede.",
        doc: "A engine ainda não chama esta função, e a conferência avisa.",
        help_en: "A player left the match, once there is networking; never called until then, \
                  with a warning.",
        errors: &[],
        example: "function M.on_player_leave(self: Object, player: any)\n    print(\"saiu\")\nend",
        domain: Domain::Authority,
        since: V07,
        nodes: &[],
        imp: Imp::Reserved,
    },
];
