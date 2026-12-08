--!strict
-- Passagem: quem entra na área abre a cena Destino, pelo nome que ela tem no projeto. Renomear
-- a cena pede trocar o nome aqui também; a conferência avisa de uma cena que o projeto não tem.
local Passagem = {}

function Passagem.on_area_enter(self: Object, other: Object)
    scene.change("Destino")
end

return Passagem
