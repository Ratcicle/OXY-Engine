--!strict
-- Chegada: mede a tentativa desde o começo da cena e guarda o recorde na variável Melhor tempo,
-- com a chave = o nome da cena. O progresso só é salvo quando o recorde melhora.
local Chegada = {}
Chegada.attributes = { Placar = param.object() }
Chegada.state = { inicio = 0 }

function Chegada.on_start(self: Object)
    self.state.inicio = time.now()
    local melhor = vars.get("Melhor tempo", scene.current())
    if melhor > 0 then
        self.attr.Placar.attr.Recorde = time.format(melhor, "mm:ss.cc")
    end
end

function Chegada.on_area_enter(self: Object, other: Object)
    local placar = self.attr.Placar
    local tempo = time.now() - self.state.inicio
    local texto = time.format(tempo, "mm:ss.cc")
    placar.attr.Tempo = texto
    local cena = scene.current()
    local melhor = vars.get("Melhor tempo", cena)
    if melhor == 0 or tempo < melhor then
        vars.set("Melhor tempo", tempo, cena)
        save.write()
        placar.attr.Recorde = texto
    else
        print("Recorde mantido, nada foi salvo. Seu tempo:", texto)
    end
end

return Chegada
