//! The parameters and the options of a character's motor, by name.
use super::*;
const UNKNOWN_PARAMETER: &str = "Parâmetro do personagem desconhecido";
/// The field of the character's motor `parameter` names, as `set_parameter` takes
/// them.
fn parameter_field<'a>(c: &'a mut CharacterConfig, parameter: &str) -> Option<&'a mut f32> {
    Some(match parameter {
        "speed" => &mut c.speed,
        "sprint_speed" => &mut c.sprint_speed,
        "crouch_speed" => &mut c.crouch_speed,
        "gravity" => &mut c.gravity,
        "jump_speed" => &mut c.jump_speed,
        "ground_acceleration" => &mut c.ground_acceleration,
        "ground_braking" => &mut c.ground_braking,
        "ground_friction" => &mut c.ground_friction,
        "air_acceleration" => &mut c.air_acceleration,
        "air_projected_limit" => &mut c.air_projected_limit,
        "air_resistance" => &mut c.air_resistance,
        "horizontal_limit" => &mut c.horizontal_limit,
        "jump_retention" => &mut c.jump_retention,
        "landing_retention" => &mut c.landing_retention,
        "coyote_ms" => &mut c.coyote_ms,
        "jump_buffer_ms" => &mut c.jump_buffer_ms,
        "slide_duration" => &mut c.slide_duration,
        "slide_friction" => &mut c.slide_friction,
        "slide_control" => &mut c.slide_control,
        "angular_speed" => &mut c.angular_speed,
        _ => return None,
    })
}
impl Runtime {
    pub fn set_character_parameter(
        &mut self,
        id: &str,
        parameter: &str,
        value: f32,
        allow_limit: bool,
    ) -> Result<(), String> {
        let mut c = self
            .entity(id)
            .and_then(|e| e.character3d.clone())
            .ok_or("Objeto não possui personagem 3D")?;
        *parameter_field(&mut c, parameter).ok_or(UNKNOWN_PARAMETER)? = value;
        self.configure_character(id, c, allow_limit)
    }
    /// The value of `parameter` in the motor of the 3D character `id`, by the names
    /// `set_character_parameter` takes.
    pub fn character_parameter(&self, id: &str, parameter: &str) -> Result<f32, String> {
        let mut c = self
            .entity(id)
            .and_then(|e| e.character3d.clone())
            .ok_or("Objeto não possui personagem 3D")?;
        parameter_field(&mut c, parameter)
            .map(|field| *field)
            .ok_or_else(|| UNKNOWN_PARAMETER.into())
    }
    pub fn set_character_option(
        &mut self,
        id: &str,
        option: &str,
        enabled: bool,
    ) -> Result<(), String> {
        let mut c = self
            .entity(id)
            .and_then(|e| e.character3d.clone())
            .ok_or("Objeto não possui personagem 3D")?;
        match option {
            "automatic_input" => c.automatic_input = enabled,
            "slide_enabled" => c.slide_enabled = enabled,
            "crouch_toggle" => c.crouch_toggle = enabled,
            "automatic_jump" => {
                c.jump_mode = if enabled {
                    JumpMode::Automatic
                } else {
                    JumpMode::Manual
                }
            }
            "face_look" => {
                c.facing = if enabled {
                    BodyFacing::Look
                } else {
                    BodyFacing::Movement
                }
            }
            _ => return Err("Opção de personagem não permitida".into()),
        };
        // No option lowers the limit.
        self.configure_character(id, c, true)
    }
}
