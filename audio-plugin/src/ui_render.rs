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
use std::sync::atomic::{AtomicU32, Ordering};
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

/// Maior fator de supersampling das superficies do F3 (cabecalho, rodape, aviso).
/// O jogo estica a imagem para a tela (1,33x em 1440p, 2x em 4K): desenhar em 2x e deixar
/// o jogo REDUZIR mantem o texto nitido; esticar uma imagem de 1x o borra.
pub const UI_SS_MAX: u32 = 2;

/// Fator padrao em DECIMOS: 15 = 1,5x. Em 2x so o topo do F3 tem ~5 MB e estoura os 8 MB que o
/// VISE novo da a cada script (F3 preto); em 1x o jogo estica a imagem e o texto serrilha.
/// 1,5x (topo com ~2,7 MB) cabe na memoria e deixa o texto bem mais nitido.
pub const UI_SS_DEFAULT_TENTHS: u32 = 15;

static UI_SS_TENTHS: AtomicU32 = AtomicU32::new(UI_SS_DEFAULT_TENTHS);

/// Fator atual em decimos (10 = tamanho antigo 1x, usado como reserva se faltar memoria).
pub fn ui_ss_tenths() -> u32 {
    UI_SS_TENTHS.load(Ordering::Relaxed).clamp(10, UI_SS_MAX * 10)
}

/// Fator atual (1.0, 1.5 ou 2.0).
pub fn ui_ss() -> f32 {
    ui_ss_tenths() as f32 / 10.0
}

pub fn set_ui_ss_tenths(v: u32) {
    UI_SS_TENTHS.store(v.clamp(10, UI_SS_MAX * 10), Ordering::Relaxed);
}

/// Tamanho logico -> pixels no fator atual (1024 -> 1536 em 1,5x; todos os tamanhos dao exato).
fn scaled(v: u32) -> u32 {
    (v * ui_ss_tenths() + 5) / 10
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
            Rgba(26, 30, 38, 255),
            Rgba(13, 15, 20, 255),
            1.15,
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
            let snap_x = if px <= 24.0 * ss {
                cursor_x.round()
            } else {
                cursor_x
            };
            let glyph = gid.with_scale_and_position(
                PxScale::from(px),
                ab_glyph::point(snap_x, base_y),
            );
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let ox = bounds.min.x.floor() as i32;
                let oy = bounds.min.y.floor() as i32;
                outlined.draw(|gx, gy, cov| {
                    if cov > 0.01 {
                        // Perceptual white-on-dark stem boost prevents thin diacritics from looking eroded
                        let adj_cov = if luma > 120.0 {
                            cov.clamp(0.0, 1.0).powf(0.68)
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

    fn draw_text_shadow(
        &mut self,
        font: &FontRef<'static>,
        px: f32,
        x: f32,
        baseline_y: f32,
        text: &str,
        color: Rgba,
    ) -> f32 {
        self.draw_text(
            font,
            px,
            x + 0.6,
            baseline_y + 1.1,
            text,
            Rgba(4, 5, 8, 175),
        );
        self.draw_text(font, px, x, baseline_y, text, color)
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

/// Renders one `256 x 256` RGBA8 station card: crisp poster art, smooth dark bottom scrim,
/// discreet top-right charcoal tag (`PODCAST` / `RÁDIO` / `FM 104.5`), minimalist white EQ
/// `NO AR` pill when playing, and clean Inter title + subtitle.
pub fn render_tile_card(args: &TileRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let accent = parse_hex_rgba(args.accent_hex);
    let mut c = Canvas::new(TILE_DIM, TILE_DIM);

    c.fill_rect(0.0, 0.0, TILE_DIM as f32, TILE_DIM as f32, Rgba(20, 20, 24, 255));
    if let Some(img) = args.cover {
        c.blit_image_rounded(img, 0.0, 0.0, TILE_DIM as f32, TILE_DIM as f32, 0.0);
    } else {
        c.fill_vertical_gradient(
            0.0,
            0.0,
            TILE_DIM as f32,
            TILE_DIM as f32,
            accent.scale_rgb(0.24).with_alpha(255),
            Rgba(14, 15, 19, 255),
            1.1,
        );
        c.draw_minimal_emblem(68.0, 38.0, 100.0, accent, 14.0);
    }

    // Smooth dark bottom scrim (40% -> 100%, matching `.card-scrim`) + solid base for bright covers
    c.fill_vertical_gradient(
        0.0,
        96.0,
        TILE_DIM as f32,
        140.0,
        Rgba(8, 9, 12, 0),
        Rgba(8, 9, 12, 248),
        1.30,
    );
    c.fill_vertical_gradient(
        0.0,
        178.0,
        TILE_DIM as f32,
        58.0,
        Rgba(8, 9, 12, 0),
        Rgba(8, 9, 12, 250),
        0.75,
    );

    // Top-right discreet frosted dark tag (e.g. PODCAST / RÁDIO / FM 104.5)
    let badge_text = args.badge.to_uppercase();
    let badge_px = 12.5f32;
    let badge_tw = measure_text_width(&f.semibold, badge_px, &badge_text, 0.45);
    let bw = (badge_tw + 18.0).ceil();
    let bh = 24.0f32;
    let bx = (TILE_DIM as f32) - bw - 9.0;
    let by = 9.0f32;
    c.fill_rounded_rect(bx, by, bw, bh, 5.0, Rgba(8, 9, 12, 210));
    c.stroke_rounded_rect(bx, by, bw, bh, 5.0, 1.0, Rgba(255, 255, 255, 36));
    c.draw_text_tracked(
        &f.semibold,
        badge_px,
        bx + (bw - badge_tw) * 0.5,
        centered_baseline_y(by, bh, badge_px),
        &badge_text,
        Rgba(244, 244, 248, 255),
        0.45,
    );

    // Top-left minimalist live pill (3 crisp white EQ bars + `NO AR`, or `PAUSADO`)
    if args.is_active {
        let live_px = 12.0f32;
        if args.is_paused {
            let txt = "PAUSADO";
            let tw = measure_text_width(&f.semibold, live_px, txt, 0.45);
            let lw = (tw + 16.0).ceil();
            c.fill_rounded_rect(9.0, 9.0, lw, bh, 5.0, Rgba(8, 9, 12, 214));
            c.stroke_rounded_rect(9.0, 9.0, lw, bh, 5.0, 1.0, Rgba(255, 255, 255, 38));
            c.draw_text_tracked(
                &f.semibold,
                live_px,
                9.0 + (lw - tw) * 0.5,
                centered_baseline_y(9.0, bh, live_px),
                txt,
                Rgba(175, 175, 185, 255),
                0.45,
            );
        } else {
            let txt = "NO AR";
            let tw = measure_text_width(&f.semibold, live_px, txt, 0.45);
            let eq_w = 12.0f32;
            let lw = (eq_w + 6.0 + tw + 16.0).ceil();
            c.fill_rounded_rect(9.0, 9.0, lw, bh, 5.0, Rgba(8, 9, 12, 222));
            c.stroke_rounded_rect(9.0, 9.0, lw, bh, 5.0, 1.0, Rgba(255, 255, 255, 48));
            // 3 minimalist white EQ bars
            let eq_x = 16.0f32;
            let eq_base = 27.0f32;
            c.fill_rounded_rect(eq_x, eq_base - 6.0, 2.2, 6.0, 1.0, Rgba(255, 255, 255, 255));
            c.fill_rounded_rect(eq_x + 4.0, eq_base - 11.0, 2.2, 11.0, 1.0, Rgba(255, 255, 255, 255));
            c.fill_rounded_rect(eq_x + 8.0, eq_base - 8.0, 2.2, 8.0, 1.0, Rgba(255, 255, 255, 255));
            c.draw_text_tracked(
                &f.semibold,
                live_px,
                eq_x + eq_w + 5.0,
                centered_baseline_y(9.0, bh, live_px),
                txt,
                Rgba(255, 255, 255, 255),
                0.45,
            );
        }
    }

    // Top-left live pill for inactive live radio tiles (`● AO VIVO`)
    if !args.is_active && args.is_live {
        let live_px = 11.5f32;
        let txt = "AO VIVO";
        let tw = measure_text_width(&f.semibold, live_px, txt, 0.45);
        let dot_space = 11.0f32;
        let lw = (dot_space + tw + 16.0).ceil();
        c.fill_rounded_rect(9.0, 9.0, lw, bh, 5.0, Rgba(24, 10, 12, 224));
        c.stroke_rounded_rect(9.0, 9.0, lw, bh, 5.0, 1.0, Rgba(239, 68, 68, 210));
        c.fill_circle(16.5, 9.0 + bh * 0.5, 3.0, Rgba(239, 68, 68, 255));
        c.draw_text_tracked(
            &f.semibold,
            live_px,
            9.0 + 6.5 + dot_space - 1.0,
            centered_baseline_y(9.0, bh, live_px),
            txt,
            Rgba(254, 226, 226, 255),
            0.45,
        );
    }

    // Top-left gold car-wheel badge (`CARRO #1..#4`) when assigned to native car/speaker wheel
    if let Some(slot_num) = args.wheel_slot {
        let wy = if args.is_active || args.is_live { 38.0f32 } else { 9.0f32 };
        let label = format!("CARRO #{slot_num}");
        let w_px = 12.0f32;
        let w_tw = measure_text_width(&f.semibold, w_px, &label, 0.35);
        let dot_space = 12.0f32;
        let pill_w = (dot_space + w_tw + 16.0).ceil();
        c.fill_rounded_rect(9.0, wy, pill_w, bh, 5.0, Rgba(18, 14, 8, 228));
        c.stroke_rounded_rect(9.0, wy, pill_w, bh, 5.0, 1.1, Rgba(245, 184, 46, 220));
        c.fill_circle(17.0, wy + bh * 0.5, 3.0, Rgba(251, 191, 36, 255));
        c.draw_text_tracked(
            &f.semibold,
            w_px,
            9.0 + 7.0 + dot_space - 1.0,
            centered_baseline_y(wy, bh, w_px),
            &label,
            Rgba(253, 228, 138, 255),
            0.35,
        );
    }

    // Bottom card text: Inter SemiBold title + Inter Regular muted zinc subtitle
    let title_px = 18.0f32;
    let title = ellipsize(&f.semibold, title_px, args.name, (TILE_DIM as f32) - 24.0);
    c.draw_text_shadow(
        &f.semibold,
        title_px,
        12.0,
        200.0,
        &title,
        Rgba(252, 252, 255, 255),
    );

    let sub_raw = if args.mode == StationMode::Podcast && args.saved_pos > 2.0 {
        format!("Retomar {}", format_time(args.saved_pos))
    } else if args.vinheta_count > 0 {
        format!("{} + DJ", args.subtitle)
    } else {
        args.subtitle.to_string()
    };
    let sub_px = 13.5f32;
    let sub = ellipsize(&f.regular, sub_px, &sub_raw, (TILE_DIM as f32) - 24.0);
    c.draw_text(
        &f.regular,
        sub_px,
        12.0,
        220.0,
        &sub,
        Rgba(175, 175, 185, 255),
    );

    c.apply_rounded_mask(10.0);
    c.data
}

/// One of the 4 car-radio buttons shown in the F3 hero ("RÁDIO DO CARRO").
pub struct HeroSlot<'a> {
    pub cover: Option<&'a RgbaImage>,
    pub accent_hex: &'a str,
    pub filled: bool,
    pub is_playing: bool,
}

pub struct HeaderRenderArgs<'a> {
    pub mod_enabled: bool,
    pub car_only: bool,
    pub mission_original_sound: bool,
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
}

const HERO_PAD: f32 = 24.0;
const HERO_TOP: f32 = 30.0;
const HERO_COVER: f32 = 236.0;
const HERO_RIGHT_W: f32 = 330.0;
const HERO_PINK: Rgba = Rgba(255, 42, 109, 255);
const HERO_MUTED: Rgba = Rgba(150, 156, 170, 255);
const HERO_WHITE: Rgba = Rgba(244, 245, 248, 255);

fn keycap_width(label: &str, px: f32) -> f32 {
    (measure_text_width(&fonts().mono, px, label, 0.2) + 11.0).ceil()
}

/// F3 hero (layout B2): big cover + what is playing + the 4 car buttons on the left,
/// one big power button and three two-choice questions on the right. Every control shows
/// the key that changes it, so the panel works without a mouse.
pub fn render_header(args: &HeaderRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let accent = parse_hex_rgba(args.active_accent_hex);
    let mut c = Canvas::with_ss(HEADER_W, HEADER_H, ui_ss());

    // Big cover
    let cx = HERO_PAD;
    if let Some(img) = args.active_cover {
        c.blit_image_rounded(img, cx, HERO_TOP, HERO_COVER, HERO_COVER, 14.0);
        c.stroke_rounded_rect(cx, HERO_TOP, HERO_COVER, HERO_COVER, 14.0, 1.0, Rgba(255, 255, 255, 30));
    } else {
        c.draw_minimal_emblem(cx, HERO_TOP, HERO_COVER, accent, 14.0);
    }

    // Middle column: what is playing
    let rx = (HEADER_W as f32) - HERO_PAD - HERO_RIGHT_W;
    let mx = cx + HERO_COVER + 26.0;
    let mw = rx - 30.0 - mx;
    let (status, status_col) = if !args.mod_enabled {
        ("VICEWAVES DESLIGADO", HERO_MUTED)
    } else if args.active_name.is_none() {
        ("NADA TOCANDO", HERO_MUTED)
    } else if args.auto_paused {
        ("FORA DO CARRO", HERO_MUTED)
    } else if args.paused {
        ("PAUSADO", Rgba(251, 191, 36, 255))
    } else if args.is_vinheta {
        ("DJ FALANDO", HERO_PINK)
    } else {
        ("TOCANDO AGORA", HERO_PINK)
    };
    c.draw_text_tracked(&f.semibold, 12.0, mx, HERO_TOP + 14.0, status, status_col, 1.2);

    if let Some(name) = args.active_name {
        let n = ellipsize(&f.display, 34.0, name, mw);
        c.draw_text_tracked(&f.display, 34.0, mx, HERO_TOP + 50.0, &n, Rgba(255, 255, 255, 255), 0.6);
        let t = ellipsize(&f.semibold, 18.0, args.track_title, mw);
        c.draw_text(&f.semibold, 18.0, mx, HERO_TOP + 80.0, &t, HERO_WHITE);
        if !args.track_artist.is_empty() {
            let a = ellipsize(&f.regular, 15.0, args.track_artist, mw);
            c.draw_text(&f.regular, 15.0, mx, HERO_TOP + 103.0, &a, HERO_MUTED);
        }
    } else {
        c.draw_text(&f.semibold, 20.0, mx, HERO_TOP + 52.0, "Escolha uma rádio", HERO_WHITE);
        let hint = ellipsize(&f.regular, 14.0, "Use as setas e aperte Enter (no controle: botão A)", mw);
        c.draw_text(&f.regular, 14.0, mx, HERO_TOP + 76.0, &hint, HERO_MUTED);
    }

    // Car radio buttons
    let sy = HERO_TOP + 140.0;
    c.draw_text_tracked(&f.semibold, 11.5, mx, sy, "RÁDIO DO CARRO", HERO_MUTED, 1.0);
    // Modo da roda (tecla Q): os quatro modos sempre a vista, o ativo aceso, para a troca nao confundir.
    let wheel_on = match args.wheel_mode {
        "todas" => 1,
        "original" => 2,
        "mundo" => 3,
        _ => 0,
    };
    let label_w = measure_text_width(&f.semibold, 11.5, "RÁDIO DO CARRO", 1.0);
    let qkw = keycap_width("Q", 10.5);
    let mut chip_x = mx + label_w + 10.0;
    c.draw_keycap(chip_x, sy - 14.0, 18.0, "Q", 10.5);
    chip_x += qkw + 5.0;
    for (j, opt) in ["4 rádios", "Todas", "Originais", "Ao Vivo"].iter().enumerate() {
        let tw = measure_text_width(&f.semibold, 10.5, opt, 0.0);
        let cw = tw + 10.0;
        if chip_x + cw > mx + mw + 4.0 {
            break;
        }
        let on = j == wheel_on;
        let on_bg = if j == 3 { Rgba(220, 38, 38, 255) } else { HERO_PINK };
        if on {
            c.fill_rounded_rect(chip_x, sy - 14.0, cw, 18.0, 9.0, on_bg);
        } else {
            c.fill_rounded_rect(chip_x, sy - 14.0, cw, 18.0, 9.0, Rgba(29, 32, 40, 255));
            c.stroke_rounded_rect(chip_x, sy - 14.0, cw, 18.0, 9.0, 1.0, Rgba(255, 255, 255, 22));
        }
        c.draw_text(
            &f.semibold,
            10.5,
            chip_x + 5.0,
            centered_baseline_y(sy - 14.0, 18.0, 10.5),
            opt,
            if on { Rgba(255, 255, 255, 255) } else { Rgba(154, 160, 173, 255) },
        );
        chip_x += cw + 4.0;
    }
    let hint_txt = match wheel_on {
        1 => "roda do carro com todas as rádios do mod",
        2 => "roda do carro com as rádios originais do jogo",
        3 => "roda do carro com as melhores rádios ao vivo do mundo",
        _ => "aperte 1 a 4 para guardar a rádio escolhida",
    };
    let hint = ellipsize(&f.regular, 12.0, hint_txt, mw);
    c.draw_text(&f.regular, 12.0, mx, sy + 17.0, &hint, Rgba(120, 125, 138, 255));
    let box_s = 54.0f32;
    let box_gap = 14.0f32;
    let by = sy + 28.0;
    for (i, slot) in args.slots.iter().take(4).enumerate() {
        let bx = mx + (i as f32) * (box_s + box_gap);
        if slot.filled {
            if let Some(img) = slot.cover {
                c.blit_image_rounded(img, bx, by, box_s, box_s, 9.0);
            } else {
                c.draw_minimal_emblem(bx, by, box_s, parse_hex_rgba(slot.accent_hex), 9.0);
            }
        } else {
            c.fill_rounded_rect(bx, by, box_s, box_s, 9.0, Rgba(255, 255, 255, 8));
            c.stroke_rounded_rect(bx, by, box_s, box_s, 9.0, 1.5, Rgba(255, 255, 255, 50));
            let pw = measure_text_width(&f.regular, 24.0, "+", 0.0);
            c.draw_text(
                &f.regular,
                24.0,
                bx + (box_s - pw) * 0.5,
                centered_baseline_y(by, box_s, 24.0),
                "+",
                Rgba(120, 125, 138, 255),
            );
        }
        if slot.is_playing {
            c.stroke_rounded_rect(bx - 2.0, by - 2.0, box_s + 4.0, box_s + 4.0, 11.0, 2.2, HERO_PINK);
        }
        let key = format!("{}", i + 1);
        let kw = keycap_width(&key, 11.0);
        c.draw_keycap(bx + (box_s - kw) * 0.5, by + box_s + 6.0, 18.0, &key, 11.0);
    }

    // Right column: power + three questions
    let pwr_h = 46.0f32;
    let (p_bg, p_fg, p_txt, p_sub) = if args.mod_enabled {
        (Rgba(31, 157, 85, 255), Rgba(255, 255, 255, 255), "VICEWAVES LIGADO", "rádios do mod")
    } else {
        (Rgba(43, 47, 57, 255), Rgba(190, 195, 206, 255), "VICEWAVES DESLIGADO", "rádios originais do jogo")
    };
    c.fill_rounded_rect(rx, HERO_TOP, HERO_RIGHT_W, pwr_h, 12.0, p_bg);
    let p_px = 15.0f32;
    let p_tx = rx + 34.0;
    c.fill_circle(rx + 20.0, HERO_TOP + 17.0, 5.0, p_fg);
    c.draw_text_tracked(&f.semibold, p_px, p_tx, HERO_TOP + 22.0, p_txt, p_fg, 0.6);
    c.draw_text(&f.regular, 12.0, p_tx, HERO_TOP + 38.0, p_sub, p_fg.with_alpha(200));
    let lkw = keycap_width("L", 11.0);
    c.draw_keycap(rx + HERO_RIGHT_W - lkw - 12.0, HERO_TOP + 13.0, 20.0, "L", 11.0);

    let questions: [(&str, &str, &str, &str, bool); 3] = [
        ("ONDE TOCAR", "F12", "Só no carro", "Carro e a pé", args.car_only),
        ("BOATE DURANTE MISSÃO", "M", "Som do jogo", "Rádio do mod", args.mission_original_sound),
        ("DJ ENTRE AS MÚSICAS", "D", "Falando", "Calado", args.dj_enabled),
    ];
    let seg_h = 34.0f32;
    for (i, (label, key, a, b, first_on)) in questions.iter().enumerate() {
        let ly = HERO_TOP + pwr_h + 24.0 + (i as f32) * 62.0;
        c.draw_text_tracked(&f.semibold, 11.0, rx, ly, label, HERO_MUTED, 1.0);
        let kw = keycap_width(key, 10.5);
        c.draw_keycap(rx + HERO_RIGHT_W - kw, ly - 13.0, 18.0, key, 10.5);

        let seg_y = ly + 8.0;
        c.fill_rounded_rect(rx, seg_y, HERO_RIGHT_W, seg_h, 9.0, Rgba(29, 32, 40, 255));
        c.stroke_rounded_rect(rx, seg_y, HERO_RIGHT_W, seg_h, 9.0, 1.0, Rgba(255, 255, 255, 22));
        let half = (HERO_RIGHT_W - 9.0) * 0.5;
        let on_idx = if *first_on { 0 } else { 1 };
        for (j, opt) in [a, b].iter().enumerate() {
            let ox = rx + 3.0 + (j as f32) * (half + 3.0);
            let on = j == on_idx;
            if on {
                c.fill_rounded_rect(ox, seg_y + 3.0, half, seg_h - 6.0, 7.0, Rgba(236, 238, 243, 255));
            }
            let tw = measure_text_width(&f.semibold, 13.0, opt, 0.0);
            c.draw_text(
                &f.semibold,
                13.0,
                ox + (half - tw) * 0.5,
                centered_baseline_y(seg_y, seg_h, 13.0),
                opt,
                if on { Rgba(17, 17, 20, 255) } else { Rgba(154, 160, 173, 255) },
            );
        }
    }

    c.data
}

pub struct FooterRenderArgs<'a> {
    pub has_track: bool,
    pub is_live: bool,
    pub elapsed: f64,
    pub duration: f64,
    pub volume: f32,
    pub error: Option<&'a str>,
}

/// F3 footer (layout B2): progress line with times, the volume, and one row of key hints.
pub fn render_footer(args: &FooterRenderArgs<'_>) -> Vec<u8> {
    let f = fonts();
    let mut c = Canvas::with_ss(FOOTER_W, FOOTER_H, ui_ss());

    c.fill_rect(22.0, 0.0, (FOOTER_W - 44) as f32, 1.0, Rgba(255, 255, 255, 24));

    let left = 22.0f32;
    let right = (FOOTER_W as f32) - 22.0;
    let row_y = 12.0f32;
    let row_h = 24.0f32;

    // Volume on the right: [speaker] ----o--- 75%
    let vol_w = 196.0f32;
    let vol_x = right - vol_w;
    let vol = args.volume.clamp(0.0, 1.0);
    let vol_pct = (vol * 100.0).round() as u32;
    c.draw_speaker_icon(vol_x, row_y + 6.0, vol_pct == 0, Rgba(212, 212, 216, 255));
    let vr_x = vol_x + 24.0;
    let vr_w = 116.0f32;
    let vr_y = row_y + (row_h - 3.0) * 0.5;
    c.fill_rounded_rect(vr_x, vr_y, vr_w, 3.0, 1.5, Rgba(255, 255, 255, 42));
    if vol > 0.01 {
        c.fill_rounded_rect(vr_x, vr_y, (vr_w * vol).max(3.0), 3.0, 1.5, Rgba(244, 244, 245, 235));
    }
    c.fill_circle(vr_x + vr_w * vol, vr_y + 1.5, 5.0, Rgba(255, 255, 255, 255));
    let pct = format!("{vol_pct}%");
    let pct_w = measure_text_width(&f.mono, 12.0, &pct, 0.0);
    c.draw_text(
        &f.mono,
        12.0,
        right - pct_w,
        centered_baseline_y(row_y, row_h, 12.0),
        &pct,
        Rgba(212, 212, 216, 255),
    );

    // Progress line, or the error when nothing can play
    let prog_right = vol_x - 28.0;
    let base = centered_baseline_y(row_y, row_h, 12.0);
    match args.error.filter(|_| !args.has_track) {
        Some(err) => {
            let e = ellipsize(&f.regular, 13.0, err, prog_right - left);
            c.draw_text(&f.regular, 13.0, left, base, &e, Rgba(248, 113, 113, 255));
        }
        None if args.is_live && args.has_track => {
            let live_txt = "AO VIVO";
            c.fill_circle(left + 4.5, row_y + row_h * 0.5, 4.0, Rgba(239, 68, 68, 255));
            c.draw_text_tracked(&f.semibold, 12.0, left + 14.0, base, live_txt, Rgba(252, 165, 165, 255), 0.6);
            let live_w = 14.0 + measure_text_width(&f.semibold, 12.0, live_txt, 0.6);
            let rail_x = left + live_w + 14.0;
            let rail_w = (prog_right - rail_x).max(10.0);
            let rail_y = row_y + (row_h - 4.0) * 0.5;
            c.fill_rounded_rect(rail_x, rail_y, rail_w, 4.0, 2.0, Rgba(239, 68, 68, 220));
        }
        None => {
            let (el, du) = if args.has_track {
                (format_time(args.elapsed), format_time(args.duration))
            } else {
                ("--:--".to_string(), "--:--".to_string())
            };
            let el_w = measure_text_width(&f.mono, 12.0, &el, 0.0);
            let du_w = measure_text_width(&f.mono, 12.0, &du, 0.0);
            c.draw_text(&f.mono, 12.0, left, base, &el, Rgba(161, 161, 170, 255));
            c.draw_text(&f.mono, 12.0, prog_right - du_w, base, &du, Rgba(161, 161, 170, 255));
            let rail_x = left + el_w + 12.0;
            let rail_w = (prog_right - du_w - 12.0 - rail_x).max(10.0);
            let rail_y = row_y + (row_h - 4.0) * 0.5;
            c.fill_rounded_rect(rail_x, rail_y, rail_w, 4.0, 2.0, Rgba(255, 255, 255, 36));
            let frac = if args.has_track && args.duration > 0.0 {
                (args.elapsed / args.duration).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            if frac > 0.0 {
                c.fill_rounded_rect(rail_x, rail_y, (rail_w * frac).max(4.0), 4.0, 2.0, Rgba(255, 42, 109, 255));
            }
        }
    }

    // Key hints, grouped; least important ones drop first when the row is too long.
    let key_y = 52.0f32;
    let key_h = 22.0f32;
    let key_px = 12.0f32;
    let lbl_px = 13.0f32;
    let lbl_y = centered_baseline_y(key_y, key_h, lbl_px);
    let groups = footer_hint_groups(args.has_track);
    let placed = fit_footer_hints(&groups, right - left, |key, desc| {
        (measure_text_width(&f.mono, key_px, key, 0.2) + 11.0).ceil()
            + 5.0
            + measure_text_width(&f.regular, lbl_px, desc, 0.0)
    });

    let mut hx = left;
    let mut first_group = true;
    for group in &placed {
        if group.is_empty() {
            continue;
        }
        if !first_group {
            c.fill_rect(hx - 2.0, key_y + 4.0, 1.0, key_h - 8.0, Rgba(255, 255, 255, 30));
            hx += FOOTER_GROUP_GAP - 4.0;
        }
        first_group = false;
        for (key, desc) in group {
            let kw = c.draw_keycap(hx, key_y, key_h, key, key_px);
            hx += kw + 5.0;
            let dw = c.draw_text(&f.regular, lbl_px, hx, lbl_y, desc, Rgba(176, 176, 186, 255));
            hx += dw + FOOTER_HINT_GAP;
        }
    }

    c.data
}

const FOOTER_HINT_GAP: f32 = 13.0;
const FOOTER_GROUP_GAP: f32 = 18.0;

/// `(key, label, priority)` — lower priority number = more important (kept first).
type FooterHint = (&'static str, &'static str, u8);

fn footer_hint_groups(has_track: bool) -> Vec<Vec<FooterHint>> {
    let station = vec![("Setas", "Escolher rádio", 0), ("Enter", "Tocar", 0), ("1-4", "Guardar no carro", 2)];
    let mut player = vec![("F2", "Pausar", 1), ("-/+", "Volume", 2), ("Del", "Parar", 3)];
    if has_track {
        player.insert(1, ("PgUp/Dn", "Música", 1));
        player.push(("Home/End", "±15s", 5));
    }
    let world = vec![("B", "Balada", 5), ("C", "Caixinha", 5)];
    let system = vec![("F3", "Fechar", 0), ("Ctrl+F3", "Liga/desliga mod", 4), ("F11", "Atualizar", 6)];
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
    let mut c = Canvas::with_ss(TOAST_W, TOAST_H, ui_ss());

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
    let mut c = Canvas::new(MODAL_W, MODAL_H);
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
            let kw = (measure_text_width(&f.mono, 10.5, "Enter", 0.2) + 11.0).ceil();
            let lbl = "Substituir";
            let ltw = measure_text_width(&f.semibold, 11.5, lbl, 0.2);
            let k_x = rx_right - kw;
            let k_y = ry + (row_h - 20.0) * 0.5;
            c.draw_keycap(k_x, k_y, 20.0, "Enter", 10.5);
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
        ("Enter", "Substituir"),
        ("1-4", "Direto"),
        ("Esc", "Cancelar"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_hints_drop_least_important_instead_of_overlapping() {
        let groups = footer_hint_groups(true);
        let measure = |k: &str, d: &str| (k.chars().count() + d.chars().count()) as f32 * 8.0;
        // Plenty of room: everything is kept.
        let all = fit_footer_hints(&groups, 10_000.0, measure);
        assert_eq!(all.iter().map(|g| g.len()).sum::<usize>(), 13);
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
        assert_eq!(tile.len(), TILE_BYTES);
        assert!(tile.iter().any(|&b| b > 0));

        let hero_slots = vec![
            HeroSlot { cover: None, accent_hex: "#94a3b8", filled: true, is_playing: true },
            HeroSlot { cover: None, accent_hex: "#c27832", filled: true, is_playing: false },
            HeroSlot { cover: None, accent_hex: "#71717a", filled: false, is_playing: false },
            HeroSlot { cover: None, accent_hex: "#71717a", filled: false, is_playing: false },
        ];
        let header = render_header(&HeaderRenderArgs {
            mod_enabled: true,
            car_only: true,
            mission_original_sound: false,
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
        });
        assert_eq!(header.len(), header_bytes());
        assert!(header.iter().any(|&b| b > 0));

        let footer = render_footer(&FooterRenderArgs {
            has_track: true,
            is_live: false,
            elapsed: 84.0,
            duration: 221.0,
            volume: 0.75,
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
        assert_eq!(modal.len(), MODAL_BYTES);
        assert!(modal.iter().any(|&b| b > 0));

        if let Ok(dir) = std::env::var("VICEWAVES_PREVIEW_DIR") {
            let p = std::path::PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&p);
            if let Some(img) = RgbaImage::from_raw(header_dims().0, header_dims().1, header) {
                let _ = img.save(p.join("preview_header.png"));
            }
            if let Some(img) = RgbaImage::from_raw(TILE_DIM, TILE_DIM, tile) {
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
                if let Some(img) = RgbaImage::from_raw(TILE_DIM, TILE_DIM, card) {
                    let _ = img.save(p.join(format!("preview_card_{idx}.png")));
                }
            }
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
            if let Some(img) = RgbaImage::from_raw(TILE_DIM, TILE_DIM, f3_card) {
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
            if let Some(img) = RgbaImage::from_raw(TILE_DIM, TILE_DIM, f3_card_no_slot) {
                let _ = img.save(p.join("preview_f3_synth.png"));
            }
        }
    }
}
