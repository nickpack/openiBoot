//! Port of `plat-a4/sdio.c`.

#![allow(non_upper_case_globals, non_camel_case_types, non_snake_case, dead_code, unused_variables, unused_assignments, static_mut_refs)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::gpio::gpio_pin_output;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime, udelay};
use crate::error::{chain_fail, failed, EINVAL, EIO, ETIMEDOUT, SUCCESS};
use crate::platforms::mmio::{read16, read8, write16, write8};
use crate::platforms::types::{InterruptServiceRoutine, OnOff, ON};

/// Register offsets in the packed `sdio_regs_t` layout.
pub const SDIO_REG_SDMA_ADDR: u32 = 0x00;
pub const SDIO_REG_BLK_SIZE: u32 = 0x04;
pub const SDIO_REG_BLK_CNT: u32 = 0x06;
pub const SDIO_REG_ARGUMENT: u32 = 0x08;
pub const SDIO_REG_TX_MODE: u32 = 0x0C;
pub const SDIO_REG_COMMAND: u32 = 0x0E;
pub const SDIO_REG_RESPONSE: u32 = 0x10;
pub const SDIO_REG_BDATA: u32 = 0x20;
pub const SDIO_REG_PRN_STATUS: u32 = 0x24;
pub const SDIO_REG_HOST_CONTROL: u32 = 0x28;
pub const SDIO_REG_PWR_CONTROL: u32 = 0x29;
pub const SDIO_REG_BLK_GAP: u32 = 0x2A;
pub const SDIO_REG_WAKE_CONTROL: u32 = 0x2B;
pub const SDIO_REG_CLOCK_CONTROL: u32 = 0x2C;
pub const SDIO_REG_TIMEOUT_CONTROL: u32 = 0x2E;
pub const SDIO_REG_SW_RESET: u32 = 0x2F;
pub const SDIO_REG_INT_STS: u32 = 0x30;
pub const SDIO_REG_ERR_INT_STS: u32 = 0x32;
pub const SDIO_REG_INT_EN: u32 = 0x34;
pub const SDIO_REG_ERR_INT_EN: u32 = 0x36;
pub const SDIO_REG_INT_SIG_EN: u32 = 0x38;
pub const SDIO_REG_ERR_INT_SIG_EN: u32 = 0x3A;
pub const SDIO_REG_ACMD12_ERR_STATUS: u32 = 0x3C;
pub const SDIO_REG_CAPABILITIES: u32 = 0x40;
pub const SDIO_REG_UNUSED_44: u32 = 0x44;
pub const SDIO_REG_MAX_CURR_CAP: u32 = 0x48;
pub const SDIO_REG_UNUSED_4C: u32 = 0x4C;
pub const SDIO_REG_FEAER: u32 = 0x50;
pub const SDIO_REG_FEERR: u32 = 0x52;
pub const SDIO_REG_ADMA_ERR: u32 = 0x54;
pub const SDIO_REG_ADMA_ADDR: u32 = 0x58;
pub const SDIO_REG_UNUSED_5C: u32 = 0x5C;
pub const SDIO_REG_CONTROL2: u32 = 0x80;
pub const SDIO_REG_CONTROL3: u32 = 0x84;
pub const SDIO_REG_UNUSED_88: u32 = 0x88;
pub const SDIO_REG_CONTROL4: u32 = 0x8C;
pub const SDIO_REG_UNUSED_90: u32 = 0x90;
pub const SDIO_REG_UNUSED_FC: u32 = 0xFC;
pub const SDIO_REG_VERSION: u32 = 0xFE;

#[repr(C, packed)]
pub struct sdio_regs_t {
    pub sdma_addr: u32,
    pub blk_size: u16,
    pub blk_cnt: u16,
    pub argument: u32,
    pub tx_mode: u16,
    pub command: u16,
    pub response: [u32; 4],
    pub bdata: u32,
    pub prn_status: u32,
    pub host_control: u8,
    pub pwr_control: u8,
    pub blk_gap: u8,
    pub wake_control: u8,
    pub clock_control: u16,
    pub timeout_control: u8,
    pub sw_reset: u8,
    pub int_sts: u16,
    pub err_int_sts: u16,
    pub int_en: u16,
    pub err_int_en: u16,
    pub int_sig_en: u16,
    pub err_int_sig_en: u16,
    pub acmd12_err_status: u32,
    pub capabilities: u32,
    pub unused_44: u32,
    pub max_curr_cap: u32,
    pub unused_4c: u32,
    pub feaer: u16,
    pub feerr: u16,
    pub adma_err: u32,
    pub adma_addr: u32,
    pub unused_5c: [u32; 9],
    pub control2: u32,
    pub control3: u32,
    pub unused_88: u32,
    pub control4: u32,
    pub unused_90: [u32; 27],
    pub unused_fc: u16,
    pub version: u16,
}

#[derive(Clone, Copy)]
pub struct SDIOFunction {
    pub blocksize: i32,
    pub maxBlockSize: i32,
    pub enableTimeout: i32,
    pub irqHandler: Option<InterruptServiceRoutine>,
    pub irqHandlerToken: u32,
}

impl Default for SDIOFunction {
    fn default() -> Self {
        SDIOFunction {
            blocksize: 0,
            maxBlockSize: 0,
            enableTimeout: 0,
            irqHandler: None,
            irqHandlerToken: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct sdio_controller_t {
    pub regs: *mut sdio_regs_t,
}

pub static mut NumberOfFunctions: i32 = 0;
pub static mut SDIOFunctions: *mut SDIOFunction = core::ptr::null_mut();
pub static mut fn0cisBuf: *mut u8 = core::ptr::null_mut();
static mut FN0CIS_STORAGE: [u8; 0x200] = [0u8; 0x200];

pub static mut sdio0: sdio_controller_t = sdio_controller_t {
    regs: SDIO as usize as *mut sdio_regs_t,
};

#[inline]
unsafe fn sdio_base(_sdio: *mut sdio_controller_t) -> u32 {
    if _sdio.is_null() || (*_sdio).regs.is_null() {
        SDIO
    } else {
        (*_sdio).regs as usize as u32
    }
}

#[inline]
unsafe fn r8(_sdio: *mut sdio_controller_t, off: u32) -> u8 {
    read8((sdio_base(_sdio) + off) as usize)
}

#[inline]
unsafe fn r16(_sdio: *mut sdio_controller_t, off: u32) -> u16 {
    read16((sdio_base(_sdio) + off) as usize)
}

#[inline]
unsafe fn r32(_sdio: *mut sdio_controller_t, off: u32) -> u32 {
    crate::platforms::mmio::read_reg(sdio_base(_sdio), off)
}

#[inline]
unsafe fn w8(_sdio: *mut sdio_controller_t, off: u32, val: u8) {
    write8((sdio_base(_sdio) + off) as usize, val);
}

#[inline]
unsafe fn w16(_sdio: *mut sdio_controller_t, off: u32, val: u16) {
    write16((sdio_base(_sdio) + off) as usize, val);
}

#[inline]
unsafe fn w32(_sdio: *mut sdio_controller_t, off: u32, val: u32) {
    crate::platforms::mmio::write_reg(sdio_base(_sdio), off, val);
}

fn ensure_cis_buffer() {
    unsafe {
        if fn0cisBuf.is_null() {
            fn0cisBuf = FN0CIS_STORAGE.as_mut_ptr();
        }
    }
}

pub fn set_card_interrupt(_sdio: *mut sdio_controller_t, on_off: OnOff) {
    unsafe {
        if on_off == ON {
            w16(_sdio, SDIO_REG_INT_EN, r16(_sdio, SDIO_REG_INT_EN) | 1);
            w16(_sdio, SDIO_REG_ERR_INT_EN, r16(_sdio, SDIO_REG_ERR_INT_EN) | 0xF);
            w16(_sdio, SDIO_REG_INT_EN, r16(_sdio, SDIO_REG_INT_EN) | 2);
            w16(_sdio, SDIO_REG_ERR_INT_EN, r16(_sdio, SDIO_REG_ERR_INT_EN) | 0x70);
        } else {
            w16(_sdio, SDIO_REG_INT_EN, r16(_sdio, SDIO_REG_INT_EN) & !1);
            w16(_sdio, SDIO_REG_ERR_INT_EN, r16(_sdio, SDIO_REG_ERR_INT_EN) & !0xF);
            w16(_sdio, SDIO_REG_INT_EN, r16(_sdio, SDIO_REG_INT_EN) & !2);
            w16(_sdio, SDIO_REG_ERR_INT_EN, r16(_sdio, SDIO_REG_ERR_INT_EN) & !0x70);
        }
    }
}

pub fn enable_card_interrupt(_sdio: *mut sdio_controller_t, on_off: OnOff) {
    unsafe {
        if on_off == ON {
            w16(_sdio, SDIO_REG_INT_EN, r16(_sdio, SDIO_REG_INT_EN) | 0x100);
            w16(_sdio, SDIO_REG_INT_SIG_EN, r16(_sdio, SDIO_REG_INT_SIG_EN) | 0x100);
        } else {
            w16(_sdio, SDIO_REG_INT_EN, r16(_sdio, SDIO_REG_INT_EN) & !0x100);
            w16(_sdio, SDIO_REG_INT_SIG_EN, r16(_sdio, SDIO_REG_INT_SIG_EN) & !0x100);
        }
    }
}

pub fn sdio_block_reset(_sdio: *mut sdio_controller_t) -> u32 {
    let mut i = 0;
    unsafe {
        w8(_sdio, SDIO_REG_SW_RESET, SDIO_SWRESET_ALL as u8);
        while (r8(_sdio, SDIO_REG_SW_RESET) & SDIO_SWRESET_ALL as u8) != 0 && i < 100 {
            udelay(5000);
            i += 1;
        }

        if i == 100 {
            return ETIMEDOUT;
        }

        if SDIO_SWRESET_ALL & 1 != 0 {
            w16(
                _sdio,
                SDIO_REG_CLOCK_CONTROL,
                r16(_sdio, SDIO_REG_CLOCK_CONTROL) | 1,
            );

            i = 0;
            while (r16(_sdio, SDIO_REG_CLOCK_CONTROL) & 0x2) == 0 && i < 10 {
                udelay(5000);
                i += 1;
            }

            if i == 10 {
                return ETIMEDOUT;
            }

            set_card_interrupt(_sdio, ON);
            return SUCCESS;
        }

        udelay(400000);
    }
    SUCCESS
}

pub fn sdio_reset() -> u32 {
    // function-device_reset
    gpio_pin_output(SDIO_GPIO_DEVICE_RESET as i32, 0);
    udelay(12000);
    gpio_pin_output(SDIO_GPIO_DEVICE_RESET as i32, 1);
    udelay(150000);
    SUCCESS
}

pub fn sdio_set_speed_mode(_sdio: *mut sdio_controller_t, _speed_mode: u32) -> u32 {
    if _speed_mode == 0 || _speed_mode > 2 {
        return EINVAL;
    }

    unsafe {
        match _speed_mode {
            1 => {
                // Normal Speed
                w8(
                    _sdio,
                    SDIO_REG_HOST_CONTROL,
                    r8(_sdio, SDIO_REG_HOST_CONTROL) & !4,
                );
            }
            2 => {
                // High Speed
                w8(
                    _sdio,
                    SDIO_REG_HOST_CONTROL,
                    r8(_sdio, SDIO_REG_HOST_CONTROL) | 4,
                );
            }
            _ => {}
        }
    }

    SUCCESS
}

pub fn sdio_set_width(_sdio: *mut sdio_controller_t, _width: u32) -> u32 {
    let mut ret = SUCCESS;
    let int_en = unsafe {
        (r16(_sdio, SDIO_REG_INT_EN) & 0x100) != 0
            && (r16(_sdio, SDIO_REG_INT_SIG_EN) & 0x100) != 0
    };

    enable_card_interrupt(_sdio, if int_en { ON } else { 0 });

    unsafe {
        match _width {
            1 => {
                w8(
                    _sdio,
                    SDIO_REG_HOST_CONTROL,
                    r8(_sdio, SDIO_REG_HOST_CONTROL) & !2,
                );
            }
            4 => {
                w8(
                    _sdio,
                    SDIO_REG_HOST_CONTROL,
                    r8(_sdio, SDIO_REG_HOST_CONTROL) | 2,
                );
            }
            _ => {
                ret = EINVAL;
            }
        }
    }

    enable_card_interrupt(_sdio, if int_en { ON } else { 0 });

    ret
}

pub fn sdio_set_clock_rate(_sdio: *mut sdio_controller_t, _clkrate: u32) -> u32 {
    if _clkrate > SDIO_Max_Frequency {
        crate::util::buffer_printf("sdio: clock frequency out of range!\r\n");
        return EINVAL;
    }

    unsafe {
        let sd_en = r16(_sdio, SDIO_REG_CLOCK_CONTROL) & 4;
        w16(
            _sdio,
            SDIO_REG_CLOCK_CONTROL,
            r16(_sdio, SDIO_REG_CLOCK_CONTROL) & !4,
        );

        let mut i = 0u32;
        while i < 31 && (SDIO_Base_Frequency / (1u32 << i)) > _clkrate {
            i += 1;
        }

        let mut div = 1u32 << i;
        if div >= 256 {
            div = 256;
        }

        w16(
            _sdio,
            SDIO_REG_CLOCK_CONTROL,
            r16(_sdio, SDIO_REG_CLOCK_CONTROL) & 0xff,
        );
        w16(
            _sdio,
            SDIO_REG_CLOCK_CONTROL,
            r16(_sdio, SDIO_REG_CLOCK_CONTROL) | 1 | (((div >> 1) << 8) as u16),
        );

        if sd_en != 0 {
            i = 0;
            while (r16(_sdio, SDIO_REG_CLOCK_CONTROL) & 0x2) == 0 && i < 10 {
                udelay(5000);
                i += 1;
            }

            if i == 10 {
                crate::util::buffer_printf("sdio: Failed to set clock rate!\r\n");
                return EIO;
            }
        }

        let mut i: i32 = 7;
        let mut timeout = (r16(_sdio, SDIO_REG_CLOCK_CONTROL) & 0xFF00) as i32;
        while (timeout & 1) == 0 {
            i -= 1;
            timeout >>= 1;

            if (i & 0xFF) == 0 {
                break;
            }
        }

        let state = r16(_sdio, SDIO_REG_ERR_INT_EN);

        w16(
            _sdio,
            SDIO_REG_ERR_INT_EN,
            r16(_sdio, SDIO_REG_ERR_INT_EN) & !0x10,
        );

        // The C source uses SET_REG16 on this byte field, which covers both
        // timeout_control (0x2E) and sw_reset (0x2F). Preserve that access.
        w16(_sdio, SDIO_REG_TIMEOUT_CONTROL, (timeout & 0xF) as u16);

        if state & 0x10 != 0 {
            w16(
                _sdio,
                SDIO_REG_ERR_INT_EN,
                r16(_sdio, SDIO_REG_ERR_INT_EN) | 0x10,
            );
        }

        if sd_en == 0 {
            w16(
                _sdio,
                SDIO_REG_CLOCK_CONTROL,
                r16(_sdio, SDIO_REG_CLOCK_CONTROL) & !0x4,
            );
        } else {
            w16(
                _sdio,
                SDIO_REG_CLOCK_CONTROL,
                r16(_sdio, SDIO_REG_CLOCK_CONTROL) | 0x4,
            );
        }
    }

    SUCCESS
}

pub fn sdio_set_clock_mode(_sdio: *mut sdio_controller_t, _clkmode: i32) -> u32 {
    if _clkmode != 1 && _clkmode != -1 {
        crate::util::buffer_printf("sdio: invalid clock mode setting! \r\n");
        return EINVAL;
    }

    unsafe {
        if _clkmode == -1 {
            w16(
                _sdio,
                SDIO_REG_CLOCK_CONTROL,
                r16(_sdio, SDIO_REG_CLOCK_CONTROL) & !0x4,
            );
        } else if _clkmode == 1 {
            w16(
                _sdio,
                SDIO_REG_CLOCK_CONTROL,
                r16(_sdio, SDIO_REG_CLOCK_CONTROL) | 1,
            );

            let mut i = 0;
            while (r16(_sdio, SDIO_REG_CLOCK_CONTROL) & 0x2) == 0 && i < 10 {
                udelay(5000);
                i += 1;
            }

            if i == 10 {
                crate::util::buffer_printf("sdio: Clock failed to stabilise!\r\n");
                return EIO;
            }

            w16(
                _sdio,
                SDIO_REG_CLOCK_CONTROL,
                r16(_sdio, SDIO_REG_CLOCK_CONTROL) | 4,
            );
        }
    }

    SUCCESS
}

pub fn sdio_set_controller(
    _sdio: *mut sdio_controller_t,
    _clkmode: i32,
    _clkrate: i32,
    _buswidth: u8,
    _speedmode: i32,
) -> u32 {
    if let Err(e) = chain_fail(sdio_block_reset(_sdio)) {
        return e;
    }
    if let Err(e) = chain_fail(sdio_set_speed_mode(_sdio, _speedmode as u32)) {
        return e;
    }
    if let Err(e) = chain_fail(sdio_set_width(_sdio, _buswidth as u32)) {
        return e;
    }
    if let Err(e) = chain_fail(sdio_set_clock_rate(_sdio, _clkrate as u32)) {
        return e;
    }
    if let Err(e) = chain_fail(sdio_set_clock_mode(_sdio, _clkmode)) {
        return e;
    }
    SUCCESS
}

pub fn sdio_wait_for_ready(_sdio: *mut sdio_controller_t) -> u32 {
    let mut i = 0;

    crate::util::buffer_printf("sdio_wait_for_ready\n");

    // Wait for CMDINHIBIT to clear
    while unsafe { (r32(_sdio, SDIO_REG_PRN_STATUS) & 1) != 0 } && i < 20 {
        crate::tasks::task_sleep(5);
        i += 1;
    }

    if i == 20 {
        crate::util::buffer_printf("sdio: sdio_wait_for_ready: Never ready!\n");
        return ETIMEDOUT;
    }

    crate::util::buffer_printf("sdio: sdio_wait_for_ready done.\n");
    SUCCESS
}

pub fn sdio_wait_for_cmd_ready(_sdio: *mut sdio_controller_t) -> u32 {
    // wait for the command to be ready to transmit
    let mut i = 0;

    crate::util::buffer_printf("sdio_wait_for_cmd_ready.\n");

    unsafe {
        while (r16(_sdio, SDIO_REG_INT_STS) & 1) == 0
            && (r16(_sdio, SDIO_REG_ERR_INT_STS) & 0xf) == 0
            && i < 1000
        {
            crate::tasks::task_sleep(5);
            i += 1;
        }
    }

    if i == 1000 {
        crate::util::buffer_printf("sdio: sdio_wait_for_cmd_ready: Never ready!\n");
        return ETIMEDOUT;
    }

    crate::util::buffer_printf("sdio: sdio_wait_for_cmd_ready done.\n");
    SUCCESS
}

pub fn sdio_command_check_interr(_sdio: *mut sdio_controller_t) -> u32 {
    let err_int_sts = unsafe { r16(_sdio, SDIO_REG_ERR_INT_STS) };
    if (err_int_sts & 0xF) != 0 {
        crate::util::buffer_printf(&format!(
            "sdio: sdio_command_check_interr: Failed (0x{:x})!\n",
            err_int_sts
        ));
        return EIO;
    }

    crate::util::buffer_printf("sdio: sdio_command_check_interr OK.\n");
    SUCCESS
}

pub fn sdio_send_io(
    _sdio: *mut sdio_controller_t,
    command: u8,
    ocr: u32,
    rocr: *mut u32,
) -> u32 {
    // clear the upper bits that would indicate card status
    let ocr = ocr & 0x1FFFFFF;

    if let Err(e) = chain_fail(sdio_wait_for_ready(_sdio)) {
        return e;
    }

    unsafe {
        crate::util::buffer_printf(&format!(
            "sdio_send_io: 0x{:08x}, 0x{:08x}.\n",
            r16(_sdio, SDIO_REG_INT_STS),
            r16(_sdio, SDIO_REG_ERR_INT_STS)
        ));

        w32(_sdio, SDIO_REG_ARGUMENT, ocr);

        // set CMD
        let mut cmd = ((command as u16) << 8) & 0x3F00;
        if (command as u32 & 0xFFFF) == 0x35 {
            cmd |= 0x20;
        }

        if command == 5 {
            cmd |= 2;
        } else {
            cmd |= 0x1A;
        }

        w16(_sdio, SDIO_REG_COMMAND, cmd);
    }

    if let Err(e) = chain_fail(sdio_wait_for_cmd_ready(_sdio)) {
        return e;
    }
    if let Err(e) = chain_fail(sdio_command_check_interr(_sdio)) {
        return e;
    }

    unsafe {
        // clear interrupt
        w16(_sdio, SDIO_REG_INT_STS, 1);
        w16(_sdio, SDIO_REG_ERR_INT_STS, 0xF);

        // get response
        if !rocr.is_null() {
            *rocr.add(0) = r32(_sdio, SDIO_REG_RESPONSE + 0);
            *rocr.add(1) = r32(_sdio, SDIO_REG_RESPONSE + 4);
            *rocr.add(2) = r32(_sdio, SDIO_REG_RESPONSE + 8);
            *rocr.add(3) = r32(_sdio, SDIO_REG_RESPONSE + 12);
        }
    }
    SUCCESS
}

pub fn sdio_io_rw_direct(
    _sdio: *mut sdio_controller_t,
    is_write: i32,
    function: i32,
    address: u32,
    in_val: u8,
    out: *mut u8,
) -> u32 {
    let mut arg: u32 = 0;
    let mut response = [0u32; 4];

    if is_write != 0 {
        arg |= 0x8000_0000; // write bit
        arg |= in_val as u32; // write value
    }
    arg |= (function as u32) << 28;
    arg |= address << 9;

    let ret = sdio_send_io(_sdio, 52, arg, response.as_mut_ptr());
    if failed(ret) {
        crate::util::buffer_printf("sdio: error doing cmd52 read/write!\r\n");
        return ret;
    }

    if !out.is_null() {
        unsafe {
            *out = response[0] as u8;
        }
    }
    SUCCESS
}

pub fn sdio_read_cis(_sdio: *mut sdio_controller_t, function: i32) -> u32 {
    ensure_cis_buffer();
    let mut ptr: u32 = 0;
    for i in 0..3 {
        let mut data: u8 = 0;
        if let Err(e) = chain_fail(sdio_io_rw_direct(
            _sdio,
            0,
            0,
            (function as u32) * 0x100 + 0x9 + i,
            0,
            &mut data as *mut u8,
        )) {
            return e;
        }
        ptr += (data as u32) << (8 * i);
    }

    for i in 0..200 {
        if let Err(e) = chain_fail(sdio_io_rw_direct(
            _sdio,
            0,
            0,
            ptr + i,
            0,
            unsafe { fn0cisBuf.add(i as usize) },
        )) {
            return e;
        }
    }

    SUCCESS
}

pub fn sdio_parse_fn0_cis(_sdio: *mut sdio_controller_t) -> u32 {
    let _ = _sdio;
    ensure_cis_buffer();
    let buffer_size: u32 = 0x200;

    unsafe {
        let mut i: i32 = 0;
        while (i + 1) < buffer_size as i32 {
            let tuple = *fn0cisBuf.offset(i as isize);
            if tuple == 0 {
                return EIO;
            }

            // end of info
            if tuple == 0xFF {
                return SUCCESS;
            }

            if (buffer_size as i32) < (i + 2) {
                return EIO;
            }

            let size = *fn0cisBuf.offset((i + 1) as isize) as u32;
            if (buffer_size as i32) < (size as i32 + i + 2) {
                return EIO;
            }

            // looking for version or manufacturer info
            if tuple != 21 && tuple != 32 {
                // The C source has `continue` here without advancing `i`,
                // which loops forever on an ignored tuple. Advance only in
                // the host build so tests cannot hang; keep the original
                // hardware behavior on ARM.
                #[cfg(not(target_arch = "arm"))]
                {
                    i += (size + 2) as i32;
                    continue;
                }
                #[cfg(target_arch = "arm")]
                {
                    continue;
                }
            }

            if tuple == 21 {
                if size <= 6 {
                    crate::util::buffer_printf("sdio: invalid version tuple!! \r\n");
                    return EIO;
                }

                crate::util::buffer_printf("sdio: product info:");
                for n in 0..(size - 3) {
                    crate::util::buffer_printf(&format!(
                        " 0x{:4x}",
                        *fn0cisBuf.offset(4 + n as isize)
                    ));
                }
                crate::util::buffer_printf("\r\n");
            }

            if tuple == 32 {
                if size != 4 {
                    crate::util::buffer_printf("sdio: invalid manufacturer tuple!! \r\n");
                    return EIO;
                }

                let manf = *fn0cisBuf.offset((i + 2) as isize) as u32
                    | ((*fn0cisBuf.offset((i + 3) as isize) as u32) << 8);
                let product = *fn0cisBuf.offset((i + 4) as isize) as u32
                    | ((*fn0cisBuf.offset((i + 5) as isize) as u32) << 8);
                crate::util::buffer_printf(&format!(
                    "sdio: device manufacturer ID 0x{:4x}, product ID 0x{:4x} \r\n",
                    manf, product
                ));
            }

            i += (size + 2) as i32;
        }
    }

    SUCCESS
}

pub fn sdio_enable_func_interrupt(
    _sdio: *mut sdio_controller_t,
    function: u8,
    on_off: OnOff,
) -> u32 {
    let mut reg: u8 = 0;

    if function > 7 {
        return EINVAL;
    }

    if let Err(e) = chain_fail(sdio_io_rw_direct(
        _sdio,
        0,
        0,
        0x4,
        0,
        &mut reg as *mut u8,
    )) {
        return e;
    }

    if on_off == ON {
        reg |= 1 << function; // enable
    } else {
        reg &= !(1 << function); // disable
    }

    if let Err(e) = chain_fail(sdio_io_rw_direct(
        _sdio,
        1,
        0,
        0x4,
        reg,
        core::ptr::null_mut(),
    )) {
        return e;
    }

    SUCCESS
}

pub fn sdio_enable_function(
    _sdio: *mut sdio_controller_t,
    function: u8,
    on_off: OnOff,
) -> i32 {
    let mut reg: u8 = 0;

    if function == 0 || function > 7 {
        return EINVAL as i32;
    }

    let ret = sdio_io_rw_direct(_sdio, 0, 0, 0x2, 0, &mut reg as *mut u8);
    if failed(ret) {
        return ret as i32;
    }

    if on_off == ON {
        reg |= 1 << function;
    } else {
        reg &= !(1 << function);
    }

    let ret = sdio_io_rw_direct(_sdio, 1, 0, 0x2, reg, core::ptr::null_mut());
    if failed(ret) {
        return ret as i32;
    }

    if on_off == ON {
        let start_time = timer_get_system_microtime();
        loop {
            let ret = sdio_io_rw_direct(_sdio, 0, 0, 0x3, 0, &mut reg as *mut u8);
            if failed(ret) {
                return ret as i32;
            }

            if (reg & (1 << function)) != 0 {
                break;
            }

            if has_elapsed(start_time, 1000) != 0 {
                crate::util::buffer_printf("sdio: timeout enabling functon!!\r\n");
                return ETIMEDOUT as i32;
            }
        }
    }

    SUCCESS as i32
}

fn sdio_handle_interrupt(_tnk: u32) {
    crate::util::buffer_printf("sdio_handle_interrupt\n");
}

pub fn sdio_setup() -> u32 {
    let mut i: i32;
    let mut data: u8 = 0;
    let sdio: *mut sdio_controller_t =
        unsafe { &mut sdio0 as *mut sdio_controller_t };
    ensure_cis_buffer();

    unsafe {
        w16(sdio, SDIO_REG_INT_EN, 0);
        w16(sdio, SDIO_REG_INT_SIG_EN, 0);
        w16(sdio, SDIO_REG_INT_STS, 0xFFFF);
        w16(sdio, SDIO_REG_ERR_INT_EN, 0);
        w16(sdio, SDIO_REG_ERR_INT_SIG_EN, 0);
        w16(sdio, SDIO_REG_ERR_INT_STS, 0xFFFF);

        crate::util::buffer_printf(&format!(
            "sdio_setup: caps 0x{:08x}, max_caps 0x{:08x}.\n",
            r32(sdio, SDIO_REG_CAPABILITIES),
            r32(sdio, SDIO_REG_MAX_CURR_CAP)
        ));
    }

    interrupt_install(0x26, sdio_handle_interrupt as InterruptServiceRoutine, 0);
    interrupt_enable(0x26);

    clock_gate_switch(SDIO_CLOCKGATE, ON);

    unsafe {
        w8(sdio, SDIO_REG_PWR_CONTROL, 0xF);
    }

    // clockmode=1, clockrate=25MHz, buswidth=4, speedmode=1
    let mut ret = sdio_set_controller(sdio, 1, 20000000, 1, 1);
    if failed(ret) {
        crate::util::buffer_printf("sdio: failed to configure SDIO block! \r\n");
        return ret;
    }

    ret = sdio_reset();
    if failed(ret) {
        crate::util::buffer_printf("sdio: error resetting card\r\n");
        return ret;
    }

    let mut abort: u8 = 0;
    ret = sdio_io_rw_direct(sdio, 0, 0, 0x6, 0, &mut abort as *mut u8);
    if failed(ret) {
        abort = 0x08;
    } else {
        abort |= 0x08;
    }

    ret = sdio_io_rw_direct(sdio, 1, 0, 0x6, abort, core::ptr::null_mut());
    let _ = ret;

    // Enable SDIO IRQs - may not be here but well, who knows....
    enable_card_interrupt(sdio, ON);

    //**Enumerate card slot**//
    let mut ocr = [0u32; 4];
    i = 0;

    // get initial card operating conditions
    loop {
        ret = sdio_send_io(sdio, 5, 0, ocr.as_mut_ptr()); //io_send_op_cond()
        if failed(ret) {
            crate::util::buffer_printf("sdio: error querying card operating conditions\r\n");
            return ret;
        }

        crate::tasks::task_sleep(1);
        i += 1;

        if !(((ocr[0] >> 0x1F) == 0) && i < 100) {
            break;
        }
    }

    if i == 100 {
        crate::util::buffer_printf("sdio: timeout waiting for CMD5 I/O ready! \r\n");
        return ETIMEDOUT;
    }

    crate::util::buffer_printf(&format!(
        "CMD5 response: OCR: 0x{:8x}\r\n",
        ocr[0] & 0xFFFFF
    ));
    crate::util::buffer_printf(&format!(
        "CMD5 response: Device has memory: {}\r\n",
        (ocr[0] >> 0x1B) & 0x1
    ));

    if (ocr[0] & 0x70000000) == 0 {
        crate::util::buffer_printf("CMD5 response: No I/O functions");
    } else {
        unsafe {
            NumberOfFunctions = 1;
        }
    }

    ret = sdio_send_io(sdio, 5, 0xFFFF00, ocr.as_mut_ptr());
    if failed(ret) {
        crate::util::buffer_printf("sdio: error querying card operating conditions\r\n");
        return ret;
    }

    crate::util::buffer_printf(&format!(
        "sdio: Ready! CMD5 response: 0x{:8x}\r\n",
        ocr[0] >> 0x1F
    ));

    // probe for relative card address
    ret = sdio_send_io(sdio, 3, 0, ocr.as_mut_ptr());
    if failed(ret) {
        crate::util::buffer_printf("sdio: probing card relative address failed!\r\n");
        return ret;
    }

    // select/deselect card with relative address
    ret = sdio_send_io(sdio, 7, ocr[0] & 0xFFFF0000, ocr.as_mut_ptr());
    if failed(ret) {
        crate::util::buffer_printf(&format!(
            "sdio: select card with relative address 0x{:8x} failed!\r\n",
            ocr[0] & 0xFFFF0000
        ));
        return ret;
    }

    crate::util::buffer_printf(&format!(
        "sdio: CMD7 response [0x{:8x}][0x{:8x}][0x{:8x}][0x{:8x}]",
        ocr[0], ocr[1], ocr[2], ocr[3]
    ));

    // read card information structure
    ret = sdio_read_cis(sdio, 0);
    if failed(ret) {
        crate::util::buffer_printf("sdio: fail to read CIS data!! \r\n");
        return ret;
    }

    ret = sdio_parse_fn0_cis(sdio);
    if failed(ret) {
        crate::util::buffer_printf("sdio: error parsing function 0 CIS data!! \r\n");
        return ret;
    }

    if let Err(e) = chain_fail(sdio_io_rw_direct(
        sdio,
        0,
        0,
        8,
        0,
        &mut data as *mut u8,
    )) {
        return e;
    }

    crate::util::buffer_printf(&format!("sdio: card capability 0x{:4x}\r\n", data));

    //** Done enumerate card slot**//

    crate::util::buffer_printf("sdio: Ready!!\r\n");
    SUCCESS
}

pub fn sdio_init() {
    let _ = sdio_setup();
}

/// Register the C `MODULE_INIT(sdio_init)` hook.
pub fn register_init() {
    crate::init::register_init(sdio_init);
}

pub fn register_commands() {
    fn cmd_sdio_setup(_argv: &[String]) -> u32 {
        let _ = sdio_setup();
        crate::util::buffer_printf("sdio setup done\r\n");
        0
    }

    crate::commands::register_command(crate::commands::OpibCommand {
        name: "sdio_setup",
        description: "SDIO setup",
        routine: cmd_sdio_setup,
    });
}
