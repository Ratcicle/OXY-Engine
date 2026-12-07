--!strict
-- A porta: a ação Interagir a abre quando o Personagem tem a Chave. Aberta, ela perde o colisor
-- e some.
local Porta = {}
Porta.attributes = { Personagem = param.object() }

function Porta.on_input(self: Object, action: string, phase: string)
    if action ~= "Interagir" or phase ~= "pressed" then
        return
    end
    if self.attr.Personagem.attr.Chave then
        self.collider.enabled = false
        self.visible = false
    else
        print("A porta precisa da chave amarela.")
    end
end

return Porta
