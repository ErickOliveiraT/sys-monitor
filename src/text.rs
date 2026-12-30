//! Carregamento de fontes do sistema e rasterização de texto.

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, VariableFont, point};
use fontdb::{Database, Family, Query, Source, Weight};
use crate::i18n::Lang;
use tiny_skia::{Color, Pixmap, PremultipliedColorU8};

const FAMILIES: [&str; 6] = ["Inter", "Ubuntu Sans", "Ubuntu", "Cantarell", "Noto Sans", "DejaVu Sans"];

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Regular,
    Bold,
}

pub struct Fonts {
    regular: FontVec,
    bold: FontVec,
}

impl Fonts {
    pub fn load(lang: Lang) -> Result<Self, String> {
        let mut db = Database::new();
        db.load_system_fonts();
        let load = |weight: u16| -> Option<FontVec> {
            let mut families: Vec<Family> = FAMILIES.iter().map(|f| Family::Name(f)).collect();
            families.push(Family::SansSerif);
            let query = Query { families: &families, weight: Weight(weight), ..Default::default() };
            let id = db
                .query(&query)
                .or_else(|| db.faces().next().map(|f| f.id))?;
            let face = db.face(id)?;
            let data = match &face.source {
                Source::File(path) | Source::SharedFile(path, _) => std::fs::read(path).ok()?,
                Source::Binary(bytes) => bytes.as_ref().as_ref().to_vec(),
            };
            let mut font = FontVec::try_from_vec_and_index(data, face.index).ok()?;
            // Só tem efeito em fontes variáveis.
            font.set_variation(b"wght", weight as f32);
            Some(font)
        };
        let err = || {
            lang.pick("no usable font found on the system", "nenhuma fonte utilizável encontrada no sistema")
                .to_string()
        };
        Ok(Fonts {
            regular: load(400).ok_or_else(err)?,
            bold: load(600).ok_or_else(err)?,
        })
    }

    fn face(&self, face: Face) -> &FontVec {
        match face {
            Face::Regular => &self.regular,
            Face::Bold => &self.bold,
        }
    }

    /// `size` é o tamanho em px por em, como no CSS.
    fn scale(font: &FontVec, size: f32) -> PxScale {
        let upem = font.units_per_em().unwrap_or(1000.0);
        PxScale::from(size * font.height_unscaled() / upem)
    }

    pub fn width(&self, text: &str, face: Face, size: f32) -> f32 {
        let font = self.face(face);
        let f = font.as_scaled(Self::scale(font, size));
        let mut prev = None;
        text.chars().fold(0.0, |w, c| {
            let id = f.glyph_id(c);
            let kern = prev.replace(id).map_or(0.0, |p| f.kern(p, id));
            w + kern + f.h_advance(id)
        })
    }

    /// Desenha com a linha de base em `y`, em pixels físicos.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, pm: &mut Pixmap, text: &str, face: Face, size: f32, x: f32, y: f32, color: Color) {
        let font = self.face(face);
        let scale = Self::scale(font, size);
        let f = font.as_scaled(scale);
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let mut pen = x;
        let mut prev = None;
        for c in text.chars() {
            let id = f.glyph_id(c);
            pen += prev.replace(id).map_or(0.0, |p| f.kern(p, id));
            let glyph = id.with_scale_and_position(scale, point(pen, y.round()));
            pen += f.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let bounds = outline.px_bounds();
            let (ox, oy) = (bounds.min.x as i32, bounds.min.y as i32);
            let pixels = pm.pixels_mut();
            outline.draw(|gx, gy, coverage| {
                let (px, py) = (ox + gx as i32, oy + gy as i32);
                if px >= 0 && py >= 0 && px < w && py < h {
                    let dst = &mut pixels[(py * w + px) as usize];
                    *dst = blend(*dst, color, coverage.min(1.0));
                }
            });
        }
    }
}

/// Composição "source over" em alfa pré-multiplicado.
fn blend(dst: PremultipliedColorU8, src: Color, coverage: f32) -> PremultipliedColorU8 {
    let a = src.alpha() * coverage;
    let mix = |s: f32, d: u8| (s * a * 255.0 + d as f32 * (1.0 - a)).round() as u8;
    let alpha = mix(1.0, dst.alpha());
    PremultipliedColorU8::from_rgba(
        mix(src.red(), dst.red()).min(alpha),
        mix(src.green(), dst.green()).min(alpha),
        mix(src.blue(), dst.blue()).min(alpha),
        alpha,
    )
    .unwrap_or(dst)
}
