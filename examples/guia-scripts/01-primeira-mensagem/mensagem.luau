--!strict
-- Objeto responsável: cada vez que a ação Mostrar mensagem (K) é pressionada, uma linha vai
-- para o Console. Manter a tecla apertada não repete a mensagem.
local Mensagem = {}

function Mensagem.on_input(self: Object, action: string, phase: string)
    if action == "Mostrar mensagem" and phase == "pressed" then
        print("Minha primeira ação funciona!")
    end
end

return Mensagem
