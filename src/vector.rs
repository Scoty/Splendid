//! Precompiled SVG triangle geometry, uploaded once without image textures.
//!
//! Each `.lvec` file (tools/vector-assets) holds an icon at several detail levels, coarsest first:
//! `LUMAVEC2`, width f32, height f32, level count u32, then per level its scale f32 (physical px
//! per mesh unit at which it is 0.15 px precise) and vertex count u32, then every level's
//! vertices (9 f32 each: position, edge offset, colour, coverage). Only the levels drawn are read
//! and uploaded.
use gl::types::GLuint;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

const MAGIC: &[u8; 8] = b"LUMAVEC2";
const MAX_LEVELS: usize = 8;
const MAX_VERTICES: usize = 1_000_000;
const VERTEX_BYTES: u64 = 36;

/// A compiled icon's size and detail levels, read from its file's header.
pub struct Artwork {
    pub width: f32,
    pub height: f32,
    levels: Vec<Level>,
}

struct Level {
    scale: f32,
    vertices: usize,
    offset: u64,
}

impl Artwork {
    pub fn read(path: &Path) -> Result<Self, String> {
        let error = |e: std::io::Error| format!("Vector artwork {}: {e}", path.display());
        let mut file = File::open(path).map_err(error)?;
        let length = file.metadata().map_err(error)?.len();
        let mut header = [0; 20 + MAX_LEVELS * 8];
        let read = (header.len() as u64).min(length) as usize;
        file.read_exact(&mut header[..read]).map_err(error)?;
        Self::parse(&header[..read], length)
            .map_err(|e| format!("Invalid vector artwork {}: {e}", path.display()))
    }

    /// `header` is the start of a file of `length` bytes, at least its header.
    fn parse(header: &[u8], length: u64) -> Result<Self, String> {
        if header.len() < 20 || &header[..8] != MAGIC {
            return Err("not LUMAVEC2 (regenerate with pnpm assets:vector)".into());
        }
        let float =
            |offset: usize| f32::from_le_bytes(header[offset..offset + 4].try_into().unwrap());
        let count =
            |offset: usize| u32::from_le_bytes(header[offset..offset + 4].try_into().unwrap());
        let (width, height) = (float(8), float(12));
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            return Err("size".into());
        }
        let level_count = count(16) as usize;
        if level_count == 0 || level_count > MAX_LEVELS || header.len() < 20 + level_count * 8 {
            return Err("level count".into());
        }
        let mut offset = 20 + level_count as u64 * 8;
        let mut levels = Vec::with_capacity(level_count);
        for index in 0..level_count {
            let scale = float(20 + index * 8);
            let vertices = count(24 + index * 8) as usize;
            if !scale.is_finite()
                || scale <= 0.
                || levels
                    .last()
                    .is_some_and(|coarser: &Level| scale <= coarser.scale)
            {
                return Err("level scales".into());
            }
            if vertices == 0 || vertices > MAX_VERTICES || !vertices.is_multiple_of(3) {
                return Err("vertex count".into());
            }
            levels.push(Level {
                scale,
                vertices,
                offset,
            });
            offset += vertices as u64 * VERTEX_BYTES;
        }
        if offset != length {
            return Err("length".into());
        }
        Ok(Self {
            width,
            height,
            levels,
        })
    }

    /// The level to draw at `physical_per_unit` physical px per mesh unit (the larger axis's):
    /// the coarsest that is precise at that size, else the finest. The same size always gets
    /// the same level.
    pub fn level(&self, physical_per_unit: f32) -> usize {
        self.levels
            .iter()
            .position(|level| level.scale >= physical_per_unit)
            .unwrap_or(self.levels.len() - 1)
    }

    /// The vertices of a level, read from the artwork's file.
    pub fn read_level(&self, path: &Path, level: usize) -> Result<Vec<f32>, String> {
        let error = |e: std::io::Error| format!("Vector artwork {}: {e}", path.display());
        let level = &self.levels[level];
        let mut bytes = vec![0; level.vertices * VERTEX_BYTES as usize];
        let mut file = File::open(path).map_err(error)?;
        file.seek(SeekFrom::Start(level.offset)).map_err(error)?;
        file.read_exact(&mut bytes).map_err(error)?;
        decode(&bytes).map_err(|e| format!("Invalid vector artwork {}: {e}", path.display()))
    }
}

/// Only the fill of an icon's vertices: the triangles whose three corners are fully covered, with
/// their edge offsets zeroed, so that the true outline is drawn, as text is with MSAA. The soft
/// rim (corners with coverage below 1) is left out.
pub fn fill_only(vertices: &[f32]) -> Vec<f32> {
    let mut fill = Vec::with_capacity(vertices.len() / 3);
    for triangle in vertices.as_chunks::<27>().0 {
        let corners = triangle.as_chunks::<9>().0;
        if corners.iter().all(|vertex| vertex[8] >= 1.) {
            for vertex in corners {
                fill.extend_from_slice(&[vertex[0], vertex[1], 0., 0.]);
                fill.extend_from_slice(&vertex[4..]);
            }
        }
    }
    fill
}

fn decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
    let vertices: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect();
    if vertices.iter().any(|value| !value.is_finite()) {
        return Err("coordinates".into());
    }
    Ok(vertices)
}

pub struct Mesh {
    pub buffer: GLuint,
    pub width: f32,
    pub height: f32,
    pub vertices: i32,
    pub bytes: usize,
}

impl Mesh {
    pub fn upload(width: f32, height: f32, vertices: &[f32]) -> Result<Self, String> {
        let count = vertices.len() / 9;
        if count == 0 || !count.is_multiple_of(3) || vertices.len() != count * 9 {
            return Err("Invalid vector buffer vertex count".into());
        }
        if vertices.iter().any(|value| !value.is_finite()) {
            return Err("Invalid vector buffer coordinates".into());
        }
        let mut buffer = 0;
        unsafe {
            gl::GenBuffers(1, &mut buffer);
            gl::BindBuffer(gl::ARRAY_BUFFER, buffer);
            gl::BufferData(
                gl::ARRAY_BUFFER,
                std::mem::size_of_val(vertices) as isize,
                vertices.as_ptr().cast(),
                gl::STATIC_DRAW,
            );
        }
        Ok(Self {
            buffer,
            width,
            height,
            vertices: count as i32,
            bytes: count * 36,
        })
    }
}

impl Drop for Mesh {
    fn drop(&mut self) {
        unsafe { gl::DeleteBuffers(1, &self.buffer) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of `levels` (scale, vertex count), each vertex filled with `value`.
    fn file(width: f32, levels: &[(f32, u32)], value: f32) -> Vec<u8> {
        let mut bytes = b"LUMAVEC2".to_vec();
        bytes.extend(width.to_le_bytes());
        bytes.extend(10f32.to_le_bytes());
        bytes.extend((levels.len() as u32).to_le_bytes());
        for (scale, count) in levels {
            bytes.extend(scale.to_le_bytes());
            bytes.extend(count.to_le_bytes());
        }
        for (_, count) in levels {
            for _ in 0..count * 9 {
                bytes.extend(value.to_le_bytes());
            }
        }
        bytes
    }

    fn parse(bytes: &[u8]) -> Result<Artwork, String> {
        Artwork::parse(bytes, bytes.len() as u64)
    }

    #[test]
    fn the_coarsest_level_precise_at_the_drawn_size_is_drawn() {
        let artwork = parse(&file(20., &[(2., 3), (4., 6), (8., 9)], 1.)).unwrap();
        assert_eq!((artwork.width, artwork.height), (20., 10.));
        assert_eq!(artwork.level(0.5), 0);
        assert_eq!(artwork.level(2.), 0);
        assert_eq!(artwork.level(2.01), 1);
        assert_eq!(artwork.level(4.), 1);
        assert_eq!(artwork.level(7.), 2);
        // Larger than the finest level, or not a size: the finest.
        assert_eq!(artwork.level(8.01), 2);
        assert_eq!(artwork.level(100.), 2);
        assert_eq!(artwork.level(f32::NAN), 2);
        // A single level is always drawn.
        let single = parse(&file(20., &[(2., 3)], 1.)).unwrap();
        assert_eq!(single.level(0.1), 0);
        assert_eq!(single.level(50.), 0);
        // Each level is found where the header says.
        assert_eq!(artwork.levels[0].offset, 20 + 3 * 8);
        assert_eq!(artwork.levels[1].offset, 20 + 3 * 8 + 3 * 36);
        assert_eq!(artwork.levels[2].offset, 20 + 3 * 8 + 9 * 36);
    }

    #[test]
    fn a_level_is_read_from_the_file() {
        let path = std::env::temp_dir().join(format!("splendid-{}.lvec", std::process::id()));
        let mut bytes = file(20., &[(2., 3), (4., 6)], 1.);
        let start = bytes.len() - 6 * 36;
        bytes[start..start + 4].copy_from_slice(&7f32.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        let artwork = Artwork::read(&path).unwrap();
        assert_eq!(artwork.read_level(&path, 0).unwrap(), [1.; 27]);
        let fine = artwork.read_level(&path, 1).unwrap();
        assert_eq!((fine.len(), fine[0], fine[1]), (54, 7., 1.));
        // A value that is not finite is refused when its level is read.
        let start = bytes.len() - 4;
        bytes[start..].copy_from_slice(&f32::INFINITY.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        let artwork = Artwork::read(&path).unwrap();
        assert!(artwork.read_level(&path, 0).is_ok());
        assert!(artwork.read_level(&path, 1).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_fill_alone_has_only_fully_covered_triangles_on_the_true_outline() {
        // position, edge offset, colour, coverage
        let vertex = |x: f32, offset: f32, coverage: f32| {
            [x, x + 1., offset, -offset, 0.2, 0.4, 0.6, 0.8, coverage]
        };
        let triangles = [
            // The fill, its corners pulled half a pixel inward.
            [
                vertex(0., -0.5, 1.),
                vertex(1., 0., 1.),
                vertex(2., -0.5, 1.),
            ],
            // The rim: a quad from the inner to the outer edge.
            [
                vertex(0., -0.5, 1.),
                vertex(0., 0.5, 0.),
                vertex(2., -0.5, 1.),
            ],
            [
                vertex(2., -0.5, 1.),
                vertex(0., 0.5, 0.),
                vertex(2., 0.5, 0.),
            ],
            // A rim triangle split for a gradient: coverage 0.5 at its midpoints.
            [
                vertex(0., -0.5, 1.),
                vertex(0.5, 0., 0.5),
                vertex(1., -0.5, 1.),
            ],
            // A second fill triangle.
            [
                vertex(3., -0.5, 1.),
                vertex(4., -0.5, 1.),
                vertex(5., 0., 1.),
            ],
        ];
        let vertices: Vec<f32> = triangles.as_flattened().as_flattened().to_vec();
        let fill = fill_only(&vertices);
        assert_eq!(fill.len(), 2 * 27);
        for (kept, original) in fill
            .as_chunks::<9>()
            .0
            .iter()
            .zip([triangles[0], triangles[4]].as_flattened())
        {
            assert_eq!(kept[..2], original[..2]);
            assert_eq!(kept[2..4], [0., 0.]);
            assert_eq!(kept[4..], original[4..]);
        }
        assert!(fill_only(&vertices[27..4 * 27]).is_empty());
    }

    #[test]
    fn broken_files_are_refused() {
        let good = file(20., &[(2., 3), (4., 6)], 1.);
        assert!(parse(&good).is_ok());
        let mut cases: Vec<(&str, Vec<u8>)> = vec![
            ("empty", Vec::new()),
            ("short", good[..19].to_vec()),
            ("truncated", good[..good.len() - 1].to_vec()),
            ("trailing", [good.as_slice(), &[0]].concat()),
            ("old format", [b"LUMAVEC1".as_slice(), &good[8..]].concat()),
            ("no levels", file(20., &[], 1.)),
            ("too many levels", file(20., &[(1., 3); 9], 1.)),
            ("zero vertices", file(20., &[(2., 0)], 1.)),
            ("not triangles", file(20., &[(2., 4)], 1.)),
            ("finest first", file(20., &[(4., 3), (2., 3)], 1.)),
            ("equal scales", file(20., &[(2., 3), (2., 3)], 1.)),
            ("zero scale", file(20., &[(0., 3)], 1.)),
            ("NaN scale", file(20., &[(f32::NAN, 3)], 1.)),
            ("zero width", file(0., &[(2., 3)], 1.)),
            ("NaN width", file(f32::NAN, &[(2., 3)], 1.)),
        ];
        // A vertex count past the budget.
        let mut huge = file(20., &[(2., 3)], 1.);
        huge[24..28].copy_from_slice(&1_000_002u32.to_le_bytes());
        cases.push(("huge", huge));
        for (name, bytes) in cases {
            assert!(parse(&bytes).is_err(), "{name}");
        }
        // The level table must be in the header that was read.
        assert!(Artwork::parse(&good[..30], good.len() as u64).is_err());
    }
}
