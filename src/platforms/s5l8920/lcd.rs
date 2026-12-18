//! Port of `plat-s5l8920/lcd.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{ColorSpace, Framebuffer, Window};

pub static mut CURRENT_WINDOW: *mut Window = core::ptr::null_mut();
pub static mut NEXT_FRAMEBUFFER: u32 = 0;

fn calculate_stride_len(color_space: ColorSpace, _extra: i32, width: i32) -> i32 {
    let nibbles_per_pixel = match color_space {
        ColorSpace::RGB565 => 4,
        ColorSpace::RGB888 => 8,
    };
    let dd_per_line = (nibbles_per_pixel * width) / (4 * 2);
    if dd_per_line & 0x3 != 0 {
        4 - (dd_per_line & 0x3)
    } else if (nibbles_per_pixel * width) & 0x7 != 0 {
        4
    } else {
        0
    }
}

pub fn framebuffer_fill(framebuffer: *mut Framebuffer, x: i32, y: i32, mut width: i32, height: i32, fill: i32) {
    unsafe {
        let fb = &mut *framebuffer;
        if x >= fb.width as i32 || y >= fb.height as i32 { return; }
        if x + width > fb.width as i32 { width = fb.width as i32 - x; }
        let max_line = if y + height > fb.height as i32 { fb.height as i32 } else { y + height };
        for line in y..max_line {
            if let Some(h) = fb.hline { h(fb, x, line, width, fill); }
        }
    }
}

pub fn lcd_fill(color: u32) {
    unsafe {
        if !CURRENT_WINDOW.is_null() {
            let win = &mut *CURRENT_WINDOW;
            framebuffer_fill(
                &mut win.framebuffer as *mut Framebuffer,
                0, 0, win.framebuffer.width as i32, win.framebuffer.height as i32, color as i32,
            );
        }
    }
}

fn hline_rgb888(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = (fill as u32) & 0x00FF_FFFF;
    unsafe {
        let line = framebuffer.buffer.add((line_no as u32 * framebuffer.line_width) as usize);
        for i in start..start + length { core::ptr::write_volatile(line.add(i as usize), fill); }
    }
}

fn vline_rgb888(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = (fill as u32) & 0x00FF_FFFF;
    unsafe {
        let line = framebuffer.buffer.add(line_no as usize);
        for i in start..start + length {
            core::ptr::write_volatile(line.add((i as u32 * framebuffer.line_width) as usize), fill);
        }
    }
}

fn hline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11
        | (((fill >> 8) & 0xFF) >> 2) << 5
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add((line_no as u32 * framebuffer.line_width) as usize);
        for i in start..start + length { core::ptr::write_volatile(line.add(i as usize), fill565); }
    }
}

fn vline_rgb565(framebuffer: &mut Framebuffer, start: i32, line_no: i32, length: i32, fill: i32) {
    let fill = fill as u32;
    let fill565 = ((((fill >> 16) & 0xFF) >> 3) << 11
        | (((fill >> 8) & 0xFF) >> 2) << 5
        | ((fill & 0xFF) >> 3)) as u16;
    unsafe {
        let line = (framebuffer.buffer as *mut u16).add(line_no as usize);
        for i in start..start + length {
            core::ptr::write_volatile(line.add((i as u32 * framebuffer.line_width) as usize), fill565);
        }
    }
}

pub fn lcd_window_address(window: i32, framebuffer: u32) {
    let base = match window {
        1 => LCD + 0x58,
        2 => LCD + 0x70,
        3 => LCD + 0x88,
        4 => LCD + 0xA0,
        5 => LCD + 0xB8,
        _ => return,
    };
    unsafe { write_reg(base, 8, framebuffer); }
}

fn create_framebuffer(framebuffer: &mut Framebuffer, framebuffer_addr: u32, width: i32, height: i32, line_width: i32, color_space: ColorSpace) {
    framebuffer.buffer = framebuffer_addr as *mut u32;
    framebuffer.width = width as u32;
    framebuffer.height = height as u32;
    framebuffer.line_width = line_width as u32;
    framebuffer.color_space = color_space;
    if color_space == ColorSpace::RGB888 {
        framebuffer.hline = Some(hline_rgb888);
        framebuffer.vline = Some(vline_rgb888);
    } else {
        framebuffer.hline = Some(hline_rgb565);
        framebuffer.vline = Some(vline_rgb565);
    }
}

pub fn framebuffer_hook() {
    let new_window = unsafe { crate::alloc::alloc::alloc(core::alloc::Layout::new::<Window>()) as *mut Window };
    if new_window.is_null() { return; }
    unsafe {
        *new_window = Window::default();
        (*new_window).created = 0;
        (*new_window).width = 320;
        (*new_window).height = 480;
        (*new_window).line_bytes = (320 + calculate_stride_len(ColorSpace::RGB888, 0, 320)) as u32 * 4;
        let line_width = ((*new_window).line_bytes / 4) as i32;
        let fb_addr = if cfg!(target_arch = "arm") { 0x4FD0_0000 } else { 0 };
        create_framebuffer(&mut (*new_window).framebuffer, fb_addr, 320, 480, line_width, ColorSpace::RGB888);
        #[cfg(not(target_arch = "arm"))]
        {
            let pixels = vec![0u32; 320 * 480];
            (*new_window).framebuffer.buffer = Box::leak(pixels.into_boxed_slice()).as_mut_ptr();
        }
        (*new_window).created = 1;
        CURRENT_WINDOW = new_window;
        crate::platforms::set_current_framebuffer((*new_window).framebuffer.buffer);
    }
    crate::framebuffer::framebuffer_setup();
    let _ = read_reg;
}

pub fn framebuffer_show_number(number: u32) {
    unsafe {
        if CURRENT_WINDOW.is_null() { return; }
        let fb = &mut (*CURRENT_WINDOW).framebuffer as *mut Framebuffer;
        for shift in (0..32).rev() {
            let (x, y) = if shift < 16 { (320, 15 - shift) } else { (0, 31 - shift) };
            let y = y * 60;
            if (number >> shift) & 1 == 1 {
                framebuffer_fill(fb, x, y, 320, 59, 0xFF14_93);
            } else {
                framebuffer_fill(fb, x, y, 320, 59, 0x90EE_90);
            }
            framebuffer_fill(fb, x, y + 59, 320, 2, 0);
        }
        framebuffer_fill(fb, 320, 0, 1, 960, 0);
    }
}
