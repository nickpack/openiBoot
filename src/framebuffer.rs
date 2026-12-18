//! Framebuffer text/image rendering (port of `framebuffer.c`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::commands::{OpibCommand};
use crate::error::*;
use crate::fonts::{FONT_DATA, FONT_HEIGHT, FONT_WIDTH};
use crate::util;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use crate::alloc::sync::{Mutex, OnceLock};

pub const COLOR_WHITE: u32 = 0x00ff_ffff;
pub const COLOR_BLACK: u32 = 0x0000_0000;

pub static FRAMEBUFFER_HAS_INIT: AtomicBool = AtomicBool::new(false);
static DISPLAY_TEXT: AtomicBool = AtomicBool::new(false);
static FB_WIDTH: AtomicU32 = AtomicU32::new(0);
static FB_HEIGHT: AtomicU32 = AtomicU32::new(0);
static T_WIDTH: AtomicI32 = AtomicI32::new(0);
static T_HEIGHT: AtomicI32 = AtomicI32::new(0);
static CUR_X: AtomicI32 = AtomicI32::new(0);
static CUR_Y: AtomicI32 = AtomicI32::new(0);
static FG: AtomicU32 = AtomicU32::new(COLOR_WHITE);
static BG: AtomicU32 = AtomicU32::new(COLOR_BLACK);
static COLOR_SPACE_888: AtomicBool = AtomicBool::new(true);

/// Host-side shadow framebuffer used when no LCD hardware is present.
struct ShadowFb {
    pixels: Vec<u32>,
}

static SHADOW: OnceLock<Mutex<ShadowFb>> = OnceLock::new();

fn shadow() -> &'static Mutex<ShadowFb> {
    SHADOW.get_or_init(|| Mutex::new(ShadowFb { pixels: Vec::new() }))
}

#[inline]
pub fn get_char_pixel(ch: i32, x: i32, y: i32) -> i32 {
    let fw = FONT_WIDTH as i32;
    let fh = FONT_HEIGHT as i32;
    if ch < 0 || x < 0 || x >= fw || y < 0 || y >= fh {
        return 0;
    }
    let bit_index = (fw * fh) * ch + fw * y + x;
    let byte_idx = (bit_index / 8) as usize;
    if byte_idx >= FONT_DATA.len() {
        return 0;
    }
    ((FONT_DATA[byte_idx] >> (bit_index % 8)) & 1) as i32
}

fn put_pixel(x: u32, y: u32, color: u32) {
    let w = FB_WIDTH.load(Ordering::Relaxed);
    let h = FB_HEIGHT.load(Ordering::Relaxed);
    if x >= w || y >= h {
        return;
    }
    if COLOR_SPACE_888.load(Ordering::Relaxed) {
        let mut s = shadow().lock().unwrap();
        let idx = (y * w + x) as usize;
        if idx < s.pixels.len() {
            // The C framebuffer stores the 0x00RRGGBB value verbatim.
            s.pixels[idx] = color;
        }
    } else {
        // 565 conversion is only used on hardware; shadow keeps 888.
        let mut s = shadow().lock().unwrap();
        let idx = (y * w + x) as usize;
        if idx < s.pixels.len() {
            s.pixels[idx] = bgr16(color) as u32;
        }
    }
}

pub fn bgr16(x: u32) -> u16 {
    (((((x >> 16) & 0xff) >> 3) << 11)
        | ((((x >> 8) & 0xff) >> 2) << 5)
        | ((x & 0xff) >> 3)) as u16
}

pub fn bgr32(x: u32) -> u32 {
    (((x >> 11) & 0x1f) << 3) << 16
        | (((x >> 5) & 0x3f) << 2) << 8
        | ((x & 0x1f) << 3)
}

pub fn rgb16(x: u32) -> u32 {
    (((x & 0xff) >> 3) << 11)
        | (((x >> 8) & 0xff) >> 2) << 5
        | ((x >> 16) & 0xff) >> 3
}

pub fn rgba2bgr(x: u32) -> u32 {
    ((x >> 16) & 0xff) | (((x >> 8) & 0xff) << 8) | ((x & 0xff) << 16)
}

fn prev_printf_slot() -> &'static Mutex<Option<util::PrintfHandler>> {
    static PREV: OnceLock<Mutex<Option<util::PrintfHandler>>> = OnceLock::new();
    PREV.get_or_init(|| Mutex::new(None))
}

/// Refresh host-side shadow dimensions (used by tests and host LCD setup).
pub fn framebuffer_resize_shadow(width: u32, height: u32) {
    FB_WIDTH.store(width, Ordering::Relaxed);
    FB_HEIGHT.store(height, Ordering::Relaxed);
    T_WIDTH.store((width / FONT_WIDTH as u32) as i32, Ordering::Relaxed);
    T_HEIGHT.store((height / FONT_HEIGHT as u32) as i32, Ordering::Relaxed);
    let mut s = shadow().lock().unwrap();
    s.pixels = vec![0u32; (width * height) as usize];
}

fn platform_fb_dims() -> Option<(u32, u32)> {
    crate::platforms::framebuffer_dimensions()
}

pub fn framebuffer_setup() -> i32 {
    let (w, h) = platform_fb_dims().unwrap_or((320, 480));
    FB_WIDTH.store(w, Ordering::Relaxed);
    FB_HEIGHT.store(h, Ordering::Relaxed);
    T_WIDTH.store((w / FONT_WIDTH as u32) as i32, Ordering::Relaxed);
    T_HEIGHT.store((h / FONT_HEIGHT as u32) as i32, Ordering::Relaxed);
    {
        let mut s = shadow().lock().unwrap();
        s.pixels = vec![0u32; (w * h) as usize];
    }
    FG.store(COLOR_WHITE, Ordering::Relaxed);
    BG.store(COLOR_BLACK, Ordering::Relaxed);
    framebuffer_clear();
    FRAMEBUFFER_HAS_INIT.store(true, Ordering::Relaxed);
    let prev = util::add_printf_handler(Some(framebuffer_printf_handler));
    *prev_printf_slot().lock().unwrap() = prev;
    0
}

pub fn framebuffer_printf_handler(text: &str) {
    if FRAMEBUFFER_HAS_INIT.load(Ordering::Relaxed) {
        framebuffer_print(text);
    }
    let prev = *prev_printf_slot().lock().unwrap();
    if let Some(prev) = prev {
        prev(text);
    }
}

pub fn framebuffer_setcolors(fore: u32, back: u32) {
    FG.store(fore, Ordering::Relaxed);
    BG.store(back, Ordering::Relaxed);
}

pub fn framebuffer_setdisplaytext(onoff: i32) {
    DISPLAY_TEXT.store(onoff != 0, Ordering::Relaxed);
}

pub fn framebuffer_clear() {
    crate::platforms::lcd_fill(BG.load(Ordering::Relaxed));
    let w = FB_WIDTH.load(Ordering::Relaxed);
    let h = FB_HEIGHT.load(Ordering::Relaxed);
    let mut s = shadow().lock().unwrap();
    let bg = BG.load(Ordering::Relaxed);
    for p in s.pixels.iter_mut() {
        *p = bg;
    }
    let _ = (w, h);
    CUR_X.store(0, Ordering::Relaxed);
    CUR_Y.store(0, Ordering::Relaxed);
}

pub fn framebuffer_width() -> i32 {
    FB_WIDTH.load(Ordering::Relaxed) as i32
}
pub fn framebuffer_height() -> i32 {
    FB_HEIGHT.load(Ordering::Relaxed) as i32
}
pub fn framebuffer_x() -> i32 {
    CUR_X.load(Ordering::Relaxed)
}
pub fn framebuffer_y() -> i32 {
    CUR_Y.load(Ordering::Relaxed)
}
pub fn framebuffer_setloc(x: i32, y: i32) {
    CUR_X.store(x, Ordering::Relaxed);
    CUR_Y.store(y, Ordering::Relaxed);
}

fn scroll_up() {
    let w = FB_WIDTH.load(Ordering::Relaxed) as usize;
    let _h = FB_HEIGHT.load(Ordering::Relaxed) as usize;
    let fh = FONT_HEIGHT as usize;
    {
        let mut s = shadow().lock().unwrap();
        if w > 0 && fh > 0 && fh * w <= s.pixels.len() {
            s.pixels.copy_within(fh * w.., 0);
            let bg = BG.load(Ordering::Relaxed);
            let len = s.pixels.len();
            let fill_start = len.saturating_sub(fh * w);
            for p in s.pixels[fill_start..len].iter_mut() {
                *p = bg;
            }
        }
    }
    let y = CUR_Y.load(Ordering::Relaxed);
    if y > 0 {
        CUR_Y.store(y - 1, Ordering::Relaxed);
    }
}

pub fn framebuffer_putc(c: i32) {
    let fw = FONT_WIDTH as i32;
    let fh = FONT_HEIGHT as i32;
    let tw = T_WIDTH.load(Ordering::Relaxed);
    let th = T_HEIGHT.load(Ordering::Relaxed);
    if c == b'\r' as i32 {
        CUR_X.store(0, Ordering::Relaxed);
    } else if c == b'\n' as i32 {
        CUR_X.store(0, Ordering::Relaxed);
        CUR_Y.store(CUR_Y.load(Ordering::Relaxed) + 1, Ordering::Relaxed);
    } else {
        let x = CUR_X.load(Ordering::Relaxed);
        let y = CUR_Y.load(Ordering::Relaxed);
        if x >= 0 && y >= 0 {
            for sy in 0..fh {
                for sx in 0..fw {
                    let color = if get_char_pixel(c, sx, sy) != 0 {
                        FG.load(Ordering::Relaxed)
                    } else {
                        BG.load(Ordering::Relaxed)
                    };
                    put_pixel((sx + fw * x) as u32, (sy + fh * y) as u32, color);
                }
            }
        }
        CUR_X.store(x + 1, Ordering::Relaxed);
    }
    let mut x = CUR_X.load(Ordering::Relaxed);
    let mut y = CUR_Y.load(Ordering::Relaxed);
    if x == tw {
        x = 0;
        y += 1;
        CUR_X.store(x, Ordering::Relaxed);
        CUR_Y.store(y, Ordering::Relaxed);
    }
    if y >= th {
        scroll_up();
    }
}

pub fn framebuffer_print(text: &str) {
    if !DISPLAY_TEXT.load(Ordering::Relaxed) {
        return;
    }
    for &b in text.as_bytes() {
        framebuffer_putc(b as i32);
    }
}

pub fn framebuffer_print_force(text: &str) {
    for &b in text.as_bytes() {
        framebuffer_putc(b as i32);
    }
}

pub fn framebuffer_draw_image(image: &[u32], x: i32, y: i32, width: i32, height: i32) {
    for sy in 0..height {
        for sx in 0..width {
            let px = *image.get((sy * width + sx) as usize).unwrap_or(&0);
            let color = if COLOR_SPACE_888.load(Ordering::Relaxed) {
                rgba2bgr(px)
            } else {
                rgb16(px)
            };
            if sx + x >= 0 && sy + y >= 0 {
                put_pixel((sx + x) as u32, (sy + y) as u32, color);
            }
        }
    }
}

pub fn framebuffer_draw_image_clip(
    image: &[u32],
    x: i32,
    y: i32,
    width: i32,
    _height: i32,
    dw: i32,
    dh: i32,
) {
    for sy in 0..dh {
        for sx in 0..dw {
            let px = *image.get((sy * width + sx) as usize).unwrap_or(&0);
            let color = rgba2bgr(px);
            if sx + x >= 0 && sy + y >= 0 {
                put_pixel((sx + x) as u32, (sy + y) as u32, color);
            }
        }
    }
}

pub fn framebuffer_capture_image(image: &mut [u32], x: i32, y: i32, width: i32, height: i32) {
    let w = FB_WIDTH.load(Ordering::Relaxed);
    let s = shadow().lock().unwrap();
    for sy in 0..height {
        for sx in 0..width {
            let idx = ((sy + y) as u32 * w + (sx + x) as u32) as usize;
            if let Some(&px) = s.pixels.get(idx) {
                if let Some(dst) = image.get_mut((sy * width + sx) as usize) {
                    *dst = px;
                }
            }
        }
    }
}

pub fn framebuffer_draw_rect(color: u32, x: i32, y: i32, width: i32, height: i32) {
    for i in 0..width {
        put_pixel((x + i).max(0) as u32, y.max(0) as u32, color);
        put_pixel((x + i).max(0) as u32, (y + height).max(0) as u32, color);
    }
    for i in 0..height {
        put_pixel(x.max(0) as u32, (y + i).max(0) as u32, color);
        put_pixel((x + width).max(0) as u32, (y + i).max(0) as u32, color);
    }
}

pub fn framebuffer_fill_rect(color: u32, x: i32, y: i32, width: i32, height: i32) {
    for i in 0..height {
        for j in 0..width {
            put_pixel((x + j).max(0) as u32, (y + i).max(0) as u32, color);
        }
    }
}

pub fn framebuffer_draw_rect_hgradient(
    starting: i32,
    ending: i32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    if height == 0 {
        return;
    }
    let step = (ending - starting) * 1000 / height;
    let mut level = starting * 1000;
    for i in 0..height {
        let color = (level / 1000) as u32;
        let c = (color & 0xff) | ((color & 0xff) << 8) | ((color & 0xff) << 16);
        for j in 0..width {
            put_pixel((x + j).max(0) as u32, (y + i).max(0) as u32, c);
        }
        level += step;
    }
}

pub fn framebuffer_blend_image(
    dst: &mut [u32],
    dst_width: i32,
    dst_height: i32,
    src: &[u32],
    src_width: i32,
    src_height: i32,
    x: i32,
    y: i32,
) {
    for sy in 0..src_height {
        for sx in 0..src_width {
            let dx = sx + x;
            let dy = sy + y;
            if dx < 0 || dy < 0 || dx >= dst_width || dy >= dst_height {
                continue;
            }
            let di = (dy * dst_width + dx) as usize;
            let si = (sy * src_width + sx) as usize;
            if di >= dst.len() || si >= src.len() {
                continue;
            }
            let src_pixel = src[si];
            let dst_pixel = dst[di];
            let alpha = src_pixel >> 24;
            let inv = 0x100u32.wrapping_sub(alpha);
            // Mirrors the channel pairing in the original framebuffer.c.
            let hi = ((((dst_pixel & 0xff) * inv) >> 8)
                + ((((src_pixel >> 16) & 0xff) * (alpha + 1)) >> 8))
                & 0xff;
            let mid = (((((dst_pixel >> 8) & 0xff) * inv) >> 8)
                + ((((src_pixel >> 8) & 0xff) * (alpha + 1)) >> 8))
                & 0xff;
            let lo = (((((dst_pixel >> 16) & 0xff) * inv) >> 8)
                + (((src_pixel & 0xff) * (alpha + 1)) >> 8))
                & 0xff;
            dst[di] = (hi << 16) | (mid << 8) | lo;
        }
    }
}

/// Load an image from memory (port of `framebuffer_load_image` using the pure
/// Rust image decoder in `drivers::png`).
pub fn framebuffer_load_image(data: &[u8]) -> Option<(Vec<u32>, i32, i32)> {
    let img = crate::drivers::png::load_image_from_memory(data)?;
    let width = img.width as i32;
    let height = img.height as i32;
    let mut pixels = Vec::with_capacity(img.width * img.height);
    let comps = img.components.max(1);
    for chunk in img.pixels.chunks(comps) {
        let (r, g, b, a) = match comps {
            1 => {
                let v = chunk.first().copied().unwrap_or(0);
                (v, v, v, 255)
            }
            2 => {
                let v = chunk.first().copied().unwrap_or(0);
                (v, v, v, chunk.get(1).copied().unwrap_or(255))
            }
            3 => (
                chunk.first().copied().unwrap_or(0),
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
                255,
            ),
            _ => (
                chunk.first().copied().unwrap_or(0),
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
                chunk.get(3).copied().unwrap_or(255),
            ),
        };
        // stb_image returns RGBA bytes; as a little-endian uint32 this is
        // R | G<<8 | B<<16 | A<<24. Callers such as RGBA2BGR expect R in the
        // low byte of the 31-bit value.
        pixels.push((r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24));
    }
    Some((pixels, width, height))
}

fn cmd_text(argv: &[String]) -> u32 {
    if argv.len() < 2 {
        util::buffer_printf(&format!("Usage: {} <on|off>\r\n", argv[0]));
        return EINVAL;
    }
    if argv[1] == "on" {
        framebuffer_setdisplaytext(1);
        util::buffer_printf("Text display ON\r\n");
        SUCCESS
    } else if argv[1] == "off" {
        framebuffer_setdisplaytext(0);
        util::buffer_printf("Text display OFF\r\n");
        SUCCESS
    } else {
        util::buffer_printf(&format!("Unrecognized option: {}\r\n", argv[1]));
        EINVAL
    }
}

fn cmd_bgcolor(argv: &[String]) -> u32 {
    if argv.len() < 4 {
        util::buffer_printf(&format!("Usage: {} <red> <green> <blue>\r\n", argv[0]));
        return EINVAL;
    }
    let red = util::parse_number(&argv[1]) as u8;
    let green = util::parse_number(&argv[2]) as u8;
    let blue = util::parse_number(&argv[3]) as u8;
    crate::platforms::lcd_fill(((red as u32) << 16) | ((green as u32) << 8) | blue as u32);
    SUCCESS
}

fn cmd_clear(_argv: &[String]) -> u32 {
    framebuffer_clear();
    SUCCESS
}

pub fn register_commands() {
    crate::commands::register_commands(&[
        OpibCommand {
            name: "text",
            description: "turns text display on or off",
            routine: cmd_text,
        },
        OpibCommand {
            name: "bgcolor",
            description: "fill the framebuffer with a color",
            routine: cmd_bgcolor,
        },
        OpibCommand {
            name: "clear",
            description: "clears the screen",
            routine: cmd_clear,
        },
    ]);
}
