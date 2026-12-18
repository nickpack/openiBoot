//! Port of `plat-s5l8900/uart.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::platform::*;
use super::timer::timer_get_system_microtime;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, OnOff, ON};
use crate::util;

pub const UART_POLL_MODE: u32 = 0;
pub const UART_IRQ_MODE: u32 = 1;

pub const HW_UARTS: [UARTRegisters; NUM_UARTS] = [
    UARTRegisters { ulcon: UART + UART0 + UART_ULCON, ucon: UART + UART0 + UART_UCON, ufcon: UART + UART0 + UART_UFCON, umcon: 0, utrstat: UART + UART0 + UART_UTRSTAT, uerstat: UART + UART0 + UART_UERSTAT, ufstat: UART + UART0 + UART_UFSTAT, umstat: 0, utxh: UART + UART0 + UART_UTXH, urxh: UART + UART0 + UART_URXH, ubaud: UART + UART0 + UART_UBAUD, udivslot: UART + UART0 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART1 + UART_ULCON, ucon: UART + UART1 + UART_UCON, ufcon: UART + UART1 + UART_UFCON, umcon: UART + UART1 + UART_UMCON, utrstat: UART + UART1 + UART_UTRSTAT, uerstat: UART + UART1 + UART_UERSTAT, ufstat: UART + UART1 + UART_UFSTAT, umstat: UART + UART1 + UART_UMSTAT, utxh: UART + UART1 + UART_UTXH, urxh: UART + UART1 + UART_URXH, ubaud: UART + UART1 + UART_UBAUD, udivslot: UART + UART1 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART2 + UART_ULCON, ucon: UART + UART2 + UART_UCON, ufcon: UART + UART2 + UART_UFCON, umcon: UART + UART2 + UART_UMCON, utrstat: UART + UART2 + UART_UTRSTAT, uerstat: UART + UART2 + UART_UERSTAT, ufstat: UART + UART2 + UART_UFSTAT, umstat: UART + UART2 + UART_UMSTAT, utxh: UART + UART2 + UART_UTXH, urxh: UART + UART2 + UART_URXH, ubaud: UART + UART2 + UART_UBAUD, udivslot: UART + UART2 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART3 + UART_ULCON, ucon: UART + UART3 + UART_UCON, ufcon: UART + UART3 + UART_UFCON, umcon: UART + UART3 + UART_UMCON, utrstat: UART + UART3 + UART_UTRSTAT, uerstat: UART + UART3 + UART_UERSTAT, ufstat: UART + UART3 + UART_UFSTAT, umstat: UART + UART3 + UART_UMSTAT, utxh: UART + UART3 + UART_UTXH, urxh: UART + UART3 + UART_URXH, ubaud: UART + UART3 + UART_UBAUD, udivslot: UART + UART3 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART4 + UART_ULCON, ucon: UART + UART4 + UART_UCON, ufcon: UART + UART4 + UART_UFCON, umcon: UART + UART4 + UART_UMCON, utrstat: UART + UART4 + UART_UTRSTAT, uerstat: UART + UART4 + UART_UERSTAT, ufstat: UART + UART4 + UART_UFSTAT, umstat: UART + UART4 + UART_UMSTAT, utxh: UART + UART4 + UART_UTXH, urxh: UART + UART4 + UART_URXH, ubaud: UART + UART4 + UART_UBAUD, udivslot: UART + UART4 + UART_UDIVSLOT },
];

pub static mut UARTS: [UARTSettings; NUM_UARTS] = [
    UARTSettings { ureg: 0, baud: 0, sample_rate: 0, flow_control: 0, fifo: 0, mode: 0, clock: 0 },
    UARTSettings { ureg: 0, baud: 0, sample_rate: 0, flow_control: 0, fifo: 0, mode: 0, clock: 0 },
    UARTSettings { ureg: 0, baud: 0, sample_rate: 0, flow_control: 0, fifo: 0, mode: 0, clock: 0 },
    UARTSettings { ureg: 0, baud: 0, sample_rate: 0, flow_control: 0, fifo: 0, mode: 0, clock: 0 },
    UARTSettings { ureg: 0, baud: 0, sample_rate: 0, flow_control: 0, fifo: 0, mode: 0, clock: 0 },
];

static PREV_PRINTF_HANDLER: crate::alloc::sync::Mutex<Option<crate::util::PrintfHandler>> = crate::alloc::sync::Mutex::new(None);
pub static mut UART_HAS_INIT: i32 = 0;

pub fn uart_printf_handler(text: &str) {
    if unsafe { UART_HAS_INIT } != 0 {
        let _ = uart_write(0, text.as_bytes());
    }
    if let Ok(prev) = PREV_PRINTF_HANDLER.lock() {
        if let Some(h) = *prev {
            h(text);
        }
    }
}

pub fn uart_setup() -> i32 {
    if unsafe { UART_HAS_INIT } != 0 {
        return 0;
    }
    clock_gate_switch(UART_CLOCKGATE, ON);
    for i in 0..NUM_UARTS {
        unsafe {
            write_reg(0, HW_UARTS[i].ulcon, UART_8BITS);
            write_reg(
                0,
                HW_UARTS[i].ucon,
                (UART_UCON_MODE_IRQORPOLL << UART_UCON_RXMODE_SHIFT)
                    | (UART_UCON_MODE_IRQORPOLL << UART_UCON_TXMODE_SHIFT),
            );
            UARTS[i].ureg = i as u32;
            UARTS[i].baud = 115200;
        }
        uart_set_clk(i as i32, UART_CLOCK_EXT_UCLK0 as i32);
        uart_set_sample_rate(i as i32, 16);
    }
    uart_set_flow_control(0, crate::platforms::types::OFF);
    uart_set_flow_control(1, ON);
    uart_set_flow_control(2, ON);
    uart_set_flow_control(3, ON);
    if crate::platforms::device_is_iphone_3g() {
        uart_set_flow_control(4, ON);
    } else {
        uart_set_flow_control(4, crate::platforms::types::OFF);
    }
    for i in 0..NUM_UARTS {
        unsafe {
            write_reg(0, HW_UARTS[i].ufcon, UART_FIFO_RESET_TX | UART_FIFO_RESET_RX);
            write_reg(0, HW_UARTS[i].ufcon, UART_FIFO_ENABLE);
            UARTS[i].fifo = ON;
        }
    }
    for i in 0..NUM_UARTS {
        uart_set_mode(i as i32, UART_POLL_MODE);
    }
    uart_set_mode(0, UART_POLL_MODE);
    if let Ok(mut slot) = PREV_PRINTF_HANDLER.lock() {
        *slot = util::add_printf_handler(Some(uart_printf_handler));
    } else {
        let _ = util::add_printf_handler(Some(uart_printf_handler));
    }
    unsafe { UART_HAS_INIT = 1 };
    0
}

pub fn uart_set_clk(ureg: i32, clock: i32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    if clock != UART_CLOCK_PCLK as i32 && clock != UART_CLOCK_EXT_UCLK0 as i32 && clock != UART_CLOCK_EXT_UCLK1 as i32 {
        return -1;
    }
    let u = ureg as usize;
    unsafe {
        let v = read_reg(0, HW_UARTS[u].ucon);
        write_reg(0, HW_UARTS[u].ucon, (v & !UART_CLOCK_SELECTION_MASK) | ((clock as u32) << UART_CLOCK_SELECTION_SHIFT));
        UARTS[u].clock = clock as u32;
        let baud = UARTS[u].baud;
        uart_set_baud_rate(ureg, baud);
    }
    0
}

pub fn uart_set_baud_rate(ureg: i32, baud: u32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    let u = ureg as usize;
    let clock_frequency = unsafe {
        if UARTS[u].clock == UART_CLOCK_PCLK {
            clock_get_frequency(FrequencyBase::Fixed)
        } else {
            clock_get_frequency(FrequencyBase::Peripheral)
        }
    };
    let sample_rate = unsafe { UARTS[u].sample_rate.max(1) };
    let div_val = clock_frequency / (baud.max(1) * sample_rate) - 1;
    unsafe {
        let v = read_reg(0, HW_UARTS[u].ubaud);
        write_reg(0, HW_UARTS[u].ubaud, (v & !UART_DIVVAL_MASK) | div_val);
        UARTS[u].baud = baud;
    }
    0
}

pub fn uart_set_sample_rate(ureg: i32, rate: i32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    let new_sample_rate = match rate {
        4 => UART_SAMPLERATE_4,
        8 => UART_SAMPLERATE_8,
        16 => UART_SAMPLERATE_16,
        _ => return -1,
    };
    let u = ureg as usize;
    unsafe {
        let v = read_reg(0, HW_UARTS[u].ubaud);
        write_reg(0, HW_UARTS[u].ubaud, (v & !UART_SAMPLERATE_MASK) | (new_sample_rate << UART_SAMPLERATE_SHIFT));
        UARTS[u].sample_rate = rate as u32;
        let baud = UARTS[u].baud;
        uart_set_baud_rate(ureg, baud);
    }
    0
}

pub fn uart_set_flow_control(ureg: i32, flow_control: OnOff) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    if flow_control == ON {
        if ureg == 0 {
            return -1;
        }
        unsafe { write_reg(0, HW_UARTS[ureg as usize].umcon, UART_UMCON_AFC_BIT) };
    } else if ureg != 0 {
        unsafe { write_reg(0, HW_UARTS[ureg as usize].umcon, UART_UMCON_NRTS_BIT) };
    }
    unsafe { UARTS[ureg as usize].flow_control = flow_control; }
    0
}

pub fn uart_set_mode(ureg: i32, mode: u32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    let u = ureg as usize;
    unsafe {
        UARTS[u].mode = mode;
        if mode == UART_POLL_MODE {
            let v = read_reg(0, HW_UARTS[u].ucon);
            let v = v & !UART_UCON_UNKMASK & !UART_UCON_UNKMASK & !UART_UCON_LOOPBACKMODE;
            write_reg(0, HW_UARTS[u].ucon, v);
            let v = read_reg(0, HW_UARTS[u].ucon);
            write_reg(
                0,
                HW_UARTS[u].ucon,
                (v & !UART_UCON_RXMODE_MASK & !UART_UCON_TXMODE_MASK)
                    | (UART_UCON_MODE_IRQORPOLL << UART_UCON_RXMODE_SHIFT)
                    | (UART_UCON_MODE_IRQORPOLL << UART_UCON_TXMODE_SHIFT),
            );
        }
    }
    0
}

pub fn uart_write(ureg: i32, buffer: &[u8]) -> i32 {
    if unsafe { UART_HAS_INIT } == 0 {
        uart_setup();
    }
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    let u = ureg as usize;
    unsafe {
        if UARTS[u].mode != UART_POLL_MODE {
            return -1;
        }
        let mut written = 0usize;
        while written < buffer.len() {
            if UARTS[u].fifo != 0 {
                let mut guard = 0u32;
                while (read_reg(0, HW_UARTS[u].ufstat) & UART_UFSTAT_TXFIFO_FULL) != 0 {
                    if cfg!(not(target_arch = "arm")) {
                        guard += 1;
                        if guard > 1024 { break; }
                    }
                    core::hint::spin_loop();
                }
            } else {
                let mut guard = 0u32;
                while (read_reg(0, HW_UARTS[u].utrstat) & UART_UTRSTAT_TRANSMITTEREMPTY) == 0 {
                    if cfg!(not(target_arch = "arm")) {
                        guard += 1;
                        if guard > 1024 { break; }
                    }
                    core::hint::spin_loop();
                }
            }
            if UARTS[u].flow_control != 0 {
                let mut guard = 0u32;
                while (read_reg(0, HW_UARTS[u].utrstat) & UART_UTRSTAT_TRANSMITTEREMPTY) == 0 {
                    if cfg!(not(target_arch = "arm")) {
                        guard += 1;
                        if guard > 1024 { break; }
                    }
                    core::hint::spin_loop();
                }
                #[cfg(not(target_arch = "arm"))]
                {
                    // Host simulation treats CTS as asserted.
                }
                #[cfg(target_arch = "arm")]
                while (read_reg(0, HW_UARTS[u].umstat) & UART_UMSTAT_CTS) == 0 {
                    core::hint::spin_loop();
                }
            }
            write_reg(0, HW_UARTS[u].utxh, buffer[written] as u32);
            written += 1;
        }
        written as i32
    }
}

pub fn uart_read(ureg: i32, buffer: &mut [u8], timeout: u64) -> i32 {
    if unsafe { UART_HAS_INIT } == 0 {
        return -1;
    }
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    let u = ureg as usize;
    unsafe {
        if UARTS[u].mode != UART_POLL_MODE {
            return -1;
        }
        let start_time = timer_get_system_microtime();
        let mut written = 0usize;
        while written < buffer.len() {
            let can_read = if UARTS[u].fifo != 0 {
                let ufstat = read_reg(0, HW_UARTS[u].ufstat);
                (ufstat & UART_UFSTAT_RXFIFO_FULL) | (ufstat & UART_UFSTAT_RXCOUNT_MASK)
            } else {
                read_reg(0, HW_UARTS[u].utrstat) & UART_UTRSTAT_RECEIVEDATAREADY
            };
            if can_read != 0 {
                if read_reg(0, HW_UARTS[u].uerstat) != 0 {
                    let _ = read_reg(0, HW_UARTS[u].urxh);
                } else {
                    buffer[written] = read_reg(0, HW_UARTS[u].urxh) as u8;
                    written += 1;
                }
            } else if timer_get_system_microtime().wrapping_sub(start_time) >= timeout {
                break;
            } else if cfg!(not(target_arch = "arm")) {
                // Nothing is ever received in the host simulation.
                break;
            }
        }
        written as i32
    }
}

pub fn uart_set(ureg: i32, baud: u32, _bits: u32, _parity: u32, _stop: u32) -> i32 {
    uart_set_baud_rate(ureg, baud)
}

pub fn uart_send_break_signal(ureg: i32, send: OnOff) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    unsafe {
        let v = read_reg(0, HW_UARTS[ureg as usize].ucon);
        if send == ON {
            write_reg(0, HW_UARTS[ureg as usize].ucon, v | (1 << 4));
        } else {
            write_reg(0, HW_UARTS[ureg as usize].ucon, v & !(1 << 4));
        }
    }
    0
}

pub fn uart_set_rx_buf(_ureg: i32, _mode: u32, _size: u32) -> i32 {
    0
}
