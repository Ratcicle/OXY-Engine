local Porta = {}

function Porta.on_start(self: Object)
    self.attr.Aberta = true
    self.animation:play("Abrir")
    audio.play("Porta")
end

return Porta
