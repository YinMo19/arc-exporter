use crate::cancel;
use anyhow::{Context, Result};
use lz4_flex::frame::{FrameDecoder, FrameEncoder};
use rayon::prelude::*;
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, Write},
    ops::Range,
    path::Path,
};
use tempfile::{SpooledTempFile, spooled_tempfile_in};

const DIRECT_BYTES: u64 = 32 * 1024 * 1024;

fn write_rgb(pixels: &Pixmap, columns: Range<u32>, out: &mut impl Write) -> Result<()> {
    let width = pixels.width() as usize;
    let start = columns.start as usize * 4;
    let end = columns.end as usize * 4;
    let mut rgb = vec![0; (end - start) / 4 * 3];
    for row in pixels.data().chunks_exact(width * 4) {
        cancel::check()?;
        for (out, px) in rgb
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(row[start..end].as_chunks::<4>().0)
        {
            out.copy_from_slice(&px[..3]);
        }
        out.write_all(&rgb)?;
    }
    Ok(())
}

struct Strip {
    row_bytes: usize,
    data: FrameDecoder<BufReader<SpooledTempFile>>,
}

fn render_strip(
    tree: &usvg::Tree,
    x: Range<u32>,
    w: u32,
    h: u32,
    scale: f32,
    dir: &Path,
) -> Result<Strip> {
    // Keep the rasterizer's antialiasing clip outside the part we copy.
    let left = x.start.saturating_sub(16);
    let right = (x.end + 16).min(w);
    let mut pixels = Pixmap::new(right - left, h).context("invalid PNG strip dimensions")?;
    for node in tree.root().children() {
        cancel::check()?;
        let Some(bounds) = node.abs_layer_bounding_box() else {
            continue;
        };
        if bounds.right() * scale + 1. < x.start as f32
            || bounds.left() * scale - 1. >= x.end as f32
        {
            continue;
        }
        // render_node places its bounding box at the origin. Restore its sheet position.
        let transform = Transform::from_scale(scale, scale)
            .pre_translate(bounds.x(), bounds.y())
            .post_translate(-(left as f32), 0.);
        resvg::render_node(node, transform, &mut pixels.as_mut());
    }
    // Retain at most 1 MiB of compressed data per column in memory. Larger
    // strips spill into the destination's staging directory.
    let mut cache = FrameEncoder::new(spooled_tempfile_in(1024 * 1024, dir));
    write_rgb(&pixels, x.start - left..x.end - left, &mut cache)?;
    let mut data = cache.finish()?;
    data.rewind()?;
    Ok(Strip {
        row_bytes: (x.end - x.start) as usize * 3,
        data: FrameDecoder::new(BufReader::new(data)),
    })
}

#[derive(Default)]
pub(super) struct Raster {
    pub images: HashMap<&'static str, usvg::ImageKind>,
    pub column_starts: Vec<u32>,
}

impl Raster {
    pub fn save(self, path: &Path, svg: String, w: u32, h: u32, scale: u32) -> Result<()> {
        let Self {
            images,
            column_starts,
        } = self;
        let tree = {
            let mut options = usvg::Options::default();
            options.image_href_resolver.resolve_string =
                Box::new(move |id, _| images.get(id).cloned());
            usvg::Tree::from_str(&svg, &options)?
        };
        drop(svg);

        let mut out = BufWriter::new(File::create(path)?);
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_compression(png::Compression::Balanced);
        let mut writer = encoder.write_header()?;
        let mut stream = writer.stream_writer_with_size(128 * 1024)?;
        if u64::from(w) * u64::from(h) * 4 <= DIRECT_BYTES || column_starts.len() <= 1 {
            let mut pixels = Pixmap::new(w, h).context("invalid PNG dimensions")?;
            resvg::render(
                &tree,
                Transform::from_scale(scale as f32, scale as f32),
                &mut pixels.as_mut(),
            );
            write_rgb(&pixels, 0..w, &mut stream)?;
        } else {
            // Cut in the gap just before each column's clip so adjacent strips
            // can skip the whole group, including its full-height masks.
            let edges: Vec<_> = std::iter::once(0)
                .chain(column_starts.iter().skip(1).map(|x| (x - 1) * scale))
                .chain([w])
                .collect();
            write_strips(
                tree,
                &edges,
                h,
                scale,
                path.parent().context("PNG has no output directory")?,
                &mut stream,
            )?;
        }
        stream.finish()?;
        writer.finish()?;
        out.flush()?;
        Ok(())
    }
}

fn write_strips(
    tree: usvg::Tree,
    edges: &[u32],
    h: u32,
    scale: u32,
    dir: &Path,
    out: &mut impl Write,
) -> Result<()> {
    let w = *edges.last().context("missing chart columns")?;
    // Each worker also owns the rasterizer's intermediate clip and mask layers.
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    let mut strips: Vec<_> = pool.install(|| {
        edges
            .par_windows(2)
            .map(|pair| render_strip(&tree, pair[0]..pair[1], w, h, scale as f32, dir))
            .collect::<Result<_>>()
    })?;
    drop(tree);

    // PNG needs full scanlines. Read one row from each losslessly cached strip in order.
    let mut row = vec![0; w as usize * 3];
    for _ in 0..h {
        cancel::check()?;
        let mut remaining = row.as_mut_slice();
        for strip in &mut strips {
            let (part, tail) = remaining.split_at_mut(strip.row_bytes);
            strip.data.read_exact(part)?;
            remaining = tail;
        }
        out.write_all(&row)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_preserve_scanlines_and_cross_column_layers() -> Result<()> {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="32">
            <defs><clipPath id="c"><rect x="5" y="2" width="94" height="26"/></clipPath></defs>
            <rect width="120" height="32" fill="#8294aa"/>
            <g clip-path="url(#c)" opacity=".75">
                <rect x="9" y="4" width="105" height="18" fill="#bda938"/>
                <path d="M17 6H80V15H17Z" fill="#a32219"/>
            </g>
            <rect x="100" y="22" width="20" height="10" fill="#462712"/>
        </svg>"##;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default())?;
        let mut reference = Pixmap::new(240, 64).unwrap();
        resvg::render(
            &tree,
            Transform::from_scale(2., 2.),
            &mut reference.as_mut(),
        );
        let expected: Vec<_> = reference
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| &p[..3])
            .copied()
            .collect();

        let dir = tempfile::tempdir()?;
        let mut actual = Vec::new();
        write_strips(tree, &[0, 66, 151, 240], 64, 2, dir.path(), &mut actual)?;
        assert_eq!(actual, expected);
        Ok(())
    }
}
