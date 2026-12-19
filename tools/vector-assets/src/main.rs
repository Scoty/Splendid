//! Host-only SVG compiler. No XML parser or tessellator is linked into the TV app.
use serde::Deserialize;
use splendid_vector_geometry as geometry;
use splendid_vector_geometry::lyon_tessellation::{
    FillRule,
    math::{Point, point},
    path::Path,
};
use std::{fs, io::Write, path::PathBuf};
use usvg::{
    Paint,
    tiny_skia_path::{PathSegment, Transform},
};

// The format (little-endian): MAGIC, width f32, height f32, level count u32, then for each level
// its scale f32 (physical px per mesh unit at which it is 0.15 px precise) and vertex count u32,
// then each level's vertices (9 f32: position, edge offset, colour, coverage), coarsest first.
// src/vector.rs reads it; tools/ipk.mjs checks it in the package.
const MAGIC: &[u8; 8] = b"LUMAVEC2";
// Per level, as the launcher checks.
const MAX_VERTICES: usize = 1_000_000;
const MAX_LEVELS: usize = 8;
// A coarser level is stored only when it has at most this share of the triangles of the next
// finer level stored; otherwise that one is drawn in its place, for little more work.
const KEEP_SHARE: f32 = 0.8;

#[derive(Deserialize)]
struct Asset {
    source: PathBuf,
    output: PathBuf,
    #[serde(default)]
    monochrome: bool,
    #[serde(default)]
    light_ink: bool,
    #[serde(default)]
    trim: bool,
    /// The sizes in physical px (of the artwork's larger side) to build detail levels for,
    /// smallest first: each level is 0.15 px precise when drawn at its size or smaller.
    reference_sizes: Vec<f32>,
}

#[derive(Clone, Copy)]
struct Vertex {
    position: Point,
    offset: [f32; 2],
    coverage: f32,
}

impl Vertex {
    fn midpoint(self, other: Self) -> Self {
        Self {
            position: (self.position + other.position.to_vector()) * 0.5,
            offset: [
                (self.offset[0] + other.offset[0]) * 0.5,
                (self.offset[1] + other.offset[1]) * 0.5,
            ],
            coverage: (self.coverage + other.coverage) * 0.5,
        }
    }
}

struct Painter<'a> {
    paint: &'a Paint,
    inverse: Transform,
    opacity: f32,
    monochrome: bool,
    light_ink: bool,
}

impl Painter<'_> {
    fn color(&self, position: Point) -> Result<[f32; 4], String> {
        let mut p = usvg::tiny_skia_path::Point::from_xy(position.x, position.y);
        self.inverse.map_point(&mut p);
        let (base, stops, t): (&usvg::BaseGradient, &[usvg::Stop], f32) = match self.paint {
            Paint::Color(color) => {
                return Ok(self.finish(*color, self.opacity));
            }
            Paint::LinearGradient(gradient) => {
                gradient
                    .transform()
                    .invert()
                    .ok_or("Singular SVG gradient transform")?
                    .map_point(&mut p);
                let dx = gradient.x2() - gradient.x1();
                let dy = gradient.y2() - gradient.y1();
                let length = dx * dx + dy * dy;
                let t = if length > 0. {
                    ((p.x - gradient.x1()) * dx + (p.y - gradient.y1()) * dy) / length
                } else {
                    0.
                };
                (&**gradient, gradient.stops(), t)
            }
            Paint::RadialGradient(gradient) => {
                gradient
                    .transform()
                    .invert()
                    .ok_or("Singular SVG gradient transform")?
                    .map_point(&mut p);
                let dx = p.x - gradient.fx();
                let dy = p.y - gradient.fy();
                let fx = gradient.fx() - gradient.cx();
                let fy = gradient.fy() - gradient.cy();
                let a = dx * dx + dy * dy;
                let b = 2. * (fx * dx + fy * dy);
                let c = fx * fx + fy * fy - gradient.r().get().powi(2);
                let discriminant = (b * b - 4. * a * c).max(0.);
                let lambda = if a > 0. {
                    (-b + discriminant.sqrt()) / (2. * a)
                } else {
                    0.
                };
                let t = if lambda > 0. { 1. / lambda } else { 0. };
                (&**gradient, gradient.stops(), t)
            }
            Paint::Pattern(_) => {
                return Err("SVG patterns are not supported by vector artwork".into());
            }
        };
        let t = match base.spread_method() {
            usvg::SpreadMethod::Pad => t.clamp(0., 1.),
            usvg::SpreadMethod::Repeat => t.rem_euclid(1.),
            usvg::SpreadMethod::Reflect => {
                let t = t.rem_euclid(2.);
                if t > 1. { 2. - t } else { t }
            }
        };
        let first = stops.first().ok_or("SVG gradient has no stops")?;
        let last = stops.last().unwrap();
        if t <= first.offset().get() {
            return Ok(self.finish(first.color(), self.opacity * first.opacity().get()));
        }
        for pair in stops.windows(2) {
            if t <= pair[1].offset().get() {
                let a = self.finish(pair[0].color(), self.opacity * pair[0].opacity().get());
                let b = self.finish(pair[1].color(), self.opacity * pair[1].opacity().get());
                let span = pair[1].offset().get() - pair[0].offset().get();
                let t = if span > 0. {
                    (t - pair[0].offset().get()) / span
                } else {
                    1.
                };
                return Ok(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t));
            }
        }
        Ok(self.finish(last.color(), self.opacity * last.opacity().get()))
    }

    fn finish(&self, color: usvg::Color, opacity: f32) -> [f32; 4] {
        if self.monochrome || (self.light_ink && color.red.max(color.green).max(color.blue) < 80) {
            [1., 1., 1., opacity]
        } else {
            [
                color.red as f32 / 255.,
                color.green as f32 / 255.,
                color.blue as f32 / 255.,
                opacity,
            ]
        }
    }
}

struct Compiler {
    vertices: Vec<[f32; 9]>,
    tolerance: f32,
    reference_scale: f32,
    monochrome: bool,
    light_ink: bool,
}

impl Compiler {
    fn group(&mut self, group: &usvg::Group) -> Result<(), String> {
        if group.clip_path().is_some() || group.mask().is_some() || !group.filters().is_empty() {
            return Err("Clips, masks and filters are not supported by vector artwork".into());
        }
        if group.opacity().get() != 1. {
            return Err(
                "Group opacity needs isolated compositing; use path opacity in vector artwork"
                    .into(),
            );
        }
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => self.group(group)?,
                usvg::Node::Path(path) if path.is_visible() => match path.paint_order() {
                    usvg::PaintOrder::FillAndStroke => {
                        self.fill(path)?;
                        self.stroke(path)?;
                    }
                    usvg::PaintOrder::StrokeAndFill => {
                        self.stroke(path)?;
                        self.fill(path)?;
                    }
                },
                usvg::Node::Path(_) => {}
                _ => {
                    return Err(
                        "Vector artwork must contain paths, not embedded images or text".into(),
                    );
                }
            }
        }
        Ok(())
    }

    fn fill(&mut self, path: &usvg::Path) -> Result<(), String> {
        if let Some(fill) = path.fill() {
            let rule = match fill.rule() {
                usvg::FillRule::NonZero => FillRule::NonZero,
                usvg::FillRule::EvenOdd => FillRule::EvenOdd,
            };
            self.path(
                path.data(),
                path.abs_transform(),
                fill.paint(),
                fill.opacity().get(),
                rule,
            )?;
        }
        Ok(())
    }

    fn stroke(&mut self, path: &usvg::Path) -> Result<(), String> {
        if let Some(stroke) = path.stroke() {
            let transform = path.abs_transform();
            let scale = self.reference_scale
                * (transform.sx.hypot(transform.ky)).max(transform.kx.hypot(transform.sy));
            let style = stroke.to_tiny_skia();
            let data = match &style.dash {
                Some(dash) => path
                    .data()
                    .dash(dash, scale)
                    .ok_or("Could not resolve dashed SVG stroke")?,
                None => path.data().clone(),
            };
            if let Some(outline) = data.stroke(&style, scale) {
                self.path(
                    &outline,
                    transform,
                    stroke.paint(),
                    stroke.opacity().get(),
                    FillRule::NonZero,
                )?;
            }
        }
        Ok(())
    }

    fn path(
        &mut self,
        data: &usvg::tiny_skia_path::Path,
        transform: Transform,
        paint: &Paint,
        opacity: f32,
        rule: FillRule,
    ) -> Result<(), String> {
        let painter = Painter {
            paint,
            inverse: transform.invert().ok_or("Singular SVG path transform")?,
            opacity,
            monochrome: self.monochrome,
            light_ink: self.light_ink,
        };
        let data = data
            .clone()
            .transform(transform)
            .ok_or("Invalid SVG path transform")?;
        let mut builder = Path::builder();
        let mut open = false;
        for segment in data.segments() {
            match segment {
                PathSegment::MoveTo(p) => {
                    if open {
                        builder.end(true);
                    }
                    builder.begin(point(p.x, p.y));
                    open = true;
                }
                PathSegment::LineTo(p) => {
                    builder.line_to(point(p.x, p.y));
                }
                PathSegment::QuadTo(a, b) => {
                    builder.quadratic_bezier_to(point(a.x, a.y), point(b.x, b.y));
                }
                PathSegment::CubicTo(a, b, c) => {
                    builder.cubic_bezier_to(point(a.x, a.y), point(b.x, b.y), point(c.x, c.y));
                }
                PathSegment::Close => {
                    if open {
                        builder.end(true);
                        open = false;
                    }
                }
            }
        }
        if open {
            builder.end(true);
        }
        let path = builder.build();
        for triangle in geometry::tessellate(&path, self.tolerance, rule)?
            .as_chunks::<3>()
            .0
        {
            self.triangle(
                std::array::from_fn(|index| Vertex {
                    position: triangle[index].position,
                    offset: triangle[index].offset,
                    coverage: triangle[index].coverage,
                }),
                &painter,
                0,
            )?;
        }
        Ok(())
    }

    fn triangle(
        &mut self,
        vertices: [Vertex; 3],
        painter: &Painter,
        depth: usize,
    ) -> Result<(), String> {
        let colors = [
            painter.color(vertices[0].position)?,
            painter.color(vertices[1].position)?,
            painter.color(vertices[2].position)?,
        ];
        if !matches!(painter.paint, Paint::Color(_)) && depth < 8 {
            let midpoints = [
                vertices[0].midpoint(vertices[1]),
                vertices[1].midpoint(vertices[2]),
                vertices[2].midpoint(vertices[0]),
            ];
            let mut error = 0f32;
            let center = point(
                vertices.iter().map(|vertex| vertex.position.x).sum::<f32>() / 3.,
                vertices.iter().map(|vertex| vertex.position.y).sum::<f32>() / 3.,
            );
            let actual = painter.color(center)?;
            for channel in 0..4 {
                error = error.max(
                    (actual[channel] - colors.iter().map(|color| color[channel]).sum::<f32>() / 3.)
                        .abs(),
                );
            }
            for (i, midpoint) in midpoints.iter().enumerate() {
                let actual = painter.color(midpoint.position)?;
                for channel in 0..4 {
                    error = error.max(
                        (actual[channel]
                            - (colors[i][channel] + colors[(i + 1) % 3][channel]) * 0.5)
                            .abs(),
                    );
                }
            }
            if error > 1. / 512. {
                for triangle in [
                    [vertices[0], midpoints[0], midpoints[2]],
                    [midpoints[0], vertices[1], midpoints[1]],
                    [midpoints[2], midpoints[1], vertices[2]],
                    [midpoints[0], midpoints[1], midpoints[2]],
                ] {
                    self.triangle(triangle, painter, depth + 1)?;
                }
                return Ok(());
            }
        }
        if self.vertices.len() + 3 > MAX_VERTICES {
            return Err("Vector artwork exceeds its geometry budget".into());
        }
        for (vertex, color) in vertices.into_iter().zip(colors) {
            self.vertices.push([
                vertex.position.x,
                vertex.position.y,
                vertex.offset[0],
                vertex.offset[1],
                color[0],
                color[1],
                color[2],
                color[3],
                vertex.coverage,
            ]);
        }
        Ok(())
    }
}

/// A detail level: its scale (physical px per SVG unit at which it is 0.15 px precise) and its
/// vertices.
type Level = (f32, Vec<[f32; 9]>);

/// One detail level of an SVG: triangles in SVG units for drawing it with its larger side at up
/// to `reference_size` physical px.
fn compile(tree: &usvg::Tree, asset: &Asset, reference_size: f32) -> Result<Level, String> {
    let size = tree.size();
    let scale = reference_size / size.width().max(size.height());
    let mut compiler = Compiler {
        vertices: Vec::new(),
        tolerance: 0.15 / scale,
        reference_scale: scale,
        monochrome: asset.monochrome,
        light_ink: asset.light_ink,
    };
    compiler.group(tree.root())?;
    if compiler.vertices.is_empty() {
        return Err("No vector geometry".into());
    }
    Ok((scale, compiler.vertices))
}

/// The levels of an asset worth storing, and its width and height: the SVG's, or with `trim` the
/// bounds of the finest level, which every level is moved by so that all of them line up.
fn levels(tree: &usvg::Tree, asset: &Asset) -> Result<(f32, f32, Vec<Level>), String> {
    let sizes = &asset.reference_sizes;
    if sizes.is_empty()
        || sizes.len() > MAX_LEVELS
        || sizes.iter().any(|size| !size.is_finite() || *size <= 0.)
        || !sizes.is_sorted_by(|a, b| a < b)
    {
        return Err(format!(
            "reference_sizes must be 1 to {MAX_LEVELS} increasing sizes, got {sizes:?}"
        ));
    }
    let mut levels: Vec<Level> = Vec::new();
    for &size in sizes.iter().rev() {
        let level = compile(tree, asset, size)?;
        if levels
            .first()
            .is_none_or(|finer| level.1.len() as f32 <= finer.1.len() as f32 * KEEP_SHARE)
        {
            levels.insert(0, level);
        }
    }
    if !asset.trim {
        let size = tree.size();
        return Ok((size.width(), size.height(), levels));
    }
    let bounds = levels.last().unwrap().1.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |b, v| {
            [
                b[0].min(v[0]),
                b[1].min(v[1]),
                b[2].max(v[0]),
                b[3].max(v[1]),
            ]
        },
    );
    for (_, vertices) in &mut levels {
        for vertex in vertices {
            vertex[0] -= bounds[0];
            vertex[1] -= bounds[1];
        }
    }
    Ok((bounds[2] - bounds[0], bounds[3] - bounds[1], levels))
}

/// The `.lvec` file of the levels, coarsest first.
fn encode(width: f32, height: f32, levels: &[Level]) -> Result<Vec<u8>, String> {
    if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
        return Err(format!("Invalid artwork size {width}x{height}"));
    }
    if levels.is_empty() || levels.len() > MAX_LEVELS {
        return Err(format!("{} detail levels", levels.len()));
    }
    let vertices: usize = levels.iter().map(|(_, vertices)| vertices.len()).sum();
    let mut bytes = Vec::with_capacity(20 + levels.len() * 8 + vertices * 36);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&(levels.len() as u32).to_le_bytes());
    let mut previous = 0.;
    for (scale, vertices) in levels {
        if !scale.is_finite() || *scale <= previous {
            return Err("Detail levels must have increasing scales".into());
        }
        previous = *scale;
        if vertices.is_empty() || vertices.len() > MAX_VERTICES || !vertices.len().is_multiple_of(3)
        {
            return Err("Vector artwork exceeds its geometry budget".into());
        }
        bytes.extend_from_slice(&scale.to_le_bytes());
        bytes.extend_from_slice(&(vertices.len() as u32).to_le_bytes());
    }
    for (_, vertices) in levels {
        for value in vertices.iter().flatten() {
            if !value.is_finite() {
                return Err("Non-finite vector geometry".into());
            }
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(bytes)
}

fn run() -> Result<(), String> {
    let manifest = std::env::args()
        .nth(1)
        .ok_or("Pass the vector artwork manifest")?;
    let assets: Vec<Asset> =
        serde_json::from_slice(&fs::read(manifest).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let mut total = 0;
    for asset in &assets {
        let data =
            fs::read(&asset.source).map_err(|e| format!("{}: {e}", asset.source.display()))?;
        let tree = usvg::Tree::from_data(&data, &usvg::Options::default())
            .map_err(|e| format!("{}: {e}", asset.source.display()))?;
        let bytes = levels(&tree, asset)
            .and_then(|(width, height, levels)| encode(width, height, &levels))
            .map_err(|e| format!("{}: {e}", asset.source.display()))?;
        fs::create_dir_all(asset.output.parent().ok_or("Invalid vector output path")?)
            .map_err(|e| e.to_string())?;
        let mut file = fs::File::create(&asset.output).map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        total += bytes.len();
    }
    println!(
        "Compiled {} SVG assets into cached vector geometry ({:.2} MiB).",
        assets.len(),
        total as f64 / 1048576.
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Vector artwork: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="9" fill="none" stroke="black" stroke-width="2"/>
        <path d="M6 18 Q12 2 18 18 Z" fill="#3060ff"/></svg>"##;

    fn asset(reference_sizes: Vec<f32>, trim: bool) -> Asset {
        Asset {
            source: "ring.svg".into(),
            output: "ring.lvec".into(),
            monochrome: false,
            light_ink: false,
            trim,
            reference_sizes,
        }
    }

    fn tree_of(svg: &str) -> usvg::Tree {
        usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default()).unwrap()
    }

    fn tree() -> usvg::Tree {
        tree_of(RING)
    }

    #[test]
    fn a_coarser_level_is_kept_only_when_it_saves_enough_triangles() {
        // Straight edges have nothing to flatten: one level for every size.
        let square = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">
            <rect x="4" y="4" width="16" height="16" fill="white"/></svg>"#;
        let tree = usvg::Tree::from_data(square.as_bytes(), &usvg::Options::default()).unwrap();
        let (_, _, kept) = levels(&tree, &asset(vec![24., 96., 384.], false)).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].0, 16.);
        // Close sizes of a curved shape: the coarser saves too little.
        let (_, _, kept) = levels(&tree_of(RING), &asset(vec![380., 384.], false)).unwrap();
        assert_eq!(kept.iter().map(|level| level.0).collect::<Vec<_>>(), [16.]);
    }

    #[test]
    fn levels_are_coarser_for_smaller_reference_sizes() {
        let (width, height, levels) = levels(&tree(), &asset(vec![24., 96., 384.], false)).unwrap();
        assert_eq!((width, height), (24., 24.));
        let scales: Vec<f32> = levels.iter().map(|(scale, _)| *scale).collect();
        assert_eq!(scales, [1., 4., 16.]);
        let counts: Vec<usize> = levels.iter().map(|(_, v)| v.len()).collect();
        assert!(counts[0] < counts[1] && counts[1] < counts[2], "{counts:?}");
    }

    #[test]
    fn trimmed_levels_share_the_finest_levels_bounds() {
        let (width, height, levels) = levels(&tree(), &asset(vec![24., 384.], true)).unwrap();
        // The ring's outer edge: 2 to 22, flattened slightly inside.
        assert!((19.9..=20.).contains(&width) && (19.9..=20.).contains(&height));
        for (_, vertices) in &levels {
            for vertex in vertices {
                assert!(vertex[0] >= -0.2 && vertex[0] <= width + 0.2);
                assert!(vertex[1] >= -0.2 && vertex[1] <= height + 0.2);
            }
        }
        let min = |level: &[[f32; 9]]| level.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
        assert_eq!(min(&levels[1].1), 0.);
    }

    #[test]
    fn reference_sizes_must_be_increasing() {
        for sizes in [
            vec![],
            vec![96., 48.],
            vec![48., 48.],
            vec![0.],
            vec![f32::NAN],
            vec![1.; 9],
        ] {
            assert!(
                levels(&tree(), &asset(sizes.clone(), false)).is_err(),
                "{sizes:?}"
            );
        }
    }

    #[test]
    fn the_file_lists_every_level_before_their_vertices() {
        let (width, height, levels) = levels(&tree(), &asset(vec![24., 96.], false)).unwrap();
        let bytes = encode(width, height, &levels).unwrap();
        let u32_at =
            |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        let f32_at =
            |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        assert_eq!(&bytes[..8], b"LUMAVEC2");
        assert_eq!((f32_at(8), f32_at(12), u32_at(16)), (24., 24., 2));
        assert_eq!((f32_at(20), u32_at(24) as usize), (1., levels[0].1.len()));
        assert_eq!((f32_at(28), u32_at(32) as usize), (4., levels[1].1.len()));
        let vertices = levels[0].1.len() + levels[1].1.len();
        assert_eq!(bytes.len(), 36 + vertices * 36);
        assert_eq!(f32_at(36), levels[0].1[0][0]);
        assert_eq!(f32_at(36 + levels[0].1.len() * 36), levels[1].1[0][0]);
        // Out of order, or with a non-finite value, nothing is written.
        assert!(encode(width, height, &[levels[1].clone(), levels[0].clone()]).is_err());
        let mut broken = levels.clone();
        broken[0].1[0][4] = f32::NAN;
        assert!(encode(width, height, &broken).is_err());
        assert!(encode(0., height, &levels).is_err());
    }
}
