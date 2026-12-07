--!strict
-- O círculo amarelo: dá a Chave a quem encosta nele e some.
local Coletavel = {}

function Coletavel.on_area_enter(self: Object, other: Object)
    if other:has_attribute("Chave") then
        other.attr.Chave = true
        print("Chave coletada: pressione E para abrir a porta.")
        self:destroy()
    end
end

return Coletavel
