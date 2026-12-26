use resvg::{tiny_skia, usvg};
use std::{env, error::Error, fs, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=assets");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let options = usvg::Options::default();
    let resolvers = usvg::Resolvers::default();
    for entry in fs::read_dir("assets")? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "svg") {
            continue;
        }
        let tree = usvg::Tree::from_data(&fs::read(&path)?, &options, &resolvers)?;
        // Match GPUI's 2× SVG sampling. All artwork has explicit layout bounds.
        let size = tree
            .size()
            .scale_by(2.)
            .ok_or("invalid artwork size")?
            .to_int_size();
        let mut bitmap =
            tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("invalid bitmap size")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(2., 2.),
            &mut bitmap.as_mut(),
        );

        // GPUI takes straight BGRA, while tiny-skia returns premultiplied RGBA.
        for pixel in bitmap.data_mut().as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            let alpha = pixel[3];
            if alpha != 0 && alpha != 255 {
                for channel in &mut pixel[..3] {
                    *channel = (f32::from(*channel) / (f32::from(alpha) / 255.)) as u8;
                }
            }
        }
        let mut file = fs::File::create(output.join(entry.file_name()).with_extension("bgra"))?;
        file.write_all(&size.width().to_le_bytes())?;
        file.write_all(&size.height().to_le_bytes())?;
        file.write_all(bitmap.data())?;
    }
    Ok(())
}
