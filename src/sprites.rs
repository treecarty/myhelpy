//! Sprite sheet loading. Sheets are vertical strips of square cells
//! (cell size == sheet width). Frames are premultiplied BGRA (wl_shm ARGB8888).

use image::{imageops, RgbaImage};

// Flat frame indices.
pub const DANCE_FIRST: usize = 0; // epic.png, 4 frames
pub const DANCE_LEN: usize = 4;
pub const JUMP_FIRST: usize = 4; // jumping.png, 4 frames; [0] is the standing pose
pub const STAND: usize = JUMP_FIRST;
// Character-POV names: right.png faces screen-left, left.png faces screen-right.
pub const FACE_LEFT_FIRST: usize = 8; // from right.png
pub const FACE_RIGHT_FIRST: usize = 10; // from left.png
const TOTAL: usize = 12;

const SHEETS: [&[u8]; 4] = [
    include_bytes!("../assets/epic.png"),
    include_bytes!("../assets/jumping.png"),
    include_bytes!("../assets/right.png"), // -> FACE_LEFT_FIRST
    include_bytes!("../assets/left.png"),  // -> FACE_RIGHT_FIRST
];

pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>,
    /// Tight box around visible pixels, in buffer pixels (x, y, w, h).
    #[allow(dead_code)] // Wayland only (click region)
    pub opaque: (i32, i32, i32, i32),
}

/// Source frames, cropped to one shared box so every frame stays aligned.
pub struct Sprites {
    cells: Vec<RgbaImage>,
    pub crop_w: u32,
    pub crop_h: u32,
}

impl Sprites {
    pub fn load() -> Self {
        let mut cells = Vec::with_capacity(TOTAL);
        for bytes in SHEETS {
            let sheet = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                .expect("bad sprite sheet")
                .to_rgba8();
            let cell = sheet.width();
            for i in 0..sheet.height() / cell {
                cells.push(imageops::crop_imm(&sheet, 0, i * cell, cell, cell).to_image());
            }
        }
        assert_eq!(cells.len(), TOTAL, "unexpected number of sprite cells");

        // Union of visible pixels over all frames.
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for c in &cells {
            for (x, y, p) in c.enumerate_pixels() {
                if p[3] > 8 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
        let cells = cells
            .iter()
            .map(|c| {
                let mut c = imageops::crop_imm(c, x0, y0, cw, ch).to_image();
                for p in c.pixels_mut() {
                    // premultiply
                    let a = p[3] as u32;
                    for k in 0..3 {
                        p[k] = ((p[k] as u32 * a + 127) / 255) as u8;
                    }
                }
                c
            })
            .collect();
        Sprites { cells, crop_w: cw, crop_h: ch }
    }

    /// Logical size of the pet window for a given --scale.
    pub fn logical_size(&self, scale: f32) -> (i32, i32) {
        (
            (self.crop_w as f32 * scale).round().max(1.0) as i32,
            (self.crop_h as f32 * scale).round().max(1.0) as i32,
        )
    }

    /// Render every frame at `logical * buffer_scale` pixels.
    pub fn render(&self, scale: f32, buffer_scale: i32, opacity: u32) -> Vec<Frame> {
        let op = opacity.clamp(1, 100);
        let (lw, lh) = self.logical_size(scale);
        let (w, h) = ((lw * buffer_scale) as u32, (lh * buffer_scale) as u32);
        self.cells
            .iter()
            .map(|c| {
                let r = imageops::resize(c, w, h, imageops::FilterType::Lanczos3);
                let mut data = Vec::with_capacity((w * h * 4) as usize);
                let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
                for (x, y, p) in r.enumerate_pixels() {
                    // Lanczos can overshoot: keep colour <= alpha.
                    let a = p[3];
                    let f = |c: u8| ((c.min(a) as u32 * op + 50) / 100) as u8;
                    let a = ((a as u32 * op + 50) / 100) as u8;
                    data.extend_from_slice(&[f(p[2]), f(p[1]), f(p[0]), a]);
                    if a > 8 {
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x);
                        y1 = y1.max(y);
                    }
                }
                let opaque = if x1 >= x0 {
                    (x0 as i32, y0 as i32, (x1 - x0 + 1) as i32, (y1 - y0 + 1) as i32)
                } else {
                    (0, 0, w as i32, h as i32)
                };
                Frame { w: w as i32, h: h as i32, data, opaque }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_twelve_frames_and_dumps_contact_sheet() {
        let s = Sprites::load();
        let frames = s.render(0.4, 1, 100);
        assert_eq!(frames.len(), 12);
        let (w, h) = (frames[0].w as u32, frames[0].h as u32);
        let mut sheet = RgbaImage::from_pixel(w * 6, h * 2, image::Rgba([40, 40, 40, 255]));
        for (i, f) in frames.iter().enumerate() {
            for (n, px) in f.data.chunks_exact(4).enumerate() {
                let (x, y) = ((n as u32 % w) + (i as u32 % 6) * w, (n as u32 / w) + (i as u32 / 6) * h);
                let a = px[3] as u32;
                let bg = 40u32;
                let over = |c: u8| (c as u32 + bg * (255 - a) / 255).min(255) as u8;
                sheet.put_pixel(x, y, image::Rgba([over(px[2]), over(px[1]), over(px[0]), 255]));
            }
        }
        if let Ok(dir) = std::env::var("SHEET_OUT") {
            sheet.save(dir).unwrap();
        }
    }
}
