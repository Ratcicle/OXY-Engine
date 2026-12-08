--!strict
-- Quem ataca, na Sala 2D e na Oficina 3D: a ação Atacar toca a animação Ataque, e o marcador
-- Impacto dela liga a região de acerto por um instante.
local Ataque = {}
Ataque.attributes = { ["Região de acerto"] = param.object() }
local ABERTA = 0.1 -- segundos com a região ligada

function Ataque.on_input(self: Object, action: string, phase: string)
    if action == "Atacar" and phase == "pressed" then
        self.animation:play("Ataque", false) -- um golpe de cada vez
    end
end

function Ataque.on_marker(self: Object, marker: string)
    if marker == "Impacto" then
        self.attr["Região de acerto"].collider.enabled = true
        self:after(ABERTA, Ataque.fechar)
    end
end

function Ataque.fechar(self: Object)
    self.attr["Região de acerto"].collider.enabled = false
end

return Ataque
