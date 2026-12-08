--!strict
-- Botão Reiniciar do menu de pausa: a cena recomeça como no começo, já sem pausa.
local Reiniciar = {}

function Reiniciar.on_click(self: Object)
    scene.restart()
end

return Reiniciar
