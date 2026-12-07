--!strict
-- A carta: o clique gasta o Custo da Energia do Estado e tira o Dano da Vida do Alvo. Sem
-- energia, nada muda e o Console explica.
local Carta = {}
Carta.attributes = { Custo = 1, Dano = 25, Estado = param.object(), Alvo = param.object() }

function Carta.on_click(self: Object)
    local estado = self.attr.Estado
    if estado.attr.Energia < self.attr.Custo then
        print("Energia insuficiente; o custo e o dano são atributos editáveis da carta.")
        return
    end
    estado.attr.Energia -= self.attr.Custo
    local alvo = self.attr.Alvo
    alvo.attr.Vida = math.max(alvo.attr.Vida - self.attr.Dano, 0)
end

return Carta
