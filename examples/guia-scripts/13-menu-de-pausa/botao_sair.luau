--!strict
-- Botão Sair do jogo: para o teste no editor e fecha o jogo exportado.
local Sair = {}

function Sair.on_click(self: Object)
    game.quit()
end

return Sair
