//! Project-owned PNG inputs for tileable surface materials.
use crate::model::{Result, invalid};
use std::{fs::File, io::BufReader, path::Path};

pub(crate) fn decode(path: &Path, side: &mut u32, rgb: bool) -> Result<(Vec<u8>, usize)> {
    let error = |message: String| invalid(format!("Material image {}: {message}", path.display()));
    let file = File::open(path).map_err(|e| error(e.to_string()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| error(e.to_string()))?;
    let (width, height) = reader.info().size();
    if !width.is_power_of_two()
        || width != height
        || !(64..=2048).contains(&width)
        || (*side != 0 && *side != width)
    {
        return Err(error(
            "Expected matching square power-of-two PNGs (64–2048)".into(),
        ));
    }
    let mut bytes = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| error("PNG too large".into()))?
    ];
    let frame = reader
        .next_frame(&mut bytes)
        .map_err(|e| error(e.to_string()))?;
    let channels = frame.color_type.samples();
    if frame.width != width
        || frame.height != height
        || (rgb && channels < 3)
        || frame.bit_depth != png::BitDepth::Eight
    {
        return Err(error(
            "Expected a full-size RGB map or grayscale height".into(),
        ));
    }
    *side = width;
    Ok((bytes, channels))
}
