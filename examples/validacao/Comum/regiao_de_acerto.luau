--!strict
-- Região de acerto: tira o Dano da Vida de quem entra, uma vez por golpe, e toca o impacto.
-- O que não tem Vida, como a porta, não sofre nada.
local Acerto = {}
Acerto.attributes = { Dano = 25 }

function Acerto.on_area_enter(self: Object, other: Object)
    if other:has_attribute("Vida") and self:first_hit(other) then
        other.attr.Vida = math.max(other.attr.Vida - self.attr.Dano, 0)
        audio.play("Impacto sintetizado local", { volume = 0.25 })
    end
end

return Acerto
