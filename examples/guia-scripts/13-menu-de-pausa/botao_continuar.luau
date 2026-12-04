--!strict
-- Botão Continuar do menu de pausa: o jogo segue de onde parou.
local Continuar = {}

function Continuar.on_click(self: Object)
    game.resume()
end

return Continuar
