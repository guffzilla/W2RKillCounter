use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

const SIDE: usize = 12;

fn main() {
    const SOURCE: &str = "assets/rank-icons.png";
    println!("cargo:rerun-if-changed={SOURCE}");
    let mut decoder =
        png::Decoder::new(BufReader::new(File::open(SOURCE).expect("rank icon sheet")));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("PNG header");
    let mut image = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut image).expect("PNG pixels");
    let (width, height) = (info.width as usize, info.height as usize);

    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        other => panic!("expected a color icon sheet, got {other:?}"),
    };
    let pixel = |x, y| -> Option<[u8; 4]> {
        let offset: usize = (y * width + x) * channels;
        let [r, g, b] = image[offset..offset + 3].try_into().unwrap();
        let alpha = if channels == 4 {
            image[offset + 3]
        } else {
            255
        };
        let magenta = r > 130 && b > 100 && g < r / 2 && g < b / 2;
        // Make the dark outline and shadow transparent at the small HUD size.
        let luminance = (54 * u16::from(r) + 183 * u16::from(g) + 19 * u16::from(b)) / 256;
        let matte = luminance < 44;
        (alpha > 12 && !magenta && !matte).then_some([r, g, b, alpha])
    };

    let mut badges = Vec::with_capacity(4 * SIDE * SIDE * 4);
    for row in 0..2 {
        for column in 0..2 {
            let (left, right) = (column * width / 2, (column + 1) * width / 2);
            let (top, bottom) = (row * height / 2, (row + 1) * height / 2);
            let (mut x0, mut y0, mut x1, mut y1) = (right, bottom, left, top);
            for y in top..bottom {
                for x in left..right {
                    if pixel(x, y).is_some_and(|color| color[3] >= 144) {
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x + 1);
                        y1 = y1.max(y + 1);
                    }
                }
            }
            assert!(x1 > x0 && y1 > y0, "empty rank icon at {row}, {column}");
            let (w, h) = (x1 - x0, y1 - y0);
            let longest = w.max(h);
            let dst_w = (w * SIDE).div_ceil(longest);
            let dst_h = (h * SIDE).div_ceil(longest);
            let (pad_x, pad_y) = ((SIDE - dst_w) / 2, (SIDE - dst_h) / 2);
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let color =
                        if x >= pad_x && x < pad_x + dst_w && y >= pad_y && y < pad_y + dst_h {
                            let sx = x0 + (2 * (x - pad_x) + 1) * w / (2 * dst_w);
                            let sy = y0 + (2 * (y - pad_y) + 1) * h / (2 * dst_h);
                            pixel(sx, sy).unwrap_or([0; 4])
                        } else {
                            [0; 4]
                        };
                    badges.extend_from_slice(&color);
                }
            }
        }
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    std::fs::write(out.join("rank-icons.rgba"), badges).expect("write embedded badges");
}
