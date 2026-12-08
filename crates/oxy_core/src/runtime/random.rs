//! Random draws, and seconds written as time.
use super::*;
use crate::random::{self, MAX_SEED, Rng};
impl Runtime {
    /// Draws a number from `min` to `max`, a real one or, with `integer`, a whole one, for the
    /// script `script` that `owner` attaches (`random.number`, `random.integer`), from its
    /// sequence `stream` (the empty name is its own). The numbers come from the run's seed and
    /// from how many that sequence drew before, so the same seed gives the same numbers to each,
    /// whatever the other scripts and sequences draw.
    pub fn script_random_number(
        &mut self,
        owner: &str,
        script: &str,
        stream: &str,
        min: f64,
        max: f64,
        integer: bool,
    ) -> Result<f64, String> {
        let key = (owner.to_owned(), script.to_owned(), stream.to_owned());
        let drawn = self.run.script_rolls.get(&key).copied().unwrap_or(0);
        let seed = self.run.seed.to_le_bytes();
        let parts = [
            b"oxy.script".as_slice(),
            &seed,
            key.0.as_bytes(),
            key.1.as_bytes(),
            key.2.as_bytes(),
            &drawn.to_le_bytes(),
        ];
        let value = draw(&parts, min, max, integer)?;
        self.run.script_rolls.insert(key, drawn + 1);
        Ok(value)
    }

    /// Draws come from `seed`, a whole number from 0 to [`MAX_SEED`], and every sequence's
    /// count starts over.
    pub fn set_random_seed(&mut self, seed: f64) -> Result<(), String> {
        if seed.fract() != 0.0 || !(0.0..=MAX_SEED as f64).contains(&seed) {
            return Err(format!(
                "A semente precisa ser um inteiro de 0 a {MAX_SEED}; recebeu {seed}"
            ));
        }
        self.run.seed = seed as u64;
        self.run.script_rolls.clear();
        Ok(())
    }

    /// `seconds` in `format` (mm:ss, mm:ss.cc, m:ss.cc, ss.cc, mm:ss.mmm or h:mm:ss),
    /// truncated to the format's last digit (the 1e-6 keeps 1.15 from reading 00:01.14).
    /// Minutes keep counting past 59 unless the format shows hours.
    pub fn format_time(seconds: f64, format: &str) -> Result<String, String> {
        let decimals = match format {
            "mm:ss" | "h:mm:ss" => 0,
            "mm:ss.cc" | "m:ss.cc" | "ss.cc" => 2,
            "mm:ss.mmm" => 3,
            _ => return Err("Formato de tempo inválido".into()),
        };
        if !seconds.is_finite() {
            return Err("Segundos precisam ser um número finito".into());
        }
        let scale = 10_u64.pow(decimals);
        let units = (seconds.abs() * scale as f64 + 1e-6).floor();
        if units >= 2_f64.powi(53) {
            return Err("Tempo grande demais para formatar".into());
        }
        let units = units as u64;
        let (whole, fraction) = (units / scale, units % scale);
        let sign = if seconds < 0.0 && units > 0 { "-" } else { "" };
        let body = match format {
            "h:mm:ss" => format!("{}:{:02}:{:02}", whole / 3600, whole / 60 % 60, whole % 60),
            "m:ss.cc" => format!("{}:{:02}", whole / 60, whole % 60),
            "ss.cc" => format!("{whole:02}"),
            _ => format!("{:02}:{:02}", whole / 60, whole % 60),
        };
        Ok(match decimals {
            0 => format!("{sign}{body}"),
            _ => format!("{sign}{body}.{fraction:0width$}", width = decimals as usize),
        })
    }
}

/// A number from `min` to `max` (whole with `integer`) of the generator seeded with `parts`.
fn draw(parts: &[&[u8]], min: f64, max: f64, integer: bool) -> Result<f64, String> {
    if !min.is_finite() {
        return Err("Mínimo precisa ser um número finito".into());
    }
    if !max.is_finite() {
        return Err("Máximo precisa ser um número finito".into());
    }
    if min > max {
        return Err(format!("Mínimo {min} maior que o máximo {max}"));
    }
    let mut rng = Rng::new(random::hash(parts));
    let value = if integer {
        let (low, high) = (min.ceil(), max.floor());
        if low > high {
            return Err(format!(
                "Nenhum inteiro entre o mínimo {min} e o máximo {max}"
            ));
        }
        let limit = MAX_SEED as f64;
        if low < -limit || high > limit {
            return Err(format!(
                "Para sortear um inteiro, o mínimo e o máximo precisam estar entre -{MAX_SEED} e \
                 {MAX_SEED}"
            ));
        }
        rng.int_inclusive(low as i64, high as i64) as f64
    } else {
        rng.range(min, max)
    };
    // Adding zero turns -0 into 0.
    Ok(value + 0.0)
}
