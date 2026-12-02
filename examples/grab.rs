//! `grab FILE.png`: the X screen (`DISPLAY`) written as a PNG. For tests/walkthrough.sh, which
//! drives the window on a virtual screen and keeps a picture of each step (Linux only).

#[cfg(target_os = "linux")]
fn main() {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
    let Some(out) = std::env::args().nth(1) else {
        eprintln!("grab FILE.png: the screen, as a PNG");
        std::process::exit(2);
    };
    let (conn, screen) = x11rb::connect(None).expect("no X screen (DISPLAY)");
    let root = &conn.setup().roots[screen];
    let (w, h) = (root.width_in_pixels, root.height_in_pixels);
    let image = conn.get_image(ImageFormat::Z_PIXMAP, root.root, 0, 0, w, h, !0).unwrap().reply().unwrap();
    // (the screen's pixels: blue, green, red and a spare byte each)
    let rgb: Vec<u8> = image.data.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
    let file = std::fs::File::create(&out).expect("the PNG could not be written");
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    png.set_color(png::ColorType::Rgb);
    png.write_header().unwrap().write_image_data(&rgb).unwrap();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("grab: Linux (X) only");
    std::process::exit(2);
}
