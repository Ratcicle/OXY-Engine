//! The colours a project keeps for painting: RGBA as the brush takes it, written in the project
//! file and for agents as `#RRGGBB`, or `#RRGGBBAA` for a translucent one.
use super::PaintImage;
use std::collections::{HashMap, HashSet};

/// Most colours a palette keeps.
pub const MAX_COLORS: usize = 256;

/// A colour as text: `#RRGGBB`, with the alpha after it when it is not opaque.
pub fn to_hex(color: [u8; 4]) -> String {
    let [r, g, b, a] = color;
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// The colour `text` writes: `#RRGGBB` or `#RRGGBBAA`, in either case, the `#` optional.
pub fn from_hex(text: &str) -> Result<[u8; 4], String> {
    let refused = || {
        format!(
            "\"{text}\" não é uma cor: escreva #RRGGBB ou #RRGGBBAA, com dígitos de 0 a 9 e de A \
             a F."
        )
    };
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(refused());
    }
    let mut color = [255; 4];
    for (channel, pair) in color.iter_mut().zip(digits.as_bytes().chunks_exact(2)) {
        let pair = std::str::from_utf8(pair).map_err(|_| refused())?;
        *channel = u8::from_str_radix(pair, 16).map_err(|_| refused())?;
    }
    Ok(color)
}

/// Refuses more colours than a palette keeps.
pub fn check_count(count: usize) -> Result<(), String> {
    if count > MAX_COLORS {
        return Err(format!(
            "A paleta guarda até {MAX_COLORS} cores; recebeu {count}. Tire algumas antes de \
             guardar outras."
        ));
    }
    Ok(())
}

/// Checks a palette: at most [`MAX_COLORS`] colours, each one once, none fully transparent.
pub fn validate(colors: &[[u8; 4]]) -> Result<(), String> {
    check_count(colors.len())?;
    let mut seen = HashSet::new();
    for color in colors {
        if color[3] == 0 {
            return Err(format!(
                "A cor {} da paleta é totalmente transparente, e pintar com ela apaga. Dê a ela \
                 alguma opacidade ou tire-a da paleta; para apagar, use a borracha.",
                to_hex(*color)
            ));
        }
        if !seen.insert(*color) {
            return Err(format!(
                "A cor {} aparece mais de uma vez na paleta; deixe só uma.",
                to_hex(*color)
            ));
        }
    }
    Ok(())
}

/// A palette for `image`: its most used opaque colours, at most `limit`, the most used first
/// and, between two used as much, the one with the lower red, then green, then blue.
pub fn from_image(image: &PaintImage, limit: usize) -> Result<Vec<[u8; 4]>, String> {
    if !(1..=MAX_COLORS).contains(&limit) {
        return Err(format!(
            "Uma paleta tirada da imagem tem de 1 a {MAX_COLORS} cores; recebeu {limit}."
        ));
    }
    image.validate()?;
    let mut uses: HashMap<[u8; 4], u64> = HashMap::new();
    for pixel in image.pixels.chunks_exact(4).filter(|pixel| pixel[3] == 255) {
        *uses
            .entry([pixel[0], pixel[1], pixel[2], pixel[3]])
            .or_default() += 1;
    }
    if uses.is_empty() {
        return Err(
            "A imagem não tem pixels opacos de onde tirar uma paleta. Pinte nela primeiro.".into(),
        );
    }
    let mut colors: Vec<_> = uses.into_iter().collect();
    colors.sort_unstable_by(|(a, used_a), (b, used_b)| used_b.cmp(used_a).then(a.cmp(b)));
    Ok(colors
        .into_iter()
        .take(limit)
        .map(|(color, _)| color)
        .collect())
}

/// How the project file keeps a palette: a list of colours as text.
pub mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(colors: &[[u8; 4]], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(colors.iter().map(|color| super::to_hex(*color)))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<[u8; 4]>, D::Error> {
        Vec::<String>::deserialize(deserializer)?
            .iter()
            .map(|text| super::from_hex(text).map_err(D::Error::custom))
            .collect()
    }
}
