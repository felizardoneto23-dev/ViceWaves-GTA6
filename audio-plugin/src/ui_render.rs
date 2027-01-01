//! AAA Automotive Minimal RGBA8 HUD renderer using embedded open-source fonts:
//! - Barlow Condensed Bold (display brand mark)
//! - Inter SemiBold & Inter Regular (clean console UI typography)
//! - JetBrains Mono Medium (tabular timecodes, volume readout, and native HUD keycaps)
//!
//! Zero cliché neon gradients — clean matte charcoal surfaces, subtle hairline borders,
//! crisp white focus hierarchy, and 100% DLSS-FG-safe streaming into `vise.ui.canvas_*`.

use crate::stations::StationMode;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::RgbaImage;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::OnceLock;

pub const TILE_DIM: u32 = 236;
pub const TILE_BYTES: usize = (TILE_DIM as usize) * (TILE_DIM as usize) * 4;

pub const HEADER_W: u32 = 1024;
pub const HEADER_H: u32 = 300;
pub const HEADER_BYTES: usize = (HEADER_W as usize) * (HEADER_H as usize) * 4;

pub const FOOTER_W: u32 = 1024;
pub const FOOTER_H: u32 = 88;
pub const FOOTER_BYTES: usize = (FOOTER_W as usize) * (FOOTER_H as usize) * 4;

pub const TOAST_W: u32 = 400;
pub const TOAST_H: u32 = 72;
pub const TOAST_BYTES: usize = (TOAST_W as usize) * (TOAST_H as usize) * 4;

pub const MODAL_W: u32 = 560;
pub const MODAL_H: u32 = 392;
pub const MODAL_BYTES: usize = (MODAL_W as usize) * (MODAL_H as usize) * 4;

static BARLOW_BOLD_BYTES: &[u8] = include_bytes!("../assets/fonts/BarlowCondensed-Bold.ttf");
static INTER_SEMIBOLD_BYTES: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
static INTER_REGULAR_BYTES: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
static JETBRAINS_MONO_BYTES: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");

struct UiFonts {
    display: FontRef<'static>,
    semibold: FontRef<'static>,
    regular: FontRef<'static>,
    mono: FontRef<'static>,
}

static FONTS: OnceLock<UiFonts> = OnceLock::new();

fn fonts() -> &'static UiFonts {
    FONTS.get_or_init(|| UiFonts {
        display: FontRef::try_from_slice(BARLOW_BOLD_BYTES)
            .expect("valid embedded BarlowCondensed-Bold.ttf"),
        semibold: FontRef::try_from_slice(INTER_SEMIBOLD_BYTES)
            .expect("valid embedded Inter-SemiBold.ttf"),
        regular: FontRef::try_from_slice(INTER_REGULAR_BYTES)
            .expect("valid embedded Inter-Regular.ttf"),
        mono: FontRef::try_from_slice(JETBRAINS_MONO_BYTES)
            .expect("valid embedded JetBrainsMono-Medium.ttf"),
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub fn with_alpha(self, a: u8) -> Self {
        Self(self.0, self.1, self.2, a)
    }

    pub fn scale_rgb(self, factor: f32) -> Self {
        Self(
            ((self.0 as f32) * factor).clamp(0.0, 255.0) as u8,
            ((self.1 as f32) * factor).clamp(0.0, 255.0) as u8,
            ((self.2 as f32) * factor).clamp(0.0, 255.0) as u8,
            self.3,
        )
    }
}

pub fn parse_hex_rgba(hex: &str) -> Rgba {
    let bytes = hex.as_bytes();
    if bytes.len() == 7 && bytes[0] == b'#' {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&hex[1..3], 16),
            u8::from_str_radix(&hex[3..5], 16),
            u8::from_str_radix(&hex[5..7], 16),
        ) {
            return Rgba(r, g, b, 255);
        }
    }
    Rgba(161, 161, 170, 255)
}

pub fn format_time(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Maior fator das superficies do F3 (define o tamanho dos buffers fixos).
pub const UI_SS_MAX: u32 = 2;

/// Fator inicial em MILESIMOS. Assim que o Luau sabe a altura da tela ele pede o fator exato
/// (1333 em 1440p), e cada pixel desenhado vira um pixel da tela. Esticar ou encolher a imagem
/// depois de pronta e o que serrilhava as letras.
pub const UI_SS_DEFAULT_MILLI: u32 = 1500;
/// Teto que cabe nos 8 MB de memoria que o VISE da a cada script.
const UI_SS_LIMIT_MILLI: u32 = 1500;

static UI_SS_MILLI: AtomicU32 = AtomicU32::new(UI_SS_DEFAULT_MILLI);
/// Lado, em pixels da tela, de cada cartao de radio do F3.
static TILE_PX: AtomicU32 = AtomicU32::new(TILE_DIM);

pub fn ui_ss_milli() -> u32 {
    UI_SS_MILLI.load(Ordering::Relaxed)
}

pub fn ui_ss() -> f32 {
    ui_ss_milli() as f32 / 1000.0
}

pub fn set_ui_ss_milli(v: u32) {
    UI_SS_MILLI.store(v.clamp(850, UI_SS_LIMIT_MILLI), Ordering::Relaxed);
}

pub fn tile_px() -> u32 {
    TILE_PX.load(Ordering::Relaxed)
}

pub fn set_tile_px(v: u32) {
    TILE_PX.store(v.clamp(96, TILE_DIM), Ordering::Relaxed);
}

/// Tamanho logico -> pixels. O Luau faz a MESMA conta com inteiros (`ui_px`): se divergir em 1
/// pixel a imagem sai torta.
fn scaled(v: u32) -> u32 {
    (v * ui_ss_milli() + 500) / 1000
}

pub fn header_dims() -> (u32, u32) {
    (scaled(HEADER_W), scaled(HEADER_H))
}
pub fn footer_dims() -> (u32, u32) {
    (scaled(FOOTER_W), scaled(FOOTER_H))
}
pub fn toast_dims() -> (u32, u32) {
    (scaled(TOAST_W), scaled(TOAST_H))
}
pub fn modal_dims() -> (u32, u32) {
    (scaled(MODAL_W), scaled(MODAL_H))
}
pub fn modal_bytes() -> usize {
    let (w, h) = modal_dims();
    (w as usize) * (h as usize) * 4
}
pub fn header_bytes() -> usize {
    let (w, h) = header_dims();
    (w as usize) * (h as usize) * 4
}
pub fn footer_bytes() -> usize {
    let (w, h) = footer_dims();
    (w as usize) * (h as usize) * 4
}
pub fn toast_bytes() -> usize {
    let (w, h) = toast_dims();
    (w as usize) * (h as usize) * 4
}

/// Tela de desenho. As coordenadas que os chamadores passam sao LOGICAS (layout em 1x);
/// `ss` converte para pixels fisicos, entao o mesmo layout sai em qualquer resolucao.
struct Canvas {
    w: u32,
    h: u32,
    ss: f32,
    data: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self::with_ss(w, h, 1.0)
    }

    /// `w` e `h` sao logicos; o buffer tem `w*ss` x `h*ss` pixels (arredondado).
    fn with_ss(w: u32, h: u32, ss: f32) -> Self {
        let (pw, ph) = ((w as f32 * ss).round() as u32, (h as f32 * ss).round() as u32);
        Self::with_pixels(pw, ph, ss)
    }

    /// Superficie do F3 no fator atual, com o tamanho exato que o Luau calcula.
    fn for_ui(w: u32, h: u32) -> Self {
        Self::with_pixels(scaled(w), scaled(h), ui_ss())
    }

    fn with_pixels(pw: u32, ph: u32, ss: f32) -> Self {
        Self {
            w: pw,
            h: ph,
            ss,
            data: vec![0u8; (pw as usize) * (ph as usize) * 4],
        }
    }

    #[inline]
    fn blend_pixel(&mut self, x: i32, y: i32, color: Rgba, coverage: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let sa = (color.3 as f32 / 255.0) * coverage.clamp(0.0, 1.0);
        if sa <= 0.001 {
            return;
        }
        let idx = ((y as usize) * (self.w as usize) + (x as usize)) * 4;
        let da = self.data[idx + 3] as f32 / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0001 {
            return;
        }
        let inv_sa = 1.0 - sa;
        self.data[idx] =
            ((color.0 as f32 * sa + self.data[idx] as f32 * da * inv_sa) / out_a).clamp(0.0, 255.0)
                as u8;
        self.data[idx + 1] = ((color.1 as f32 * sa + self.data[idx + 1] as f32 * da * inv_sa)
            / out_a)
            .clamp(0.0, 255.0) as u8;
        self.data[idx + 2] = ((color.2 as f32 * sa + self.data[idx + 2] as f32 * da * inv_sa)
            / out_a)
            .clamp(0.0, 255.0) as u8;
        self.data[idx + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        let s = self.ss;
        let (x, y, w, h) = (x * s, y * s, w * s, h * s);
        let x0 = (x.floor() as i32).max(0);
        let y0 = (y.floor() as i32).max(0);
        let x1 = ((x + w).ceil() as i32).min(self.w as i32);
        let y1 = ((y + h).ceil() as i32).min(self.h as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_pixel(px, py, color, 1.0);
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgba) {
        let s = self.ss;
        let (cx, cy, radius) = (cx * s, cy * s, radius * s);
        let x0 = ((cx - radius).floor() as i32 - 1).max(0);
        let y0 = ((cy - radius).floor() as i32 - 1).max(0);
        let x1 = ((cx + radius).ceil() as i32 + 1).min(self.w as i32);
        let y1 = ((cy + radius).ceil() as i32 + 1).min(self.h as i32);
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let cov = (0.5 - (dx.hypot(dy) - radius)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, color: Rgba) {
        if radius <= 0.0 || thickness <= 0.0 {
            return;
        }
        let s = self.ss;
        let (cx, cy, radius, thickness) = (cx * s, cy * s, radius * s, thickness * s);
        let half_t = thickness * 0.5;
        let outer_r = radius + half_t;
        let x0 = ((cx - outer_r).floor() as i32 - 1).max(0);
        let y0 = ((cy - outer_r).floor() as i32 - 1).max(0);
        let x1 = ((cx + outer_r).ceil() as i32 + 1).min(self.w as i32);
        let y1 = ((cy + outer_r).ceil() as i32 + 1).min(self.h as i32);
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = dx.hypot(dy) - radius;
                let outer = (0.5 - (dist - half_t)).clamp(0.0, 1.0);
                let inner = (0.5 + (dist + half_t)).clamp(0.0, 1.0);
                let cov = outer * inner;
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    fn fill_radial_glow(&mut self, cx: f32, cy: f32, radius: f32, color: Rgba) {
        if radius <= 0.0 || color.3 == 0 {
            return;
        }
        let s = self.ss;
        let (cx, cy, radius) = (cx * s, cy * s, radius * s);
        let x0 = (cx - radius).floor().max(0.0) as i32;
        let y0 = (cy - radius).floor().max(0.0) as i32;
        let x1 = ((cx + radius).ceil() as i32).min(self.w as i32);
        let y1 = ((cy + radius).ceil() as i32).min(self.h as i32);
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = dx.hypot(dy) / radius;
                if d < 1.0 {
                    let falloff = (1.0 - d) * (1.0 - d);
                    self.blend_pixel(px, py, color, falloff);
                }
            }
        }
    }

    /// Clean, neutral studio broadcast cover art shared by F3 tiles and native wheel tiles.
    fn draw_live_broadcast_art(
        &mut self,
        accent: Rgba,
        badge: &str,
        cx: f32,
        cy: f32,
        medallion_r: f32,
    ) {
        let f = fonts();
        self.fill_vertical_gradient(
            0.0,
            0.0,
            TILE_DIM as f32,
            TILE_DIM as f32,
            accent.scale_rgb(0.50).with_alpha(255),
            accent.scale_rgb(0.12).with_alpha(255),
            1.0,
        );
        self.fill_radial_glow(cx, cy - 18.0, 148.0, accent.with_alpha(38));

        // Three delicate concentric broadcast wave rings
        self.stroke_circle(cx, cy, medallion_r + 16.0, 1.1, Rgba(255, 255, 255, 24));
        self.stroke_circle(cx, cy, medallion_r + 34.0, 1.1, Rgba(255, 255, 255, 15));
        self.stroke_circle(cx, cy, medallion_r + 54.0, 1.1, Rgba(255, 255, 255, 9));

        // Centered dark matte glass medallion
        self.fill_circle(cx, cy, medallion_r, Rgba(18, 21, 28, 245));
        self.stroke_circle(cx, cy, medallion_r, 1.1, Rgba(255, 255, 255, 52));
        self.stroke_circle(cx, cy, medallion_r - 3.0, 1.4, accent.with_alpha(155));

        let trimmed = badge.trim();
        let display_badge = if trimmed.is_empty() {
            "LIVE".to_string()
        } else {
            trimmed.to_uppercase()
        };
        let max_w = medallion_r * 1.62;
        let mut badge_px = 42.0f32;
        let mut tracking = 0.8f32;
        for (cand_px, cand_tr) in [(42.0, 0.8), (36.0, 0.7), (30.0, 0.6), (24.0, 0.5)] {
            badge_px = cand_px;
            tracking = cand_tr;
            if measure_text_width(&f.display, badge_px, &display_badge, tracking) <= max_w {
                break;
            }
        }
        let fit_badge = ellipsize(&f.display, badge_px, &display_badge, max_w);
        let btw = measure_text_width(&f.display, badge_px, &fit_badge, tracking);
        self.draw_text_tracked(
            &f.display,
            badge_px,
            cx - btw * 0.5,
            cy + badge_px * 0.14,
            &fit_badge,
            Rgba(248, 248, 250, 255),
            tracking,
        );

        let is_fm_freq = trimmed.contains('.') && trimmed.bytes().any(|b| b.is_ascii_digit());
        let micro = if is_fm_freq { "FM" } else { "RADIO" };
        let micro_px = 10.5f32;
        let mtw = measure_text_width(&f.semibold, micro_px, micro, 1.2);
        self.draw_text_tracked(
            &f.semibold,
            micro_px,
            cx - mtw * 0.5,
            cy + 20.0,
            micro,
            Rgba(168, 172, 182, 230),
            1.2,
        );

        self.fill_rounded_rect(cx - 12.0, cy + 27.5, 24.0, 2.5, 1.25, accent.with_alpha(230));
    }

    fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let s = self.ss;
        let (x, y, w, h, radius) = (x * s, y * s, w * s, h * s, radius * s);
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let hx = w * 0.5 - r;
        let hy = h * 0.5 - r;

        let x0 = (x.floor() as i32 - 1).max(0);
        let y0 = (y.floor() as i32 - 1).max(0);
        let x1 = ((x + w).ceil() as i32 + 1).min(self.w as i32);
        let y1 = ((y + h).ceil() as i32 + 1).min(self.h as i32);

        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            let dy_pos = dy.max(0.0);
            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                let dist = dx.max(0.0).hypot(dy_pos) + dx.max(dy).min(0.0) - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        thickness: f32,
        color: Rgba,
    ) {
        if w <= 0.0 || h <= 0.0 || thickness <= 0.0 {
            return;
        }
        let s = self.ss;
        let (x, y, w, h, radius, thickness) = (x * s, y * s, w * s, h * s, radius * s, thickness * s);
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let hx = w * 0.5 - r;
        let hy = h * 0.5 - r;

        let x0 = (x.floor() as i32 - 1).max(0);
        let y0 = (y.floor() as i32 - 1).max(0);
        let x1 = ((x + w).ceil() as i32 + 1).min(self.w as i32);
        let y1 = ((y + h).ceil() as i32 + 1).min(self.h as i32);

        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            let dy_pos = dy.max(0.0);
            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                let dist = dx.max(0.0).hypot(dy_pos) + dx.max(dy).min(0.0) - r;
                let outer = (0.5 - dist).clamp(0.0, 1.0);
                let inner = (dist + thickness + 0.5).clamp(0.0, 1.0);
                let cov = outer * inner;
                if cov > 0.0 {
                    self.blend_pixel(px, py, color, cov);
                }
            }
        }
    }

    fn fill_vertical_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top: Rgba,
        bottom: Rgba,
        ease_power: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let s = self.ss;
        let (x, y, w, h) = (x * s, y * s, w * s, h * s);
        let x0 = (x.floor() as i32).max(0);
        let y0 = (y.floor() as i32).max(0);
        let x1 = ((x + w).ceil() as i32).min(self.w as i32);
        let y1 = ((y + h).ceil() as i32).min(self.h as i32);
        for py in y0..y1 {
            let raw_t = ((py as f32 + 0.5 - y) / h).clamp(0.0, 1.0);
            let t = raw_t.powf(ease_power);
            let col = Rgba(
                lerp_u8(top.0, bottom.0, t),
                lerp_u8(top.1, bottom.1, t),
                lerp_u8(top.2, bottom.2, t),
                lerp_u8(top.3, bottom.3, t),
            );
            for px in x0..x1 {
                self.blend_pixel(px, py, col, 1.0);
            }
        }
    }

    fn blit_image_rounded(&mut self, img: &RgbaImage, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let iw = img.width();
        let ih = img.height();
        if iw == 0 || ih == 0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        let s = self.ss;
        let (x, y, w, h, radius) = (x * s, y * s, w * s, h * s, radius * s);
        // Interpolar direto uma capa bem maior que o destino pula pixels e serrilha: reduz antes.
        let reduced;
        let (tw, th) = ((w.round() as u32).max(1), (h.round() as u32).max(1));
        let img = if iw > tw + tw / 20 || ih > th + th / 20 {
            reduced = image::imageops::resize(img, tw, th, image::imageops::FilterType::Lanczos3);
            &reduced
        } else {
            img
        };
        let (iw, ih) = (img.width(), img.height());
        let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let hx = w * 0.5 - r;
        let hy = h * 0.5 - r;

        let x0 = (x.floor() as i32).max(0);
        let y0 = (y.floor() as i32).max(0);
        let x1 = ((x + w).ceil() as i32).min(self.w as i32);
        let y1 = ((y + h).ceil() as i32).min(self.h as i32);

        let raw = img.as_raw();
        for py in y0..y1 {
            let fy = ((py as f32 + 0.5 - y) / h) * (ih as f32) - 0.5;
            let sy0 = (fy.floor() as i32).clamp(0, ih as i32 - 1) as usize;
            let sy1 = (sy0 + 1).min(ih as usize - 1);
            let ty = (fy - fy.floor()).clamp(0.0, 1.0);

            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            let dy_pos = dy.max(0.0);

            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                let dist = dx.max(0.0).hypot(dy_pos) + dx.max(dy).min(0.0) - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }

                let fx = ((px as f32 + 0.5 - x) / w) * (iw as f32) - 0.5;
                let sx0 = (fx.floor() as i32).clamp(0, iw as i32 - 1) as usize;
                let sx1 = (sx0 + 1).min(iw as usize - 1);
                let tx = (fx - fx.floor()).clamp(0.0, 1.0);

                let c00 = sample_rgba(raw, iw as usize, sx0, sy0);
                let c10 = sample_rgba(raw, iw as usize, sx1, sy0);
                let c01 = sample_rgba(raw, iw as usize, sx0, sy1);
                let c11 = sample_rgba(raw, iw as usize, sx1, sy1);

                let col = bilerp_rgba(c00, c10, c01, c11, tx, ty);
                self.blend_pixel(px, py, col, cov);
            }
        }
    }

    fn apply_rounded_mask(&mut self, radius: f32) {
        let w = self.w as f32;
        let h = self.h as f32;
        let r = (radius * self.ss).min(w * 0.5).min(h * 0.5).max(0.0);
        if r <= 0.0 {
            return;
        }
        let cx = w * 0.5;
        let cy = h * 0.5;
        let hx = w * 0.5 - r;
        let hy = h * 0.5 - r;

        for py in 0..self.h {
            let dy = (py as f32 + 0.5 - cy).abs() - hy;
            if dy <= 0.0 {
                continue;
            }
            for px in 0..self.w {
                let dx = (px as f32 + 0.5 - cx).abs() - hx;
                if dx <= 0.0 {
                    continue;
                }
                let dist = dx.hypot(dy) - r;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                let idx = ((py as usize) * (self.w as usize) + (px as usize)) * 4;
                self.data[idx + 3] = ((self.data[idx + 3] as f32) * cov) as u8;
            }
        }
    }

    /// Minimalist matte studio emblem when a custom folder has no `cover.png`.
    fn draw_minimal_emblem(&mut self, x: f32, y: f32, size: f32, accent: Rgba, radius: f32) {
        self.fill_rounded_rect(x, y, size, size, radius, Rgba(22, 24, 30, 255));
        self.stroke_rounded_rect(x, y, size, size, radius, 1.2, Rgba(255, 255, 255, 34));

        let bars = [0.34f32, 0.72, 0.92, 0.54, 0.66];
        let area_w = size * 0.52;
        let gap = size * 0.05;
        let bw = (area_w - gap * (bars.len() as f32 - 1.0)) / bars.len() as f32;
        let sx = x + (size - area_w) * 0.5;
        let base_y = y + size * 0.76;
        let max_h = size * 0.48;

        for (i, frac) in bars.iter().enumerate() {
            let bh = max_h * frac;
            let bx = sx + (i as f32) * (bw + gap);
            let col = if i == 2 {
                accent.with_alpha(235)
            } else {
                Rgba(228, 228, 231, 210)
            };
            self.fill_rounded_rect(bx, base_y - bh, bw, bh, bw * 0.45, col);
        }
    }

    /// Crisp minimalist speaker icon (14x12) for the volume control.
    fn draw_speaker_icon(&mut self, x: f32, y: f32, muted: bool, col: Rgba) {
        // Speaker body + cone
        self.fill_rounded_rect(x + 0.5, y + 3.8, 3.2, 4.6, 0.8, col);
        for dx in 0..5 {
            let px = x + 3.5 + dx as f32;
            let half = 2.3 + dx as f32 * 0.72;
            self.fill_rect(px, y + 6.1 - half, 1.2, half * 2.0, col);
        }
        if muted {
            // Subtle mute bars
            self.fill_rect(x + 10.0, y + 5.4, 4.0, 1.4, Rgba(161, 161, 170, 220));
        } else {
            // Sound wave arc
            let s = self.ss;
            let (sx, sy) = (x * s, y * s);
            let cx = sx + 8.5 * s;
            let cy = sy + 6.1 * s;
            for py in (sy.floor() as i32)..=((sy + 12.0 * s).ceil() as i32) {
                let dy = py as f32 + 0.5 - cy;
                for px in ((sx + 9.5 * s).floor() as i32)..=((sx + 14.0 * s).ceil() as i32) {
                    let dx = px as f32 + 0.5 - cx;
                    if dx < dy.abs() * 0.6 {
                        continue;
                    }
                    let d = dx.hypot(dy);
                    let cov = (0.5 - (d - 4.4 * s)).clamp(0.0, 1.0) * (0.5 - (3.1 * s - d)).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        self.blend_pixel(px, py, col, cov);
                    }
                }
            }
        }
    }

    fn draw_text_tracked(
        &mut self,
        font: &FontRef<'static>,
        px: f32,
        x: f32,
        baseline_y: f32,
        text: &str,
        color: Rgba,
        tracking: f32,
    ) -> f32 {
        // Entradas logicas -> pixels fisicos (o retorno volta a ser logico).
        let ss = self.ss;
        let (px, x, baseline_y, tracking) = (px * ss, x * ss, baseline_y * ss, tracking * ss);
        let start_x = x;
        let scaled = font.as_scaled(PxScale::from(px));
        let mut cursor_x = x;
        let mut prev_id = None;
        let base_y = baseline_y.round();
        let luma = 0.299 * (color.0 as f32) + 0.587 * (color.1 as f32) + 0.114 * (color.2 as f32);

        for ch in text.chars() {
            let gid = scaled.glyph_id(ch);
            if let Some(prev) = prev_id {
                cursor_x += scaled.kern(prev, gid) + tracking;
            }
            // Sem arredondar a posicao: arredondar letra por letra deixava os espacos tortos ("Ao Vi vo").
            let glyph = gid.with_scale_and_position(
                PxScale::from(px),
                ab_glyph::point(cursor_x, base_y),
            );
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let ox = bounds.min.x.floor() as i32;
                let oy = bounds.min.y.floor() as i32;
                outlined.draw(|gx, gy, cov| {
                    if cov > 0.01 {
                        // Perceptual white-on-dark stem boost prevents thin diacritics from looking eroded
                        let adj_cov = if luma > 120.0 {
                            cov.clamp(0.0, 1.0).powf(0.85)
                        } else {
                            cov.clamp(0.0, 1.0)
                        };
                        self.blend_pixel(ox + gx as i32, oy + gy as i32, color, adj_cov);
                    }
                });
            }
            cursor_x += scaled.h_advance(gid);
            prev_id = Some(gid);
        }
        (cursor_x - start_x) / ss
    }

    fn draw_text(
        &mut self,
        font: &FontRef<'static>,
        px: f32,
        x: f32,
        baseline_y: f32,
        text: &str,
        color: Rgba,
    ) -> f32 {
        self.draw_text_tracked(font, px, x, baseline_y, text, color, 0.0)
    }

    /// Draws a subtle frosted native HUD keycap (`hud-key` style from mockup) and returns its total width.
    fn draw_keycap(&mut self, x: f32, box_y: f32, box_h: f32, label: &str, px: f32) -> f32 {
        let f = fonts();
        let tw = measure_text_width(&f.mono, px, label, 0.2);
        let w = (tw + 11.0).ceil();
        self.fill_rounded_rect(x, box_y, w, box_h, 4.0, Rgba(255, 255, 255, 26));
        self.draw_text_tracked(
            &f.mono,
            px,
            x + (w - tw) * 0.5,
            centered_baseline_y(box_y, box_h, px),
            label,
            Rgba(232, 232, 236, 255),
            0.2,
        );
        w
    }
}

fn measure_text_width(font: &FontRef<'static>, px: f32, text: &str, tracking: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(px));
    let mut w = 0.0f32;
    let mut prev_id = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(prev) = prev_id {
            w += scaled.kern(prev, gid) + tracking;
        }
        w += scaled.h_advance(gid);
        prev_id = Some(gid);
    }
    w
}

fn ellipsize(font: &FontRef<'static>, px: f32, text: &str, max_w: f32) -> String {
    if measure_text_width(font, px, text, 0.0) <= max_w {
        return text.to_string();
    }
    let ellipsis = "...";
    let ellipsis_w = measure_text_width(font, px, ellipsis, 0.0);
    let budget = (max_w - ellipsis_w).max(0.0);

    let mut out = String::new();
    let mut w = 0.0f32;
    let scaled = font.as_scaled(PxScale::from(px));
    let mut prev_id = None;

    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        let kern = prev_id.map(|p| scaled.kern(p, gid)).unwrap_or(0.0);
        let adv = scaled.h_advance(gid);
        if w + kern + adv > budget {
            break;
        }
        w += kern + adv;
        out.push(ch);
        prev_id = Some(gid);
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ellipsis);
    out
}

fn centered_baseline_y(box_y: f32, box_h: f32, px: f32) -> f32 {
    let cap_h = px * 0.70;
    (box_y + (box_h + cap_h) * 0.5).round()
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).clamp(0.0, 255.0) as u8
}

#[inline]
fn sample_rgba(raw: &[u8], stride_px: usize, x: usize, y: usize) -> [f32; 4] {
    let idx = (y * stride_px + x) * 4;
    [
        raw[idx] as f32,
        raw[idx + 1] as f32,
        raw[idx + 2] as f32,
        raw[idx + 3] as f32,
    ]
}

#[inline]
fn bilerp_rgba(
    c00: [f32; 4],
    c10: [f32; 4],
    c01: [f32; 4],
    c11: [f32; 4],
    tx: f32,
    ty: f32,
) -> Rgba {
    let mut out = [0u8; 4];
    for i in 0..4 {
        let top = c00[i] + (c10[i] - c00[i]) * tx;
        let bot = c01[i] + (c11[i] - c01[i]) * tx;
        out[i] = (top + (bot - top) * ty).clamp(0.0, 255.0) as u8;
    }
    Rgba(out[0], out[1], out[2], out[3])
}

// ---------------------------------------------------------------------------
// Public High-Level UI Surface Renderers (AAA Automotive Minimal)
// ---------------------------------------------------------------------------

pub struct TileRenderArgs<'a> {
    pub cover: Option<&'a RgbaImage>,
    pub name: &'a str,
    pub subtitle: &'a str,
    pub badge: &'a str,
    pub mode: StationMode,
    pub accent_hex: &'a str,
    pub is_live: bool,
    pub track_count: usize,
    pub vinheta_count: usize,
    pub saved_pos: f64,
    pub is_active: bool,
    pub is_paused: bool,
    pub wheel_slot: Option<usize>,
}

/// Um cartao de radio da fileira do F3, desenhado no tamanho exato em que aparece na tela.
/// Nome e estilo ficam numa faixa solida: as capas trazem o proprio nome embaixo, e com a faixa
/// transparente os dois textos se misturavam.
pub fn render_tile_card(args: &TileRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let accent = parse_hex_rgba(args.accent_hex);
    let px = tile_px();
    let dim = TILE_DIM as f32;
    let mut c = Canvas::with_pixels(px, px, px as f32 / dim);
    let band = Rgba(30, 30, 36, 255);
    let band_y = 168.0f32;

    c.fill_rect(0.0, 0.0, dim, dim, Rgba(20, 20, 24, 255));
    if let Some(img) = args.cover {
        c.blit_image_rounded(img, 0.0, 0.0, dim, dim, 0.0);
    } else {
        c.fill_vertical_gradient(
            0.0,
            0.0,
            dim,
            dim,
            accent.scale_rgb(0.34).with_alpha(255),
            Rgba(14, 15, 19, 255),
            1.1,
        );
        c.draw_minimal_emblem(74.0, 40.0, 88.0, accent, 14.0);
    }
    c.fill_vertical_gradient(0.0, band_y - 26.0, dim, 26.0, band.with_alpha(0), band, 1.0);
    c.fill_rect(0.0, band_y, dim, dim - band_y, band);

    let pill_h = 26.0f32;
    let pill_px = 13.5f32;
    let pill = |c: &mut Canvas, txt: &str, bg: Rgba, fg: Rgba| {
        let w = measure_text_width(&f.semibold, pill_px, txt, 0.2) + 18.0;
        c.fill_rounded_rect(9.0, 9.0, w, pill_h, 7.0, bg);
        c.draw_text_tracked(&f.semibold, pill_px, 18.0, centered_baseline_y(9.0, pill_h, pill_px), txt, fg, 0.2);
    };
    let white = Rgba(248, 248, 250, 255);

    // Um selo so, e so quando diz algo do momento. O estilo ja esta escrito embaixo do nome, e o
    // selo dele cobria a arte das capas.
    if args.is_active {
        let (txt, bg) = if args.is_paused {
            ("Pausada", Rgba(70, 72, 80, 240))
        } else {
            ("Tocando", HERO_PINK)
        };
        pill(&mut c, txt, bg, white);
    } else if let Some(n) = args.wheel_slot {
        pill(&mut c, &format!("Carro {n}"), Rgba(245, 190, 70, 255), Rgba(24, 18, 6, 255));
    }
    let title_px = 20.5f32;
    let title = ellipsize(&f.semibold, title_px, args.name, dim - 24.0);
    c.draw_text(&f.semibold, title_px, 12.0, 195.0, &title, white);

    let sub_raw = if args.mode == StationMode::Podcast && args.saved_pos > 2.0 {
        format!("Continuar de {}", format_time(args.saved_pos))
    } else {
        args.subtitle.to_string()
    };
    let sub_px = 15.0f32;
    let sub = ellipsize(&f.regular, sub_px, &sub_raw, dim - 24.0);
    c.draw_text(&f.regular, sub_px, 12.0, 219.0, &sub, Rgba(190, 190, 196, 255));

    c.apply_rounded_mask(12.0);
    c.data
}

/// One of the 4 car-radio buttons shown in the F3 hero (so no modo "4 radios").
pub struct HeroSlot<'a> {
    pub cover: Option<&'a RgbaImage>,
    pub accent_hex: &'a str,
    pub filled: bool,
    pub is_playing: bool,
}

pub struct ExtraSpec<'a> {
    /// Tecla de atalho; vazio nos mods de fora, que nao tem uma.
    pub key: &'a str,
    /// Desenho do cartao (`mods::art`).
    pub art: &'a str,
    pub tag: &'a str,
    pub title: &'a str,
    pub short_desc: &'a str,
    pub full_desc: &'a str,
    pub accent_hex: &'a str,
}

/// Quantos cartoes de Extras cabem na tela de uma vez.
pub const EXTRAS_PER_PAGE: usize = 6;

pub const EXTRAS_ITEMS: [ExtraSpec<'static>; 7] = [
    ExtraSpec {
        key: "K",
        art: "clima",
        tag: "CLIMA",
        title: "Clima Vivo",
        short_desc: "13 climas reais e Furacão raro no ciclo.",
        full_desc: "Ativa os 13 climas reais do GTA VI com transição suave e Furacão raro no ciclo automático (fora de missões).",
        accent_hex: "#38bdf8",
    },
    ExtraSpec {
        key: "N",
        art: "ceu",
        tag: "CHUVA",
        title: "Céu Fechado",
        short_desc: "Nuvens de tempestade reais na chuva.",
        full_desc: "Aplica nuvens fechadas de tempestade nas chuvas e trovoadas — acaba com chuva sob céu ensolarado.",
        accent_hex: "#60a5fa",
    },
    ExtraSpec {
        key: "H",
        art: "calor",
        tag: "DLSS",
        title: "Sem Calor",
        short_desc: "Remove o ar tremendo no asfalto.",
        full_desc: "Remove a distorção de calor sobre estradas quentes, deixando a imagem mais limpa e nítida no DLSS.",
        accent_hex: "#22c55e",
    },
    ExtraSpec {
        key: "P",
        art: "mapa",
        tag: "MAPA",
        title: "Rádio no Mapa",
        short_desc: "Continua suave ao abrir o mapa.",
        full_desc: "Mantém a rádio tocando suave e abafada (42%) quando você abre o Mapa ou pausa no mapa.",
        accent_hex: "#f43f5e",
    },
    ExtraSpec {
        key: "T",
        art: "login",
        tag: "LOGIN",
        title: "Entrada Variada",
        short_desc: "Clima e hora sorteados ao abrir.",
        full_desc: "Sorteia clima e horário diferentes a cada login atrás da tela preta de carregamento, sem corte visível.",
        accent_hex: "#a855f7",
    },
    ExtraSpec {
        key: "E",
        art: "grave",
        tag: "GRAVE",
        title: "Imersão & Grave",
        short_desc: "Vento, raio, boletim e tremor.",
        full_desc: "Liga vento, estalos de raio, boletim do tempo, noites temáticas, regiões e vibração do controle no grave.",
        accent_hex: "#f59e0b",
    },
    ExtraSpec {
        key: "U",
        art: "mala",
        tag: "MALA",
        title: "Smart Trunk",
        short_desc: "Organiza sacolas no porta-malas.",
        full_desc: "Junta sacolas de saque pela metade atrás do carro (v1.1.0). Alterna entre Manual, Automático e Desligado.",
        accent_hex: "#10b981",
    },
];

pub struct ExtraCardRenderArgs<'a> {
    pub spec: &'a ExtraSpec<'a>,
    /// `"on"` (verde), `"mid"` (azul), `"off"` (cinza)
    pub tone: &'a str,
    pub status: &'a str,
}

/// Card de modulo na secao "Extras & Mods" do F3 (mesmo tamanho dos cards de radio).
pub fn render_extra_card(args: &ExtraCardRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let s = tile_px() as f32 / TILE_DIM as f32;
    let mut c = Canvas::with_pixels(tile_px(), tile_px(), s);
    let dim = TILE_DIM as f32;
    let is_on = args.tone != "off";
    let accent = if is_on {
        parse_hex_rgba(args.spec.accent_hex)
    } else {
        Rgba(113, 113, 122, 255)
    };

    c.fill_rounded_rect(0.0, 0.0, dim, dim, 12.0, Rgba(23, 24, 30, 255));

    // Desenho do modulo; desligado fica apagado.
    let (ax, ay, aw, ah) = (8.0, 8.0, dim - 16.0, 92.0);
    if let Some(img) = crate::mods::art(args.spec.art) {
        c.blit_image_rounded(&img, ax, ay, aw, ah, 9.0);
    }
    if !is_on {
        c.fill_rounded_rect(ax, ay, aw, ah, 9.0, Rgba(23, 24, 30, 165));
    }

    // Tecla de atalho (esquerda) e tag (direita), sobre o desenho
    if !args.spec.key.is_empty() {
        // Fundo escuro: a tecla precisa aparecer tambem sobre desenho claro
        let kw = (measure_text_width(&f.mono, 12.5, args.spec.key, 0.2) + 11.0).ceil();
        c.fill_rounded_rect(14.0, 14.0, kw, 24.0, 4.0, Rgba(18, 19, 24, 225));
        c.draw_keycap(14.0, 14.0, 24.0, args.spec.key, 12.5);
    }
    let tag_w = measure_text_width(&f.semibold, 10.5, args.spec.tag, 0.8) + 14.0;
    let tag_x = dim - 14.0 - tag_w;
    c.fill_rounded_rect(tag_x, 15.0, tag_w, 20.0, 10.0, Rgba(18, 19, 24, 225));
    c.draw_text_tracked(
        &f.semibold,
        10.5,
        tag_x + 7.0,
        centered_baseline_y(15.0, 20.0, 10.5),
        args.spec.tag,
        if is_on { accent } else { Rgba(180, 180, 188, 255) },
        0.8,
    );

    // Titulo e descricao curta (com quebra de ate 2 linhas)
    let title = ellipsize(&f.semibold, 20.0, args.spec.title, dim - 32.0);
    c.draw_text(&f.semibold, 20.0, 16.0, 124.0, &title, HERO_WHITE);
    let max_desc_w = dim - 32.0;
    let mut line1 = String::new();
    let mut line2 = String::new();
    for word in args.spec.short_desc.split_whitespace() {
        let cand = if line1.is_empty() { word.to_string() } else { format!("{line1} {word}") };
        if line2.is_empty() && measure_text_width(&f.regular, 13.0, &cand, 0.0) <= max_desc_w {
            line1 = cand;
        } else {
            let cand2 = if line2.is_empty() { word.to_string() } else { format!("{line2} {word}") };
            line2 = cand2;
        }
    }
    c.draw_text(&f.regular, 13.0, 16.0, 148.0, &line1, HERO_MUTED);
    if !line2.is_empty() {
        let l2 = ellipsize(&f.regular, 13.0, &line2, max_desc_w);
        c.draw_text(&f.regular, 13.0, 16.0, 166.0, &l2, HERO_MUTED);
    }

    // Pill de status na base
    let st_y = dim - 46.0;
    let st_h = 30.0;
    let (bg, fg) = match args.tone {
        "on" => (Rgba(38, 132, 84, 255), HERO_WHITE),
        "mid" => (Rgba(37, 99, 235, 255), HERO_WHITE),
        _ => (HERO_FIELD, HERO_MUTED),
    };
    c.fill_rounded_rect(16.0, st_y, dim - 32.0, st_h, 8.0, bg);
    if !is_on {
        c.stroke_rounded_rect(16.0, st_y, dim - 32.0, st_h, 8.0, 1.0, Rgba(255, 255, 255, 28));
    }
    let st_lbl = args.status.to_uppercase();
    let sw = measure_text_width(&f.semibold, 12.5, &st_lbl, 0.4);
    let sx = (dim - sw) * 0.5;
    c.fill_circle(
        sx - 10.0,
        st_y + st_h * 0.5,
        3.5,
        if is_on { Rgba(255, 255, 255, 230) } else { Rgba(130, 130, 140, 200) },
    );
    c.draw_text_tracked(
        &f.semibold,
        12.5,
        sx + 2.0,
        centered_baseline_y(st_y, st_h, 12.5),
        &st_lbl,
        fg,
        0.4,
    );

    c.data
}

pub struct HeaderRenderArgs<'a> {
    pub f3_section: &'a str,
    pub extras_active_count: usize,
    pub extras_total: usize,
    pub selected_extra_key: &'a str,
    pub selected_extra_title: &'a str,
    pub selected_extra_desc: &'a str,
    pub selected_extra_status: &'a str,
    pub selected_extra_tone: &'a str,
    pub selected_extra_accent: &'a str,
    pub selected_extra_art: &'a str,
    pub mod_enabled: bool,
    pub car_only: bool,
    pub mission_original_sound: bool,
    /// [V]: cada carro com seu som (falso = igual ao jogo).
    pub car_voices: bool,
    /// Modo da roda do carro (tecla Q): "quatro", "todas", "original" ou "mundo".
    pub wheel_mode: &'a str,
    pub active_is_live: bool,
    pub dj_enabled: bool,
    pub active_cover: Option<&'a RgbaImage>,
    pub active_name: Option<&'a str>,
    pub active_accent_hex: &'a str,
    pub track_title: &'a str,
    pub track_artist: &'a str,
    pub paused: bool,
    pub auto_paused: bool,
    pub is_vinheta: bool,
    pub slots: &'a [HeroSlot<'a>],
    /// Quantas radios a fileira de baixo mostra neste modo.
    pub shown_count: usize,
}

const HERO_PAD: f32 = 24.0;
const HERO_TOP: f32 = 22.0;
const HERO_COVER: f32 = 168.0;
const HERO_RIGHT_W: f32 = 372.0;
const HERO_PINK: Rgba = Rgba(214, 44, 98, 255);
const HERO_MUTED: Rgba = Rgba(176, 176, 182, 255);
const HERO_WHITE: Rgba = Rgba(246, 246, 248, 255);
const HERO_FIELD: Rgba = Rgba(36, 36, 42, 255);

/// Topo do F3: o que esta tocando, os ajustes e, embaixo, as quatro abas da tecla Q. As abas
/// ficam coladas na fileira de radios porque sao elas que decidem o que a fileira mostra.
pub fn render_header(args: &HeaderRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let accent = parse_hex_rgba(args.active_accent_hex);
    let mut c = Canvas::for_ui(HEADER_W, HEADER_H);
    if args.f3_section == "extras" {
        let rx = (HEADER_W as f32) - HERO_PAD - HERO_RIGHT_W;
        // Desenho do modulo escolhido, com a borda na cor dele; o texto fica a direita.
        let (art_w, art_h) = (210.0, 88.0);
        let (art_x, art_y) = (HERO_PAD, HERO_TOP + 32.0);
        if let Some(img) = crate::mods::art(args.selected_extra_art) {
            c.blit_image_rounded(&img, art_x, art_y, art_w, art_h, 12.0);
        }
        c.stroke_rounded_rect(art_x, art_y, art_w, art_h, 12.0, 2.0, parse_hex_rgba(args.selected_extra_accent));
        let cx = art_x + art_w + 20.0;
        let pink_txt = Rgba(255, 110, 150, 255);
        c.draw_text_tracked(&f.semibold, 12.5, cx, HERO_TOP + 16.0, "EXTRAS & MODS • VICEWAVES", pink_txt, 0.7);
        let kw = if args.selected_extra_key.is_empty() {
            0.0
        } else {
            c.draw_keycap(cx, HERO_TOP + 34.0, 32.0, args.selected_extra_key, 15.0) + 14.0
        };
        let title = ellipsize(&f.semibold, 28.0, args.selected_extra_title, rx - 24.0 - (cx + kw));
        c.draw_text(&f.semibold, 28.0, cx + kw, HERO_TOP + 60.0, &title, HERO_WHITE);

        // Descricao (ate 3 linhas)
        let max_dw = rx - 24.0 - cx;
        let mut lines: Vec<String> = vec![String::new()];
        for w in args.selected_extra_desc.split_whitespace() {
            let last = lines.len() - 1;
            let cand = if lines[last].is_empty() { w.to_string() } else { format!("{} {w}", lines[last]) };
            if last == 2 || measure_text_width(&f.regular, 14.0, &cand, 0.0) <= max_dw {
                lines[last] = cand;
            } else {
                lines.push(w.to_string());
            }
        }
        for (i, l) in lines.iter().enumerate() {
            let l = ellipsize(&f.regular, 14.0, l, max_dw);
            c.draw_text(&f.regular, 14.0, cx, HERO_TOP + 84.0 + (i as f32) * 18.0, &l, HERO_MUTED);
        }

        // Pill de status do modulo selecionado
        let (st_bg, st_fg) = match args.selected_extra_tone {
            "on" => (Rgba(38, 132, 84, 255), HERO_WHITE),
            "mid" => (Rgba(37, 99, 235, 255), HERO_WHITE),
            _ => (HERO_FIELD, HERO_MUTED),
        };
        let st_txt = format!("Status atual: {}", args.selected_extra_status);
        let st_w = measure_text_width(&f.semibold, 14.0, &st_txt, 0.0) + 34.0;
        c.fill_rounded_rect(cx, HERO_TOP + 132.0, st_w, 32.0, 9.0, st_bg);
        c.fill_circle(cx + 14.0, HERO_TOP + 148.0, 4.0, if args.selected_extra_tone != "off" { HERO_WHITE } else { HERO_MUTED });
        c.draw_text(&f.semibold, 14.0, cx + 24.0, centered_baseline_y(HERO_TOP + 132.0, 32.0, 14.0), &st_txt, st_fg);

        // Direita: seletor de secao [Tab] Radio | Extras & Mods
        let sec_y = HERO_TOP + 6.0;
        let sec_h = 46.0;
        let tab_kw = c.draw_keycap(rx, sec_y + 11.0, 24.0, hint_key("Tab"), 12.0);
        let seg_x = rx + tab_kw + 10.0;
        let seg_w = HERO_RIGHT_W - tab_kw - 10.0;
        c.fill_rounded_rect(seg_x, sec_y, seg_w, sec_h, 11.0, HERO_FIELD);
        let half = (seg_w - 8.0) * 0.5;
        let r_txt = "Rádio";
        let rw = measure_text_width(&f.semibold, 15.0, r_txt, 0.0);
        c.draw_text(&f.semibold, 15.0, seg_x + 4.0 + (half - rw) * 0.5, centered_baseline_y(sec_y, sec_h, 15.0), r_txt, HERO_MUTED);
        c.fill_rounded_rect(seg_x + 4.0 + half, sec_y + 4.0, half, sec_h - 8.0, 8.0, HERO_PINK);
        let e_txt = "Extras & Mods";
        let ew = measure_text_width(&f.semibold, 15.0, e_txt, 0.0);
        c.draw_text(&f.semibold, 15.0, seg_x + 4.0 + half + (half - ew) * 0.5, centered_baseline_y(sec_y, sec_h, 15.0), e_txt, HERO_WHITE);

        // Resumo de ativos
        let sum_y = HERO_TOP + 68.0;
        c.fill_rounded_rect(rx, sum_y, HERO_RIGHT_W, 96.0, 11.0, Rgba(27, 27, 33, 255));
        c.stroke_rounded_rect(rx, sum_y, HERO_RIGHT_W, 96.0, 11.0, 1.0, Rgba(255, 255, 255, 22));
        let active_str = format!("{} de {} módulos ativos", args.extras_active_count, args.extras_total);
        c.draw_text(&f.semibold, 17.0, rx + 18.0, sum_y + 30.0, &active_str, HERO_WHITE);
        c.draw_text(&f.regular, 13.5, rx + 18.0, sum_y + 54.0, &format!("{} navegam • {} alterna o módulo.", hint_key("Setas"), hint_key("Enter")), HERO_MUTED);
        c.draw_text(&f.regular, 13.5, rx + 18.0, sum_y + 74.0, "No jogo: F6 Clima • Shift+F6 Hora do Dia.", HERO_MUTED);

        let cx = HERO_PAD;
        // Faixa inferior: divisoria limpa + titulo da fileira
        let full_w = (HEADER_W as f32) - HERO_PAD * 2.0;
        c.fill_rounded_rect(cx, 214.0, full_w, 40.0, 10.0, Rgba(25, 26, 32, 255));
        c.stroke_rounded_rect(cx, 214.0, full_w, 40.0, 10.0, 1.0, Rgba(255, 255, 255, 18));
        c.draw_text(&f.regular, 13.5, cx + 16.0, centered_baseline_y(214.0, 40.0, 13.5), "Desligar um mod tira ele do jogo sem apagar nada. Mod com plugin termina de entrar ou sair quando você reinicia o jogo.", Rgba(200, 200, 208, 255));

        let rt = format!("Extras & Mods ({})", args.extras_total);
        let tw = c.draw_text(&f.semibold, 15.0, cx, 286.0, &rt, HERO_WHITE);
        c.draw_text(&f.regular, 14.0, cx + tw + 12.0, 286.0, &format!("Escolha um módulo e aperte {} para alternar.", hint_key("Enter")), HERO_MUTED);
        return c.data;
    }
    let four = !matches!(args.wheel_mode, "todas" | "original" | "mundo");

    // --- Tocando agora ---
    let cx = HERO_PAD;
    if let Some(img) = args.active_cover {
        c.blit_image_rounded(img, cx, HERO_TOP, HERO_COVER, HERO_COVER, 14.0);
    } else {
        c.draw_minimal_emblem(cx, HERO_TOP, HERO_COVER, accent, 14.0);
    }
    let rx = (HEADER_W as f32) - HERO_PAD - HERO_RIGHT_W;
    let mx = cx + HERO_COVER + 22.0;
    let mw = rx - 28.0 - mx;
    let amber = Rgba(245, 190, 70, 255);
    let pink_txt = Rgba(255, 110, 150, 255);
    let (status, status_col) = if !args.mod_enabled {
        ("ViceWaves desligado", HERO_MUTED)
    } else if args.active_name.is_none() {
        ("Nada tocando", HERO_MUTED)
    } else if args.auto_paused {
        ("Em espera: entre no carro", amber)
    } else if args.paused {
        ("Pausada", amber)
    } else if args.is_vinheta {
        ("DJ falando", pink_txt)
    } else if args.active_is_live {
        ("Ao vivo agora", pink_txt)
    } else {
        ("Tocando agora", pink_txt)
    };
    c.draw_text(&f.semibold, 14.0, mx, HERO_TOP + 14.0, status, status_col);
    if let Some(name) = args.active_name {
        let n = ellipsize(&f.semibold, 26.0, name, mw);
        c.draw_text(&f.semibold, 26.0, mx, HERO_TOP + 45.0, &n, HERO_WHITE);
        let t = ellipsize(&f.semibold, 17.0, args.track_title, mw);
        c.draw_text(&f.semibold, 17.0, mx, HERO_TOP + 72.0, &t, HERO_WHITE);
        let a = ellipsize(&f.regular, 15.0, args.track_artist, mw);
        c.draw_text(&f.regular, 15.0, mx, HERO_TOP + 94.0, &a, HERO_MUTED);
    } else {
        let (big, small) = if args.mod_enabled {
            ("Escolha uma rádio", format!("{} para andar, {} para tocar.", hint_key("Setas"), hint_key("Enter")))
        } else {
            ("Tocam as rádios do jogo", "Aperte L para ligar o ViceWaves.".to_string())
        };
        c.draw_text(&f.semibold, 26.0, mx, HERO_TOP + 45.0, big, HERO_WHITE);
        c.draw_text(&f.regular, 15.0, mx, HERO_TOP + 72.0, &small, HERO_MUTED);
    }

    // As 4 do carro so existem no modo "4 radios": nos outros confundiam, porque 1 a 4 nao agem.
    if four {
        let box_s = 46.0f32;
        let by = HERO_TOP + HERO_COVER - box_s;
        for (i, slot) in args.slots.iter().take(4).enumerate() {
            let bx = mx + (i as f32) * (box_s + 30.0) + 20.0;
            let num = (i + 1).to_string();
            c.draw_text(&f.semibold, 15.0, bx - 15.0, centered_baseline_y(by, box_s, 15.0), &num, HERO_WHITE);
            if !slot.filled {
                c.fill_rounded_rect(bx, by, box_s, box_s, 9.0, HERO_FIELD);
            } else if let Some(img) = slot.cover {
                c.blit_image_rounded(img, bx, by, box_s, box_s, 9.0);
            } else {
                c.draw_minimal_emblem(bx, by, box_s, parse_hex_rgba(slot.accent_hex), 9.0);
            }
            if slot.is_playing {
                c.stroke_rounded_rect(bx - 2.5, by - 2.5, box_s + 5.0, box_s + 5.0, 11.0, 2.2, pink_txt);
            }
        }
    }

    // --- Ajustes: tecla, nome e as duas opcoes, uma linha para cada ---
    let row_h = 29.0f32;
    let row_y = |i: usize| HERO_TOP + (i as f32) * (row_h + 5.75);
    let key_col = 40.0f32;
    let seg_w = 208.0f32;
    let rows: [(&str, &str, &str, &str, bool); 5] = [
        ("L", "ViceWaves", "Ligado", "Desligado", args.mod_enabled),
        ("F12", "Onde toca", "Só no carro", "Carro e a pé", args.car_only),
        ("M", "Boate em missão", "Som do jogo", "Rádio do mod", args.mission_original_sound),
        ("V", "Som no carro", "Igual ao jogo", "Cada carro", !args.car_voices),
        ("D", "DJ", "Falando", "Calado", args.dj_enabled),
    ];
    for (i, (key, label, a, b, first_on)) in rows.iter().enumerate() {
        let y = row_y(i);
        c.draw_keycap(rx, y + 3.0, 23.0, key, 12.5);
        c.draw_text(&f.semibold, 14.0, rx + key_col, centered_baseline_y(y, row_h, 14.0), label, HERO_WHITE);
        let sx = rx + HERO_RIGHT_W - seg_w;
        c.fill_rounded_rect(sx, y, seg_w, row_h, 9.0, HERO_FIELD);
        let half = (seg_w - 6.0) * 0.5;
        for (j, opt) in [a, b].iter().enumerate() {
            let ox = sx + 3.0 + (j as f32) * half;
            let on = (j == 0) == *first_on;
            if on {
                let bg = if i == 0 && j == 0 { Rgba(38, 132, 84, 255) } else { Rgba(232, 232, 236, 255) };
                c.fill_rounded_rect(ox, y + 3.0, half, row_h - 6.0, 7.0, bg);
            }
            let fg = match (on, i == 0 && j == 0) {
                (true, true) => HERO_WHITE,
                (true, false) => Rgba(18, 18, 22, 255),
                _ => HERO_MUTED,
            };
            let tw = measure_text_width(&f.semibold, 13.5, opt, 0.0);
            c.draw_text(&f.semibold, 13.5, ox + (half - tw) * 0.5, centered_baseline_y(y, row_h, 13.5), opt, fg);
        }
    }

    // --- Abas da tecla Q ---
    let tab_y = 206.0f32;
    let tab_h = 50.0f32;
    let full_w = (HEADER_W as f32) - HERO_PAD * 2.0;
    c.draw_keycap(cx, tab_y + 13.0, 24.0, "Q", 13.0);
    c.draw_text(&f.semibold, 14.0, cx + 32.0, tab_y + 22.0, "Rádio", HERO_WHITE);
    c.draw_text(&f.semibold, 14.0, cx + 32.0, tab_y + 39.0, "do carro", HERO_WHITE);
    let tabs_x = cx + 110.0;
    let gap = 8.0f32;
    let tab_w = (full_w - 110.0 - gap * 3.0) / 4.0;
    let on_tab = match args.wheel_mode {
        "todas" => 1,
        "original" => 2,
        "mundo" => 3,
        _ => 0,
    };
    let tabs = [
        ("4 rádios", "você escolhe quais"),
        ("Todas", "as do mod"),
        ("Originais", "as do próprio jogo"),
        ("Ao Vivo", "rádios reais, pela internet"),
    ];
    for (i, (name, desc)) in tabs.iter().enumerate() {
        let x = tabs_x + (i as f32) * (tab_w + gap);
        let on = i == on_tab;
        c.fill_rounded_rect(x, tab_y, tab_w, tab_h, 10.0, if on { HERO_PINK } else { HERO_FIELD });
        c.draw_text(&f.semibold, 16.0, x + 14.0, tab_y + 22.0, name, HERO_WHITE);
        c.draw_text(
            &f.regular,
            13.5,
            x + 14.0,
            tab_y + 40.0,
            desc,
            if on { Rgba(255, 226, 235, 255) } else { HERO_MUTED },
        );
    }

    // --- O que a fileira de baixo esta mostrando ---
    let n = args.shown_count;
    let (row_title, row_hint) = match on_tab {
        1 => (format!("Rádios do mod ({n})"), "No carro entram até 22 delas."),
        2 => (
            format!("Rádios do mod ({n})"),
            "No carro ficam as do jogo. As do mod você ainda toca por aqui.",
        ),
        3 => (format!("Rádios ao vivo ({n})"), "Precisa de internet. No carro entram até 22."),
        _ => (
            format!("Rádios do mod ({n})"),
            "Escolha uma e aperte 1, 2, 3 ou 4 para pôr no carro.",
        ),
    };
    let tw = c.draw_text(&f.semibold, 15.0, cx, 286.0, &row_title, HERO_WHITE);
    c.draw_text(&f.regular, 14.0, cx + tw + 12.0, 286.0, row_hint, HERO_MUTED);

    // Pill discreta no canto direito para abrir a secao Extras & Mods
    let pill_label = format!("Extras & Mods ({}/{})", args.extras_active_count, args.extras_total);
    let pl_w = measure_text_width(&f.semibold, 12.5, &pill_label, 0.0);
    let tk_w = (measure_text_width(&f.mono, 11.5, hint_key("Tab"), 0.2) + 11.0).ceil();
    let ep_w = tk_w + 8.0 + pl_w + 22.0;
    let ep_x = (HEADER_W as f32) - HERO_PAD - ep_w;
    let ep_y = 266.0;
    let ep_h = 28.0;
    c.fill_rounded_rect(ep_x, ep_y, ep_w, ep_h, 8.0, HERO_FIELD);
    c.stroke_rounded_rect(ep_x, ep_y, ep_w, ep_h, 8.0, 1.0, Rgba(255, 255, 255, 34));
    c.draw_keycap(ep_x + 6.0, ep_y + 4.0, 20.0, hint_key("Tab"), 11.5);
    c.draw_text(
        &f.semibold,
        12.5,
        ep_x + 6.0 + tk_w + 8.0,
        centered_baseline_y(ep_y, ep_h, 12.5),
        &pill_label,
        HERO_WHITE,
    );

    c.data
}

pub struct FooterRenderArgs<'a> {
    pub has_track: bool,
    pub is_live: bool,
    pub elapsed: f64,
    pub duration: f64,
    pub volume: f32,
    /// As teclas 1 a 4 so agem no modo "4 radios".
    pub pick_slots: bool,
    pub extras_mode: bool,
    pub error: Option<&'a str>,
}

/// Rodape do F3: tempo da musica, volume e as teclas que servem naquele momento.
pub fn render_footer(args: &FooterRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let mut c = Canvas::for_ui(FOOTER_W, FOOTER_H);
    let left = 22.0f32;
    let right = (FOOTER_W as f32) - 22.0;
    let row_y = 12.0f32;
    let row_h = 24.0f32;
    let time_px = 14.0f32;
    let base = centered_baseline_y(row_y, row_h, time_px);

    let vol_w = 206.0f32;
    let vol_x = right - vol_w;
    let vol = args.volume.clamp(0.0, 1.0);
    let vol_pct = (vol * 100.0).round() as u32;
    c.draw_speaker_icon(vol_x, row_y + 6.0, vol_pct == 0, HERO_WHITE);
    let vr_x = vol_x + 24.0;
    let vr_w = 122.0f32;
    let vr_y = row_y + (row_h - 4.0) * 0.5;
    c.fill_rounded_rect(vr_x, vr_y, vr_w, 4.0, 2.0, Rgba(255, 255, 255, 46));
    if vol > 0.01 {
        c.fill_rounded_rect(vr_x, vr_y, (vr_w * vol).max(4.0), 4.0, 2.0, HERO_WHITE);
    }
    c.fill_circle(vr_x + vr_w * vol, vr_y + 2.0, 5.5, HERO_WHITE);
    let pct = format!("{vol_pct}%");
    let pct_w = measure_text_width(&f.semibold, time_px, &pct, 0.0);
    c.draw_text(&f.semibold, time_px, right - pct_w, base, &pct, HERO_WHITE);

    let prog_right = vol_x - 28.0;
    match args.error.filter(|_| !args.has_track) {
        Some(err) => {
            let e = ellipsize(&f.regular, time_px, err, prog_right - left);
            c.draw_text(&f.regular, time_px, left, base, &e, Rgba(255, 140, 140, 255));
        }
        None if args.is_live && args.has_track => {
            c.fill_circle(left + 5.0, row_y + row_h * 0.5, 4.5, Rgba(240, 82, 82, 255));
            c.draw_text(&f.semibold, time_px, left + 17.0, base, "Ao vivo", HERO_WHITE);
        }
        None if args.has_track => {
            let (el, du) = (format_time(args.elapsed), format_time(args.duration));
            let el_w = measure_text_width(&f.mono, time_px, &el, 0.0);
            let du_w = measure_text_width(&f.mono, time_px, &du, 0.0);
            c.draw_text(&f.mono, time_px, left, base, &el, HERO_MUTED);
            c.draw_text(&f.mono, time_px, prog_right - du_w, base, &du, HERO_MUTED);
            let rail_x = left + el_w + 12.0;
            let rail_w = (prog_right - du_w - 12.0 - rail_x).max(10.0);
            let rail_y = row_y + (row_h - 5.0) * 0.5;
            c.fill_rounded_rect(rail_x, rail_y, rail_w, 5.0, 2.5, Rgba(255, 255, 255, 40));
            let frac = if args.duration > 0.0 {
                (args.elapsed / args.duration).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            if frac > 0.0 {
                c.fill_rounded_rect(rail_x, rail_y, (rail_w * frac).max(5.0), 5.0, 2.5, HERO_PINK);
            }
        }
        None => {}
    }

    // Teclas em grupos; as menos importantes somem primeiro se a linha nao couber.
    let key_y = 51.0f32;
    let key_h = 24.0f32;
    let key_px = 12.5f32;
    let lbl_px = 14.0f32;
    let lbl_y = centered_baseline_y(key_y, key_h, lbl_px);
    let kind = PAD_KIND.load(Ordering::Relaxed);
    let groups = if kind > 0 {
        pad_hint_groups(kind, args.extras_mode, args.has_track)
    } else if args.extras_mode {
        vec![
            vec![("Setas", "Escolher", 0), ("Enter/A", "Alternar", 0)],
            vec![("Tab", "Voltar p/ Rádio", 0), ("LB/RB", "Página", 2)],
            vec![("F6", "Clima", 3), ("Shift+F6", "Hora", 4)],
            vec![("F3", "Fechar", 0)],
        ]
    } else {
        footer_hint_groups(args.has_track, args.pick_slots)
    };
    let placed = fit_footer_hints(&groups, right - left, |key, desc| {
        (measure_text_width(&f.mono, key_px, key, 0.2) + 11.0).ceil()
            + 6.0
            + measure_text_width(&f.regular, lbl_px, desc, 0.0)
    });
    let mut hx = left;
    for group in placed.iter().filter(|g| !g.is_empty()) {
        for (key, desc) in group {
            let kw = c.draw_keycap(hx, key_y, key_h, key, key_px);
            hx += kw + 6.0;
            let dw = c.draw_text(&f.regular, lbl_px, hx, lbl_y, desc, Rgba(200, 200, 206, 255));
            hx += dw + FOOTER_HINT_GAP;
        }
        hx += FOOTER_GROUP_GAP;
    }

    c.data
}

const FOOTER_HINT_GAP: f32 = 14.0;
const FOOTER_GROUP_GAP: f32 = 14.0;

/// `(key, label, priority)` — lower priority number = more important (kept first).
type FooterHint = (&'static str, &'static str, u8);

fn footer_hint_groups(has_track: bool, pick_slots: bool) -> Vec<Vec<FooterHint>> {
    let mut station = vec![("Setas", "Andar", 0), ("Enter", "Tocar", 0)];
    if pick_slots {
        station.push(("1-4", "Pôr no carro", 1));
    }
    let mut player = vec![("-/+", "Volume", 2)];
    if has_track {
        player = vec![
            ("F2", "Pausar", 1),
            ("PgUp/Dn", "Música", 1),
            ("-/+", "Volume", 2),
            ("Del", "Parar", 2),
            ("Home/End", "±15s", 6),
        ];
    }
    let world = vec![("B", "Balada aqui", 3), ("C", "Caixinha aqui", 4)];
    let system = vec![("Tab", "Extras", 3), ("F3", "Fechar", 0), ("Ctrl+F3", "Liga/desliga", 5), ("F11", "Atualizar", 7)];
    vec![station, player, world, system]
}

/// Drops the least important hints (highest priority number, rightmost first) until the
/// whole row fits in `avail` pixels. Group order and in-group order are preserved.
fn fit_footer_hints(
    groups: &[Vec<FooterHint>],
    avail: f32,
    measure: impl Fn(&str, &str) -> f32,
) -> Vec<Vec<(&'static str, &'static str)>> {
    let mut keep: Vec<Vec<bool>> = groups.iter().map(|g| vec![true; g.len()]).collect();
    let row_width = |keep: &Vec<Vec<bool>>| -> f32 {
        let mut w = 0.0f32;
        let mut groups_used = 0;
        for (gi, g) in groups.iter().enumerate() {
            let mut any = false;
            for (hi, (k, d, _)) in g.iter().enumerate() {
                if keep[gi][hi] {
                    w += measure(k, d) + FOOTER_HINT_GAP;
                    any = true;
                }
            }
            if any {
                groups_used += 1;
            }
        }
        w + (groups_used.max(1) - 1) as f32 * FOOTER_GROUP_GAP
    };
    while row_width(&keep) > avail {
        // Find the least important visible hint (ties: the rightmost one).
        let mut worst: Option<(usize, usize, u8)> = None;
        for (gi, g) in groups.iter().enumerate() {
            for (hi, (_, _, p)) in g.iter().enumerate() {
                if keep[gi][hi] && worst.map(|(_, _, wp)| *p >= wp).unwrap_or(true) {
                    worst = Some((gi, hi, *p));
                }
            }
        }
        match worst {
            Some((gi, hi, p)) if p > 0 => keep[gi][hi] = false,
            _ => break, // only essential hints left: never drop those
        }
    }
    groups
        .iter()
        .enumerate()
        .map(|(gi, g)| {
            g.iter()
                .enumerate()
                .filter(|(hi, _)| keep[gi][*hi])
                .map(|(_, (k, d, _))| (*k, *d))
                .collect()
        })
        .collect()
}

pub struct ToastRenderArgs<'a> {
    pub cover: Option<&'a RgbaImage>,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub accent_hex: &'a str,
    pub progress: Option<f32>,
}

/// Renders the `400 x 72` discreet matte charcoal corner toast matching the AAA Minimal HUD.
pub fn render_toast(args: &ToastRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let accent = parse_hex_rgba(args.accent_hex);
    let mut c = Canvas::for_ui(TOAST_W, TOAST_H);

    c.fill_rounded_rect(0.0, 0.0, TOAST_W as f32, TOAST_H as f32, 9.0, Rgba(15, 16, 20, 242));
    c.stroke_rounded_rect(0.0, 0.0, TOAST_W as f32, TOAST_H as f32, 9.0, 1.2, Rgba(255, 255, 255, 38));

    let pad = 11.0f32;
    let thumb = (TOAST_H as f32) - pad * 2.0;
    if let Some(img) = args.cover {
        c.blit_image_rounded(img, pad, pad, thumb, thumb, 6.0);
        c.stroke_rounded_rect(pad, pad, thumb, thumb, 6.0, 1.0, Rgba(255, 255, 255, 36));
    } else {
        c.draw_minimal_emblem(pad, pad, thumb, accent, 6.0);
    }

    let tx = pad + thumb + 13.0;
    let tw = (TOAST_W as f32) - tx - pad;
    let sub_top = ellipsize(&f.semibold, 11.0, &args.title.to_uppercase(), tw);
    let main_line = ellipsize(&f.semibold, 14.5, args.subtitle, tw);

    c.draw_text_tracked(
        &f.semibold,
        11.0,
        tx,
        26.0,
        &sub_top,
        Rgba(161, 161, 170, 255),
        0.9,
    );
    c.draw_text(
        &f.semibold,
        14.5,
        tx,
        47.0,
        &main_line,
        Rgba(244, 244, 245, 255),
    );

    if let Some(frac) = args.progress {
        let bar_y = (TOAST_H as f32) - 11.0;
        c.fill_rounded_rect(tx, bar_y, tw, 2.5, 1.25, Rgba(255, 255, 255, 34));
        c.fill_rounded_rect(
            tx,
            bar_y,
            (tw * frac.clamp(0.0, 1.0)).max(5.0),
            2.5,
            1.25,
            Rgba(255, 255, 255, 240),
        );
    }

    c.apply_rounded_mask(9.0);
    c.data
}

fn extract_live_region(subtitle: &str) -> String {
    let head = subtitle
        .split(['•', '—', '-'])
        .next()
        .unwrap_or("")
        .trim();
    if head.is_empty() || head.chars().count() > 14 {
        "AO VIVO".to_string()
    } else {
        head.to_uppercase()
    }
}

/// Pure `236 x 236` neutral studio cover art for live radio stations without a custom `cover.png`.
/// Contains no bottom title or corner pills because F3 cards, headers, toasts, and modals layer their own UI.
pub fn render_live_cover_art(badge: &str, accent_hex: &str) -> RgbaImage {
    let accent = parse_hex_rgba(accent_hex);
    let mut c = Canvas::new(TILE_DIM, TILE_DIM);
    c.draw_live_broadcast_art(accent, badge, 118.0, 96.0, 48.0);
    RgbaImage::from_raw(TILE_DIM, TILE_DIM, c.data).expect("valid 236x236 live cover art")
}

/// Renders a clean `236 x 236` square logo for GTA VI's native car radio wheel (`vise.gameui.picture_load`).
pub fn render_wheel_tile(
    cover: Option<&RgbaImage>,
    name: &str,
    subtitle: &str,
    badge: &str,
    accent_hex: &str,
    is_live: bool,
) -> RgbaImage {
    if let Some(img) = cover {
        if img.width() == TILE_DIM && img.height() == TILE_DIM {
            return img.clone();
        }
        return image::imageops::resize(
            img,
            TILE_DIM,
            TILE_DIM,
            image::imageops::FilterType::Lanczos3,
        );
    }
    let f = fonts();
    let accent = parse_hex_rgba(accent_hex);
    let mut c = Canvas::new(TILE_DIM, TILE_DIM);

    if is_live {
        c.draw_live_broadcast_art(accent, badge, 118.0, 112.0, 48.0);
        c.fill_vertical_gradient(
            0.0,
            160.0,
            TILE_DIM as f32,
            76.0,
            Rgba(8, 9, 12, 0),
            Rgba(8, 9, 12, 232),
            1.2,
        );
        c.stroke_rounded_rect(3.0, 3.0, 230.0, 230.0, 14.0, 1.2, Rgba(255, 255, 255, 34));

        // Top centered frosted pill with red live dot + region
        let region = extract_live_region(subtitle);
        let reg_px = 11.5f32;
        let reg_tw = measure_text_width(&f.semibold, reg_px, &region, 0.7);
        let dot_space = 11.0f32;
        let pill_w = (dot_space + reg_tw + 20.0).ceil();
        let pill_h = 24.0f32;
        let pill_x = ((TILE_DIM as f32) - pill_w) * 0.5;
        let pill_y = 12.0f32;
        c.fill_rounded_rect(pill_x, pill_y, pill_w, pill_h, 12.0, Rgba(12, 14, 18, 224));
        c.stroke_rounded_rect(pill_x, pill_y, pill_w, pill_h, 12.0, 1.0, Rgba(255, 255, 255, 40));
        c.fill_circle(pill_x + 11.0, pill_y + pill_h * 0.5, 3.0, Rgba(239, 68, 68, 255));
        c.draw_text_tracked(
            &f.semibold,
            reg_px,
            pill_x + 11.0 + dot_space - 2.0,
            centered_baseline_y(pill_y, pill_h, reg_px),
            &region,
            Rgba(244, 244, 248, 255),
            0.7,
        );

        // Bottom centered station name with subtle shadow
        let upper = name.to_uppercase();
        let mut title_px = 26.0f32;
        let tracking = 1.4f32;
        if measure_text_width(&f.display, title_px, &upper, tracking) > 210.0 {
            title_px = 22.0;
        }
        let label = ellipsize(&f.display, title_px, &upper, 212.0);
        let tw = measure_text_width(&f.display, title_px, &label, tracking);
        let tx = ((TILE_DIM as f32) - tw) * 0.5;
        c.draw_text_tracked(
            &f.display,
            title_px,
            tx + 0.6,
            213.1,
            &label,
            Rgba(4, 5, 8, 190),
            tracking,
        );
        c.draw_text_tracked(
            &f.display,
            title_px,
            tx,
            212.0,
            &label,
            Rgba(250, 250, 252, 255),
            tracking,
        );
        return RgbaImage::from_raw(TILE_DIM, TILE_DIM, c.data).expect("valid 236x236 live wheel tile");
    }

    c.fill_vertical_gradient(
        0.0,
        0.0,
        TILE_DIM as f32,
        TILE_DIM as f32,
        Rgba(30, 34, 42, 255),
        Rgba(13, 15, 20, 255),
        1.1,
    );
    c.draw_minimal_emblem(72.0, 38.0, 112.0, accent, 16.0);
    let title_px = 26.0f32;
    let label = ellipsize(&f.display, title_px, &name.to_uppercase(), (TILE_DIM as f32) - 24.0);
    let tw = measure_text_width(&f.display, title_px, &label, 1.8);
    c.draw_text_tracked(
        &f.display,
        title_px,
        ((TILE_DIM as f32) - tw) * 0.5,
        214.0,
        &label,
        Rgba(244, 244, 245, 255),
        1.8,
    );
    RgbaImage::from_raw(TILE_DIM, TILE_DIM, c.data).expect("valid 236x236 wheel tile")
}

pub struct SlotModalItem<'a> {
    pub slot_num: usize,
    pub station_name: &'a str,
    pub subtitle: &'a str,
    pub cover: Option<&'a RgbaImage>,
    pub accent_hex: &'a str,
    pub is_same_as_target: bool,
}

pub struct SlotModalRenderArgs<'a> {
    pub target_name: &'a str,
    pub target_cover: Option<&'a RgbaImage>,
    pub target_accent_hex: &'a str,
    pub target_current_slot: Option<usize>,
    pub selected_slot: usize,
    pub slots: &'a [SlotModalItem<'a>],
}

/// Renders the `560 x 392` TrueType Favorite / Replace Car Radio Slot modal card.
pub fn render_slot_modal(args: &SlotModalRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let target_accent = parse_hex_rgba(args.target_accent_hex);
    let mut c = Canvas::for_ui(MODAL_W, MODAL_H);
    let w = MODAL_W as f32;
    let h = MODAL_H as f32;

    c.fill_rounded_rect(0.0, 0.0, w, h, 12.0, Rgba(14, 15, 20, 250));
    c.fill_rounded_rect(18.0, 1.0, w - 36.0, 2.5, 1.25, Rgba(245, 184, 46, 225));
    c.stroke_rounded_rect(0.0, 0.0, w, h, 12.0, 1.2, Rgba(255, 255, 255, 58));

    let pad = 22.0f32;
    let t_thumb = 44.0f32;
    if let Some(img) = args.target_cover {
        c.blit_image_rounded(img, pad, 18.0, t_thumb, t_thumb, 7.0);
        c.stroke_rounded_rect(pad, 18.0, t_thumb, t_thumb, 7.0, 1.0, Rgba(255, 255, 255, 48));
    } else {
        c.draw_minimal_emblem(pad, 18.0, t_thumb, target_accent, 7.0);
    }

    let hx = pad + t_thumb + 14.0;
    let hw = w - hx - pad;
    let title = if args.target_current_slot.is_some() {
        "TROCAR POSIÇÃO NA RÁDIO DO CARRO"
    } else {
        "FAVORITAR NA RÁDIO DO CARRO"
    };
    c.draw_text_tracked(&f.display, 21.0, hx, 34.0, title, Rgba(253, 224, 128, 255), 1.4);

    let sub_line = ellipsize(
        &f.semibold,
        13.5,
        &format!("Selecionada: {}", args.target_name),
        hw,
    );
    c.draw_text(&f.semibold, 13.5, hx, 53.0, &sub_line, Rgba(244, 244, 245, 255));
    c.draw_text(
        &f.regular,
        11.5,
        pad,
        79.0,
        "A barra do carro e caixinha têm 4 slots. Escolha qual substituir:",
        Rgba(161, 161, 170, 255),
    );

    let row_x = pad;
    let row_w = w - pad * 2.0;
    let row_y0 = 92.0f32;
    let row_h = 56.0f32;
    let row_gap = 8.0f32;

    for (idx, item) in args.slots.iter().take(4).enumerate() {
        let ry = row_y0 + (idx as f32) * (row_h + row_gap);
        let focused = item.slot_num == args.selected_slot;

        if focused {
            c.fill_rounded_rect(row_x, ry, row_w, row_h, 8.0, Rgba(34, 36, 46, 250));
            c.stroke_rounded_rect(row_x, ry, row_w, row_h, 8.0, 1.6, Rgba(245, 184, 46, 235));
        } else {
            c.fill_rounded_rect(row_x, ry, row_w, row_h, 8.0, Rgba(22, 24, 30, 235));
            c.stroke_rounded_rect(row_x, ry, row_w, row_h, 8.0, 1.0, Rgba(255, 255, 255, 26));
        }

        // Crisp `[1]..[4]` number pill
        let np_sz = 28.0f32;
        let np_x = row_x + 11.0;
        let np_y = ry + (row_h - np_sz) * 0.5;
        let (np_bg, np_fg) = if focused {
            (Rgba(245, 184, 46, 245), Rgba(14, 15, 20, 255))
        } else {
            (Rgba(255, 255, 255, 24), Rgba(228, 228, 231, 255))
        };
        c.fill_rounded_rect(np_x, np_y, np_sz, np_sz, 6.0, np_bg);
        let n_str = item.slot_num.to_string();
        let n_tw = measure_text_width(&f.mono, 13.0, &n_str, 0.0);
        c.draw_text(
            &f.mono,
            13.0,
            np_x + (np_sz - n_tw) * 0.5,
            centered_baseline_y(np_y, np_sz, 13.0),
            &n_str,
            np_fg,
        );

        // Mini cover thumbnail
        let cov_sz = 38.0f32;
        let cov_x = np_x + np_sz + 10.0;
        let cov_y = ry + (row_h - cov_sz) * 0.5;
        let item_accent = parse_hex_rgba(item.accent_hex);
        if let Some(img) = item.cover {
            c.blit_image_rounded(img, cov_x, cov_y, cov_sz, cov_sz, 6.0);
            c.stroke_rounded_rect(cov_x, cov_y, cov_sz, cov_sz, 6.0, 1.0, Rgba(255, 255, 255, 38));
        } else {
            c.draw_minimal_emblem(cov_x, cov_y, cov_sz, item_accent, 6.0);
        }

        let action_area_w = if item.is_same_as_target {
            66.0f32
        } else if focused {
            136.0f32
        } else {
            54.0f32
        };
        let tx = cov_x + cov_sz + 12.0;
        let name_budget = (row_x + row_w - 14.0 - action_area_w - tx).max(110.0);
        let st_name = ellipsize(&f.semibold, 14.5, item.station_name, name_budget);
        let st_sub = ellipsize(&f.regular, 11.5, item.subtitle, name_budget);
        c.draw_text(
            &f.semibold,
            14.5,
            tx,
            ry + 25.0,
            &st_name,
            if focused { Rgba(255, 255, 255, 255) } else { Rgba(228, 228, 231, 255) },
        );
        c.draw_text(&f.regular, 11.5, tx, ry + 42.0, &st_sub, Rgba(142, 142, 152, 255));

        let rx_right = row_x + row_w - 12.0;
        if item.is_same_as_target {
            let lbl = "ATUAL";
            let lw = measure_text_width(&f.semibold, 11.0, lbl, 0.5) + 14.0;
            let bx = rx_right - lw;
            let by = ry + (row_h - 22.0) * 0.5;
            c.fill_rounded_rect(bx, by, lw, 22.0, 5.0, Rgba(34, 197, 94, 34));
            c.stroke_rounded_rect(bx, by, lw, 22.0, 5.0, 1.0, Rgba(74, 222, 128, 160));
            c.draw_text_tracked(
                &f.semibold,
                11.0,
                bx + 7.0,
                centered_baseline_y(by, 22.0, 11.0),
                lbl,
                Rgba(134, 239, 172, 255),
                0.5,
            );
        } else if focused {
            let kw = (measure_text_width(&f.mono, 10.5, hint_key("Enter"), 0.2) + 11.0).ceil();
            let lbl = "Substituir";
            let ltw = measure_text_width(&f.semibold, 11.5, lbl, 0.2);
            let k_x = rx_right - kw;
            let k_y = ry + (row_h - 20.0) * 0.5;
            c.draw_keycap(k_x, k_y, 20.0, hint_key("Enter"), 10.5);
            c.draw_text_tracked(
                &f.semibold,
                11.5,
                k_x - ltw - 7.0,
                centered_baseline_y(k_y, 20.0, 11.5),
                lbl,
                Rgba(253, 224, 128, 255),
                0.2,
            );
        } else {
            let lbl = format!("Slot {}", item.slot_num);
            let ltw = measure_text_width(&f.mono, 11.0, &lbl, 0.0);
            c.draw_text(
                &f.mono,
                11.0,
                rx_right - ltw,
                centered_baseline_y(ry, row_h, 11.0),
                &lbl,
                Rgba(113, 113, 122, 255),
            );
        }
    }

    // Bottom crisp keycap legend
    let foot_y = h - 34.0;
    let key_h = 20.0f32;
    let mut fx = pad;
    let hints = [
        ("Cima/Baixo", "Escolher"),
        (hint_key("Enter"), "Substituir"),
        ("1-4", "Direto"),
        (hint_key("Esc"), "Cancelar"),
    ];
    for (k, d) in hints {
        let kw = c.draw_keycap(fx, foot_y, key_h, k, 10.0);
        fx += kw + 5.0;
        let dw = c.draw_text(
            &f.regular,
            11.5,
            fx,
            centered_baseline_y(foot_y, key_h, 11.5),
            d,
            Rgba(148, 148, 158, 255),
        );
        fx += dw + 15.0;
    }

    c.apply_rounded_mask(12.0);
    c.data
}

/// O aparelho em uso: 0 teclado, 1 controle Xbox, 2 controle PlayStation.
static PAD_KIND: AtomicU8 = AtomicU8::new(0);

/// Devolve `true` se mudou (o painel precisa ser redesenhado).
pub fn set_pad_kind(kind: u8) -> bool {
    let kind = kind.min(2);
    PAD_KIND.swap(kind, Ordering::Relaxed) != kind
}

/// O botao do controle que faz o mesmo que a tecla, ou a propria tecla no teclado.
fn key_for(kind: u8, key: &'static str) -> &'static str {
    match (kind, key) {
        (1 | 2, "Setas") => "Esq/Dir",
        (1 | 2, "Tab") => "Cima",
        (1, "Enter") => "A",
        (1, "F2") => "Y",
        (1, "-/+") => "LT/RT",
        (1, "Del") => "X",
        (1, "PgUp/Dn") => "LB/RB",
        (1, "F3" | "Esc") => "B",
        (2, "Enter") => "X",
        (2, "F2") => "Triângulo",
        (2, "-/+") => "L2/R2",
        (2, "Del") => "Quadrado",
        (2, "PgUp/Dn") => "L1/R1",
        (2, "F3" | "Esc") => "Bolinha",
        _ => key,
    }
}

fn hint_key(key: &'static str) -> &'static str {
    key_for(PAD_KIND.load(Ordering::Relaxed), key)
}

/// No controle so aparecem as dicas que tem botao.
fn pad_hint_groups(kind: u8, extras: bool, has_track: bool) -> Vec<Vec<FooterHint>> {
    let k = |key| key_for(kind, key);
    if extras {
        return vec![
            vec![(k("Setas"), "Escolher", 0), (k("Enter"), "Alternar", 0)],
            vec![(k("Tab"), "Voltar p/ Rádio", 0), (k("PgUp/Dn"), "Página", 2)],
            vec![(k("F3"), "Fechar", 0)],
        ];
    }
    let mut player = vec![(k("-/+"), "Volume", 2)];
    if has_track {
        player.insert(0, (k("F2"), "Pausar", 1));
        player.push((k("Del"), "Parar", 2));
    }
    vec![
        vec![(k("Setas"), "Andar", 0), (k("Enter"), "Tocar", 0), (k("PgUp/Dn"), "Pular 6", 3)],
        player,
        vec![(k("Tab"), "Extras", 3), (k("F3"), "Fechar", 0)],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_controle_o_rodape_so_mostra_botoes() {
        for kind in [1u8, 2] {
            for extras in [false, true] {
                for (key, _, _) in pad_hint_groups(kind, extras, true).into_iter().flatten() {
                    assert!(!["Setas", "Enter", "Tab", "F2", "F3", "Del", "PgUp/Dn", "-/+", "Esc"].contains(&key), "{key}");
                    for ch in key.chars() {
                        assert_ne!(fonts().mono.glyph_id(ch).0, 0, "a fonte das teclas nao tem {ch}");
                    }
                }
            }
        }
        assert_eq!(key_for(0, "Enter"), "Enter");
        assert_eq!(key_for(2, "F3"), "Bolinha");
    }

    #[test]
    fn footer_hints_drop_least_important_instead_of_overlapping() {
        let groups = footer_hint_groups(true, true);
        let measure = |k: &str, d: &str| (k.chars().count() + d.chars().count()) as f32 * 8.0;
        // Plenty of room: everything is kept.
        let all = fit_footer_hints(&groups, 10_000.0, measure);
        assert_eq!(all.iter().map(|g| g.len()).sum::<usize>(), 14);
        // Tight room: essentials (priority 0) survive, F11 (priority 6) goes first.
        let tight = fit_footer_hints(&groups, 420.0, measure);
        let flat: Vec<&str> = tight.iter().flatten().map(|(k, _)| *k).collect();
        assert!(flat.contains(&"Enter") && flat.contains(&"F3"));
        assert!(!flat.contains(&"F11"));
        // Impossible room: still never drops essentials, never panics.
        let none = fit_footer_hints(&groups, 1.0, measure);
        let flat: Vec<&str> = none.iter().flatten().map(|(k, _)| *k).collect();
        assert_eq!(flat, vec!["Setas", "Enter", "F3"]);
    }

    #[test]
    fn renders_all_ui_surfaces_with_accents() {
        let tile = render_tile_card(&TileRenderArgs {
            cover: None,
            name: "Minha Rádio FM",
            subtitle: "Energia & Foco",
            badge: "FM 104.5",
            mode: StationMode::Radio,
            accent_hex: "#eab308",
            is_live: false,
            track_count: 3,
            vinheta_count: 1,
            saved_pos: 0.0,
            is_active: true,
            is_paused: false,
            wheel_slot: Some(1),
        });
        assert_eq!(tile.len(), (tile_px() * tile_px() * 4) as usize);
        assert!(tile.iter().any(|&b| b > 0));

        let hero_slots = vec![
            HeroSlot { cover: None, accent_hex: "#94a3b8", filled: true, is_playing: true },
            HeroSlot { cover: None, accent_hex: "#c27832", filled: true, is_playing: false },
            HeroSlot { cover: None, accent_hex: "#71717a", filled: false, is_playing: false },
            HeroSlot { cover: None, accent_hex: "#71717a", filled: false, is_playing: false },
        ];
        let header = render_header(&HeaderRenderArgs {
            f3_section: "radio",
            extras_active_count: 6,
            extras_total: 9,
            selected_extra_key: "K",
            selected_extra_title: "Clima Vivo",
            selected_extra_desc: "Teste",
            selected_extra_status: "Ligado",
            selected_extra_tone: "on",
            selected_extra_accent: "#38bdf8",
            selected_extra_art: "clima",
            mod_enabled: true,
            car_only: true,
            mission_original_sound: false,
            car_voices: false,
            wheel_mode: "todas",
            active_is_live: false,
            dj_enabled: true,
            active_cover: None,
            active_name: Some("Sub Zero FM"),
            active_accent_hex: "#38bdf8",
            track_title: "Bangarang",
            track_artist: "Skrillex",
            paused: false,
            auto_paused: false,
            is_vinheta: false,
            slots: &hero_slots,
            shown_count: 18,
        });
        assert_eq!(header.len(), header_bytes());
        assert!(header.iter().any(|&b| b > 0));

        let footer = render_footer(&FooterRenderArgs {
            has_track: true,
            is_live: false,
            elapsed: 84.0,
            duration: 221.0,
            volume: 0.75,
            pick_slots: true,
            extras_mode: false,
            error: None,
        });
        assert_eq!(footer.len(), footer_bytes());
        assert!(footer.iter().any(|&b| b > 0));

        let toast = render_toast(&ToastRenderArgs {
            cover: None,
            title: "Treino Academia",
            subtitle: "DJ Max — Pump It Up Mix",
            accent_hex: "#eab308",
            progress: Some(0.35),
        });
        assert_eq!(toast.len(), toast_bytes());
        assert!(toast.iter().any(|&b| b > 0));

        let modal_items = vec![
            SlotModalItem {
                slot_num: 1,
                station_name: "CD-R 2000",
                subtitle: "Pop 2000",
                cover: None,
                accent_hex: "#94a3b8",
                is_same_as_target: false,
            },
            SlotModalItem {
                slot_num: 2,
                station_name: "Rewind 80/90",
                subtitle: "Flashback",
                cover: None,
                accent_hex: "#c27832",
                is_same_as_target: true,
            },
        ];
        let modal = render_slot_modal(&SlotModalRenderArgs {
            target_name: "Estúdio Talk",
            target_cover: None,
            target_accent_hex: "#c69668",
            target_current_slot: None,
            selected_slot: 1,
            slots: &modal_items,
        });
        assert_eq!(modal.len(), modal_bytes());
        assert!(modal.iter().any(|&b| b > 0));

        if let Ok(dir) = std::env::var("VICEWAVES_PREVIEW_DIR") {
            let p = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&p);
            if let Some(img) = RgbaImage::from_raw(header_dims().0, header_dims().1, header) {
                let _ = img.save(p.join("preview_header.png"));
            }
            if let Some(img) = RgbaImage::from_raw(tile_px(), tile_px(), tile) {
                let _ = img.save(p.join("preview_tile.png"));
            }
            if let Some(img) = RgbaImage::from_raw(footer_dims().0, footer_dims().1, footer) {
                let _ = img.save(p.join("preview_footer.png"));
            }
            if let Some(img) = RgbaImage::from_raw(toast_dims().0, toast_dims().1, toast) {
                let _ = img.save(p.join("preview_toast.png"));
            }
            let stations_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join("stations");
            let scanned = crate::stations::scan_stations(&stations_root);
            for (idx, st) in scanned.iter().enumerate() {
                let cov = st.cover_path.as_ref().and_then(|cp| {
                    image::open(cp).ok().map(|im| {
                        image::imageops::resize(
                            &im.to_rgba8(),
                            TILE_DIM,
                            TILE_DIM,
                            image::imageops::FilterType::Lanczos3,
                        )
                    })
                });
                let card = render_tile_card(&TileRenderArgs {
                    cover: cov.as_ref(),
                    name: &st.name,
                    subtitle: &st.subtitle,
                    badge: &st.badge,
                    mode: st.mode,
                    accent_hex: &st.accent,
                    is_live: st.is_live,
                    track_count: st.tracks.len(),
                    vinheta_count: st.vinhetas.len(),
                    saved_pos: 0.0,
                    is_active: idx == 0,
                    is_paused: false,
                    wheel_slot: if idx < 4 { Some(idx + 1) } else { None },
                });
                if let Some(img) = RgbaImage::from_raw(tile_px(), tile_px(), card) {
                    let _ = img.save(p.join(format!("preview_card_{idx}.png")));
                }
            }
        }
    }

    /// Monta o F3 inteiro como o Luau desenha, para conferir o visual sem abrir o jogo:
    /// `VICEWAVES_PREVIEW_DIR=/tmp/f3 cargo test --lib previa_do_painel -- --ignored`
    #[test]
    #[ignore]
    fn previa_do_painel() {
        let out = std::path::PathBuf::from(std::env::var("VICEWAVES_PREVIEW_DIR").expect("VICEWAVES_PREVIEW_DIR"));
        let _ = std::fs::create_dir_all(&out);
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("stations");
        let mut all = crate::stations::scan_stations(&root);
        crate::stations::append_world_radios(&out, &mut all);
        let cover_of = |st: &crate::stations::Station| -> Option<RgbaImage> {
            match st.cover_path.as_ref().and_then(|p| image::open(p).ok()) {
                Some(im) => Some(image::imageops::resize(
                    &im.to_rgba8(),
                    TILE_DIM,
                    TILE_DIM,
                    image::imageops::FilterType::Lanczos3,
                )),
                None if st.is_live => crate::live_covers::load(&st.id),
                None => None,
            }
        };
        for (vh, mode, playing) in [(1440u32, "quatro", true), (1440, "mundo", false), (1080, "todas", true), (1440, "original", false)] {
            let k = (vh as f32 / 1080.0).clamp(0.85, 1.5);
            let px = |v: f32| (v * k).floor() as u32;
            set_ui_ss_milli((k * 1000.0).round() as u32);
            let panel_w = px(1024.0);
            let (pad, gap) = (px(22.0), px(12.0));
            let tile = (panel_w - pad * 2 - gap * 5) / 6;
            set_tile_px(tile);
            let list: Vec<_> = all.iter().filter(|s| s.is_live == (mode == "mundo")).collect();
            let covers: Vec<_> = list.iter().take(6).map(|s| cover_of(s)).collect();
            let slots: Vec<_> = list
                .iter()
                .zip(&covers)
                .take(4)
                .enumerate()
                .map(|(i, (s, c))| HeroSlot { cover: c.as_ref(), accent_hex: &s.accent, filled: true, is_playing: playing && i == 1 })
                .collect();
            let (hw, hh) = header_dims();
            let (fw, fh) = footer_dims();
            set_pad_kind(if mode == "original" { 2 } else { 0 });
            let panel_h = hh + px(14.0) + tile + pad + fh;
            let mut c = Canvas::with_pixels(panel_w + 80, panel_h + 80, 1.0);
            c.fill_rect(0.0, 0.0, 9999.0, 9999.0, Rgba(58, 52, 66, 255));
            c.fill_rounded_rect(40.0, 40.0, panel_w as f32, panel_h as f32, 14.0 * k, Rgba(17, 17, 20, 245));
            let mut put = |img: Vec<u8>, w: u32, h: u32, x: u32, y: u32, a: f32| {
                for yy in 0..h {
                    for xx in 0..w {
                        let i = ((yy * w + xx) * 4) as usize;
                        c.blend_pixel((x + xx) as i32, (y + yy) as i32, Rgba(img[i], img[i + 1], img[i + 2], img[i + 3]), a);
                    }
                }
            };
            let act = if playing { list.get(1) } else { None };
            put(
                render_header(&HeaderRenderArgs {
                    f3_section: "radio",
                    extras_active_count: 6,
                    extras_total: 9,
                    selected_extra_key: "K",
                    selected_extra_title: "Clima Vivo",
                    selected_extra_desc: EXTRAS_ITEMS[0].full_desc,
                    selected_extra_status: "Ligado",
                    selected_extra_tone: "on",
                    selected_extra_accent: "#38bdf8",
            selected_extra_art: "clima",
                    mod_enabled: true,
                    car_only: true,
                    mission_original_sound: false,
                    car_voices: false,
                    wheel_mode: mode,
                    active_is_live: false,
                    dj_enabled: true,
                    active_cover: if playing { covers.get(1).and_then(|c| c.as_ref()) } else { None },
                    active_name: act.map(|s| s.name.as_str()),
                    active_accent_hex: "#ff2a6d",
                    track_title: "Nome da música que está tocando",
                    track_artist: "Nome do artista",
                    paused: false,
                    auto_paused: false,
                    is_vinheta: false,
                    slots: &slots,
                    shown_count: list.len(),
                }),
                hw, hh, 40, 40, 1.0,
            );
            for (i, (st, cov)) in list.iter().zip(&covers).enumerate() {
                let card = render_tile_card(&TileRenderArgs {
                    cover: cov.as_ref(),
                    name: &st.name,
                    subtitle: &st.subtitle,
                    badge: &st.badge,
                    mode: st.mode,
                    accent_hex: &st.accent,
                    is_live: st.is_live,
                    track_count: 1,
                    vinheta_count: 1,
                    saved_pos: 0.0,
                    is_active: playing && i == 1,
                    is_paused: false,
                    wheel_slot: if mode == "quatro" && i < 4 { Some(i + 1) } else { None },
                });
                let x = 40 + pad + (i as u32) * (tile + gap);
                put(card, tile, tile, x, 40 + hh + px(14.0), if i == 0 { 1.0 } else { 0.88 });
            }
            put(
                render_footer(&FooterRenderArgs {
                    has_track: playing,
                    is_live: false,
                    elapsed: 84.0,
                    duration: 221.0,
                    volume: 0.8,
                    pick_slots: mode == "quatro",
                    extras_mode: false,
                    error: None,
                }),
                fw, fh, 40, 40 + panel_h - fh, 1.0,
            );
            c.stroke_rounded_rect(
                39.0 + pad as f32, 39.0 + (hh + px(14.0)) as f32, tile as f32 + 2.0, tile as f32 + 2.0,
                12.0 * k, 2.2, Rgba(255, 255, 255, 240),
            );
            RgbaImage::from_raw(c.w, c.h, c.data).unwrap().save(out.join(format!("f3_{vh}_{mode}.png"))).unwrap();
        }
        // Previa da secao Extras & Mods em 1440p: pagina do ViceWaves e a dos outros mods
        let mut specs: Vec<ExtraSpec<'_>> = EXTRAS_ITEMS.iter().map(|e| ExtraSpec { ..*e }).collect();
        specs.extend(crate::mods::samples());
        for page in 0..specs.len().div_ceil(EXTRAS_PER_PAGE) {
            let specs = &specs[page * EXTRAS_PER_PAGE..];
            let sel = page.min(specs.len() - 1);
            let k = (1440f32 / 1080.0).clamp(0.85, 1.5);
            let px = |v: f32| (v * k).floor() as u32;
            set_ui_ss_milli((k * 1000.0).round() as u32);
            let panel_w = px(1024.0);
            let (pad, gap) = (px(22.0), px(12.0));
            let tile = (panel_w - pad * 2 - gap * 5) / 6;
            set_tile_px(tile);
            let (hw, hh) = header_dims();
            let (fw, fh) = footer_dims();
            set_pad_kind(if page == 2 { 2 } else { 0 }); // a ultima pagina sai com os botoes do PS4
            let panel_h = hh + px(14.0) + tile + pad + fh;
            let mut c = Canvas::with_pixels(panel_w + 80, panel_h + 80, 1.0);
            c.fill_rect(0.0, 0.0, 9999.0, 9999.0, Rgba(58, 52, 66, 255));
            c.fill_rounded_rect(40.0, 40.0, panel_w as f32, panel_h as f32, 14.0 * k, Rgba(17, 17, 20, 245));
            let mut put = |img: Vec<u8>, w: u32, h: u32, x: u32, y: u32, a: f32| {
                for yy in 0..h {
                    for xx in 0..w {
                        let i = ((yy * w + xx) * 4) as usize;
                        c.blend_pixel((x + xx) as i32, (y + yy) as i32, Rgba(img[i], img[i + 1], img[i + 2], img[i + 3]), a);
                    }
                }
            };
            put(
                render_header(&HeaderRenderArgs {
                    f3_section: "extras",
                    extras_active_count: 9,
                    extras_total: 11,
                    selected_extra_key: specs[sel].key,
                    selected_extra_title: specs[sel].title,
                    selected_extra_desc: specs[sel].full_desc,
                    selected_extra_status: "Ligado",
                    selected_extra_tone: "on",
                    selected_extra_accent: specs[sel].accent_hex,
                    selected_extra_art: specs[sel].art,
                    mod_enabled: true,
                    car_only: true,
                    mission_original_sound: false,
                    car_voices: false,
                    wheel_mode: "quatro",
                    active_is_live: false,
                    dj_enabled: true,
                    active_cover: None,
                    active_name: None,
                    active_accent_hex: "#ff2a6d",
                    track_title: "",
                    track_artist: "",
                    paused: false,
                    auto_paused: false,
                    is_vinheta: false,
                    slots: &[],
                    shown_count: 7,
                }),
                hw, hh, 40, 40, 1.0,
            );
            let sample_states = [
                ("on", "Ligado"),
                ("on", "Ligado"),
                ("on", "Ligado"),
                ("off", "Desligado"),
                ("on", "Ligado"),
                ("mid", "Sem tremor"),
            ];
            for (i, (tone, st)) in sample_states.iter().enumerate().take(specs.len()) {
                let card = render_extra_card(&ExtraCardRenderArgs {
                    spec: &specs[i],
                    tone,
                    status: st,
                });
                let x = 40 + pad + (i as u32) * (tile + gap);
                put(card, tile, tile, x, 40 + hh + px(14.0), if i == sel { 1.0 } else { 0.90 });
            }
            put(
                render_footer(&FooterRenderArgs {
                    has_track: true,
                    is_live: false,
                    elapsed: 84.0,
                    duration: 221.0,
                    volume: 0.8,
                    pick_slots: false,
                    extras_mode: true,
                    error: None,
                }),
                fw, fh, 40, 40 + panel_h - fh, 1.0,
            );
            c.stroke_rounded_rect(
                39.0 + (pad + sel as u32 * (tile + gap)) as f32, 39.0 + (hh + px(14.0)) as f32, tile as f32 + 2.0, tile as f32 + 2.0,
                12.0 * k, 2.2, Rgba(255, 255, 255, 240),
            );
            RgbaImage::from_raw(c.w, c.h, c.data).unwrap().save(out.join(format!("f3_1440_extras_{page}.png"))).unwrap();
        }
    }

    #[test]
    fn live_broadcast_covers_render_and_region_extracts() {
        assert_eq!(extract_live_region("Brasil • Pop, Hits & Notícias"), "BRASIL");
        assert_eq!(extract_live_region("Miami — Ocean Drive"), "MIAMI");
        assert_eq!(extract_live_region(""), "AO VIVO");
        assert_eq!(
            extract_live_region("Uma descrição muito longa sem separador"),
            "AO VIVO"
        );

        let cover = render_live_cover_art("100.9", "#ef4444");
        assert_eq!(cover.dimensions(), (TILE_DIM, TILE_DIM));
        assert!(cover.as_raw().iter().any(|&b| b > 0));

        let wheel = render_wheel_tile(
            None,
            "Jovem Pan FM",
            "Brasil • Pop, Hits & Notícias",
            "100.9",
            "#ef4444",
            true,
        );
        assert_eq!(wheel.dimensions(), (TILE_DIM, TILE_DIM));
        assert!(wheel.as_raw().iter().any(|&b| b > 0));

        let wheel_synth = render_wheel_tile(
            None,
            "Nightride FM",
            "Mundo • Synthwave 320k",
            "SYNTH",
            "#d946ef",
            true,
        );
        assert_eq!(wheel_synth.dimensions(), (TILE_DIM, TILE_DIM));

        if let Ok(dir) = std::env::var("VW_DUMP_PREVIEW_DIR") {
            let p = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&p);
            let _ = wheel.save(p.join("preview_wheel_jp.png"));
            let _ = wheel_synth.save(p.join("preview_wheel_synth.png"));

            let f3_card = render_tile_card(&TileRenderArgs {
                cover: Some(&cover),
                name: "Jovem Pan FM",
                subtitle: "Brasil • Pop, Hits & Notícias",
                badge: "100.9",
                mode: StationMode::Radio,
                accent_hex: "#ef4444",
                is_live: true,
                track_count: 0,
                vinheta_count: 0,
                saved_pos: 0.0,
                is_active: false,
                is_paused: false,
                wheel_slot: Some(1),
            });
            if let Some(img) = RgbaImage::from_raw(tile_px(), tile_px(), f3_card) {
                let _ = img.save(p.join("preview_f3_jp.png"));
            }
            let f3_card_no_slot = render_tile_card(&TileRenderArgs {
                cover: Some(&render_live_cover_art("SYNTH", "#d946ef")),
                name: "Nightride FM",
                subtitle: "Mundo • Synthwave 320k",
                badge: "SYNTH",
                mode: StationMode::Radio,
                accent_hex: "#d946ef",
                is_live: true,
                track_count: 0,
                vinheta_count: 0,
                saved_pos: 0.0,
                is_active: true,
                is_paused: false,
                wheel_slot: None,
            });
            if let Some(img) = RgbaImage::from_raw(tile_px(), tile_px(), f3_card_no_slot) {
                let _ = img.save(p.join("preview_f3_synth.png"));
            }
        }
    }
}
