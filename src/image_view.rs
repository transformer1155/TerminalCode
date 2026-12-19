//! In-terminal image viewer using Unicode half blocks (no terminal graphics
//! protocol required). Each cell shows two vertically stacked pixels.

use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::Frame;

#[derive(Clone, Debug)]
pub struct ImageView {
    pub path: PathBuf,
    image: DynamicImage,
    /// Percentage, 100 = fit to pane.
    pub zoom: u32,
    cache: Option<Cache>,
}

#[derive(Clone, Debug)]
struct Cache {
    width: u16,
    height: u16,
    zoom: u32,
    image: RgbaImage,
}

impl ImageView {
    pub fn open(path: &Path) -> Result<Self, String> {
        let image = image::open(path).map_err(|err| err.to_string())?;
        Ok(Self {
            path: path.to_path_buf(),
            image,
            zoom: 100,
            cache: None,
        })
    }

    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom + 10).min(400);
        self.cache = None;
    }

    pub fn zoom_out(&mut self) {
        self.zoom = self.zoom.saturating_sub(10).max(10);
        self.cache = None;
    }

    pub fn reset_zoom(&mut self) {
        self.zoom = 100;
        self.cache = None;
    }

    fn ensure_cache(&mut self, width: u16, height: u16) {
        if width == 0 || height == 0 {
            return;
        }
        let up_to_date = self
            .cache
            .as_ref()
            .map(|cache| cache.width == width && cache.height == height && cache.zoom == self.zoom)
            .unwrap_or(false);
        if up_to_date {
            return;
        }
        let cols = width as f32;
        let rows = (height as f32) * 2.0;
        let scale_x = cols / self.image.width() as f32;
        let scale_y = rows / self.image.height() as f32;
        let fit = scale_x.min(scale_y).max(0.01);
        let zoom = self.zoom as f32 / 100.0;
        let draw_width = ((self.image.width() as f32 * fit * zoom).round() as u32).max(1);
        let draw_height = ((self.image.height() as f32 * fit * zoom).round() as u32).max(1);
        let resized = self
            .image
            .resize_exact(draw_width, draw_height, FilterType::Triangle)
            .to_rgba8();
        self.cache = Some(Cache {
            width,
            height,
            zoom: self.zoom,
            image: resized,
        });
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, background: Color) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        self.ensure_cache(area.width, area.height);
        let buffer = frame.buffer_mut();
        for row in 0..area.height {
            for col in 0..area.width {
                let cell = (col, row);
                let mut fg = background;
                let mut bg = background;
                if let Some(cache) = &self.cache {
                    let img = &cache.image;
                    let offset_x = (area.width as i32 - img.width() as i32) / 2;
                    let offset_y = ((area.height as i32 * 2) - img.height() as i32) / 2;
                    let x = col as i32 - offset_x;
                    let top_y = row as i32 * 2 - offset_y;
                    let bottom_y = top_y + 1;
                    if x >= 0 && x < img.width() as i32 {
                        if top_y >= 0 && top_y < img.height() as i32 {
                            let p = img.get_pixel(x as u32, top_y as u32);
                            fg = Color::Rgb(p[0], p[1], p[2]);
                        }
                        if bottom_y >= 0 && bottom_y < img.height() as i32 {
                            let p = img.get_pixel(x as u32, bottom_y as u32);
                            bg = Color::Rgb(p[0], p[1], p[2]);
                        }
                    }
                }
                let x = area.x + cell.0;
                let y = area.y + cell.1;
                let target = &mut buffer[(x, y)];
                target.set_symbol("▀");
                target.set_style(Style::default().fg(fg).bg(bg));
            }
        }
    }
}
