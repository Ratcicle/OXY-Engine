--!strict
-- Menu de pausa: aparece quando o jogo pausa (Esc) e some quando ele retoma. Os filhos do grupo,
-- o fundo, o título e os botões, aparecem e somem com ele.
local Menu = {}

function Menu.on_pause(self: Object, paused: boolean)
    self.visible = paused
end

return Menu
