//! Lazy TTF metrics and individual outlines; never preprocess an entire font.
use geometry::lyon_tessellation::{
    FillRule,
    math::point,
    path::{Path, path::Builder},
};
use owned_ttf_parser::{AsFaceRef, GlyphId, OutlineBuilder, OwnedFace};
use splendid_vector_geometry::{self as geometry, Vertex};

pub struct Font {
    face: OwnedFace,
}

pub struct LineMetrics {
    pub ascent: f32,
    pub descent: f32,
}

pub struct Metrics {
    pub advance_width: f32,
}

impl Font {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        OwnedFace::from_vec(bytes, 0)
            .map(|face| Self { face })
            .map_err(|e| e.to_string())
    }

    pub fn lookup_glyph_index(&self, character: char) -> u16 {
        self.face
            .as_face_ref()
            .glyph_index(character)
            .map_or(0, |id| id.0)
    }

    pub fn horizontal_line_metrics(&self, size: f32) -> Option<LineMetrics> {
        let face = self.face.as_face_ref();
        let scale = size / f32::from(face.units_per_em());
        Some(LineMetrics {
            ascent: f32::from(face.ascender()) * scale,
            descent: f32::from(face.descender()) * scale,
        })
    }

    pub fn metrics(&self, character: char, size: f32) -> Metrics {
        let face = self.face.as_face_ref();
        let glyph = GlyphId(self.lookup_glyph_index(character));
        Metrics {
            advance_width: f32::from(face.glyph_hor_advance(glyph).unwrap_or(0)) * size
                / f32::from(face.units_per_em()),
        }
    }

    pub fn horizontal_kern(&self, left: char, right: char, size: f32) -> Option<f32> {
        let face = self.face.as_face_ref();
        let left = face.glyph_index(left)?;
        let right = face.glyph_index(right)?;
        for table in face.tables().kern?.subtables {
            if table.horizontal
                && !table.has_cross_stream
                && let Some(value) = table.glyphs_kerning(left, right)
            {
                return Some(f32::from(value) * size / f32::from(face.units_per_em()));
            }
        }
        None
    }

    /// The glyph's outline in em units (y down), or `None` for a glyph without one (a space).
    fn outline(&self, character: char) -> Option<Path> {
        let face = self.face.as_face_ref();
        let mut outline = GlyphOutline {
            builder: Path::builder(),
            scale: 1. / f32::from(face.units_per_em()),
            open: false,
        };
        let glyph = GlyphId(self.lookup_glyph_index(character));
        face.outline_glyph(glyph, &mut outline)?;
        if outline.open {
            outline.builder.end(true);
        }
        Some(outline.builder.build())
    }

    /// Triangles of a glyph, in em units, flattened for drawing at up to `per_em` physical pixels
    /// per em (a [`detail_class`]): curves stay within 0.15 physical px of the true outline.
    pub fn geometry(&self, character: char, per_em: u16) -> Result<Vec<Vertex>, String> {
        match self.outline(character) {
            Some(path) => geometry::tessellate(&path, 0.15 / f32::from(per_em), FillRule::NonZero),
            None => Ok(Vec::new()),
        }
    }
}

/// Outline detail classes in physical pixels per em, coarsest first.
pub const DETAIL_CLASSES: [u16; 4] = [32, 64, 128, 256];

/// The detail class for letters drawn at `physical_px_per_em`: the smallest class at least that
/// size, so curves stay within 0.15 physical px of the true outline. Above the largest class (or
/// for a size that is not a number) the largest, whose 0.15 / 256 em was the one precision for
/// every size before classes.
pub fn detail_class(physical_px_per_em: f32) -> u16 {
    DETAIL_CLASSES
        .into_iter()
        .find(|&class| physical_px_per_em <= f32::from(class))
        .unwrap_or(DETAIL_CLASSES[DETAIL_CLASSES.len() - 1])
}

struct GlyphOutline {
    builder: Builder,
    scale: f32,
    open: bool,
}

impl OutlineBuilder for GlyphOutline {
    fn move_to(&mut self, x: f32, y: f32) {
        if self.open {
            self.builder.end(true);
        }
        self.builder.begin(point(x * self.scale, -y * self.scale));
        self.open = true;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.builder.line_to(point(x * self.scale, -y * self.scale));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.builder.quadratic_bezier_to(
            point(x1 * self.scale, -y1 * self.scale),
            point(x * self.scale, -y * self.scale),
        );
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.builder.cubic_bezier_to(
            point(x1 * self.scale, -y1 * self.scale),
            point(x2 * self.scale, -y2 * self.scale),
            point(x * self.scale, -y * self.scale),
        );
    }
    fn close(&mut self) {
        if self.open {
            self.builder.end(true);
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Font {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/inter.ttf");
        Font::from_bytes(std::fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn letters_get_the_smallest_detail_class_at_least_their_drawn_size() {
        assert_eq!(detail_class(0.), 32);
        assert_eq!(detail_class(18.), 32);
        assert_eq!(detail_class(32.), 32);
        assert_eq!(detail_class(32.5), 64);
        assert_eq!(detail_class(64.), 64);
        // The clock at 1080p, then in 4K mode (every size x2 physical).
        assert_eq!(detail_class(68.), 128);
        assert_eq!(detail_class(136.), 256);
        assert_eq!(detail_class(128.), 128);
        assert_eq!(detail_class(256.), 256);
        // Above the largest class, and nonsense sizes: the largest, as before classes.
        assert_eq!(detail_class(257.), 256);
        assert_eq!(detail_class(1000.), 256);
        assert_eq!(detail_class(f32::NAN), 256);
        assert_eq!(detail_class(f32::INFINITY), 256);
    }

    #[test]
    fn coarser_classes_flatten_curves_into_fewer_triangles() {
        let font = font();
        for c in ['O', 'S', 'g', '8'] {
            let counts = DETAIL_CLASSES.map(|class| font.geometry(c, class).unwrap().len());
            assert!(counts.is_sorted(), "{c}: {counts:?}");
            assert!(counts[0] < counts[3], "{c}: {counts:?}");
            assert!(
                counts.iter().all(|&count| count > 0 && count % 3 == 0),
                "{c}"
            );
        }
        // Straight letters have nothing to flatten.
        let counts = DETAIL_CLASSES.map(|class| font.geometry('H', class).unwrap().len());
        assert!(counts.iter().all(|&count| count == counts[0]), "{counts:?}");
        assert!(font.geometry(' ', 32).unwrap().is_empty());
    }

    #[test]
    fn the_largest_class_keeps_the_precision_every_letter_had_before() {
        let font = font();
        for c in ['O', 'S', 'g', '8', 'H', 'é'] {
            let before =
                geometry::tessellate(&font.outline(c).unwrap(), 0.15 / 256., FillRule::NonZero)
                    .unwrap();
            let now = font.geometry(c, 256).unwrap();
            assert_eq!(now.len(), before.len(), "{c}");
            for (a, b) in now.iter().zip(&before) {
                assert_eq!(a.position, b.position, "{c}");
                assert_eq!(a.offset, b.offset, "{c}");
                assert_eq!(a.coverage.to_bits(), b.coverage.to_bits(), "{c}");
            }
        }
    }
}
