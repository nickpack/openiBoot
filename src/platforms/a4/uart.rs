//! Port of `plat-a4/uart.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::{clock_gate_switch, clock_get_frequency};
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::timer_get_system_microtime;
use crate::arch_arm::arm;
use crate::platforms::mmio::{read8, read_reg, write_reg};
use crate::platforms::types::{FrequencyBase, OnOff, ON};
use crate::tasks::{task_init, task_start, TASK_DEFAULT_STACK_SIZE};
use crate::util;

pub const UART_POLL_MODE: u32 = 0;
pub const UART_IRQ_MODE: u32 = 1;

pub const HW_UARTS: [UARTRegisters; NUM_UARTS] = [
    UARTRegisters { ulcon: UART + UART0 + UART_ULCON, ucon: UART + UART0 + UART_UCON, ufcon: UART + UART0 + UART_UFCON, umcon: 0, utrstat: UART + UART0 + UART_UTRSTAT, uerstat: UART + UART0 + UART_UERSTAT, ufstat: UART + UART0 + UART_UFSTAT, umstat: 0, utxh: UART + UART0 + UART_UTXH, urxh: UART + UART0 + UART_URXH, ubaud: UART + UART0 + UART_UBAUD, udivslot: UART + UART0 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART1 + UART_ULCON, ucon: UART + UART1 + UART_UCON, ufcon: UART + UART1 + UART_UFCON, umcon: UART + UART1 + UART_UMCON, utrstat: UART + UART1 + UART_UTRSTAT, uerstat: UART + UART1 + UART_UERSTAT, ufstat: UART + UART1 + UART_UFSTAT, umstat: UART + UART1 + UART_UMSTAT, utxh: UART + UART1 + UART_UTXH, urxh: UART + UART1 + UART_URXH, ubaud: UART + UART1 + UART_UBAUD, udivslot: UART + UART1 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART2 + UART_ULCON, ucon: UART + UART2 + UART_UCON, ufcon: UART + UART2 + UART_UFCON, umcon: UART + UART2 + UART_UMCON, utrstat: UART + UART2 + UART_UTRSTAT, uerstat: UART + UART2 + UART_UERSTAT, ufstat: UART + UART2 + UART_UFSTAT, umstat: UART + UART2 + UART_UMSTAT, utxh: UART + UART2 + UART_UTXH, urxh: UART + UART2 + UART_URXH, ubaud: UART + UART2 + UART_UBAUD, udivslot: UART + UART2 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART3 + UART_ULCON, ucon: UART + UART3 + UART_UCON, ufcon: UART + UART3 + UART_UFCON, umcon: UART + UART3 + UART_UMCON, utrstat: UART + UART3 + UART_UTRSTAT, uerstat: UART + UART3 + UART_UERSTAT, ufstat: UART + UART3 + UART_UFSTAT, umstat: UART + UART3 + UART_UMSTAT, utxh: UART + UART3 + UART_UTXH, urxh: UART + UART3 + UART_URXH, ubaud: UART + UART3 + UART_UBAUD, udivslot: UART + UART3 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART4 + UART_ULCON, ucon: UART + UART4 + UART_UCON, ufcon: UART + UART4 + UART_UFCON, umcon: UART + UART4 + UART_UMCON, utrstat: UART + UART4 + UART_UTRSTAT, uerstat: UART + UART4 + UART_UERSTAT, ufstat: UART + UART4 + UART_UFSTAT, umstat: UART + UART4 + UART_UMSTAT, utxh: UART + UART4 + UART_UTXH, urxh: UART + UART4 + UART_URXH, ubaud: UART + UART4 + UART_UBAUD, udivslot: UART + UART4 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART5 + UART_ULCON, ucon: UART + UART5 + UART_UCON, ufcon: UART + UART5 + UART_UFCON, umcon: UART + UART5 + UART_UMCON, utrstat: UART + UART5 + UART_UTRSTAT, uerstat: UART + UART5 + UART_UERSTAT, ufstat: UART + UART5 + UART_UFSTAT, umstat: UART + UART5 + UART_UMSTAT, utxh: UART + UART5 + UART_UTXH, urxh: UART + UART5 + UART_URXH, ubaud: UART + UART5 + UART_UBAUD, udivslot: UART + UART5 + UART_UDIVSLOT },
    UARTRegisters { ulcon: UART + UART6 + UART_ULCON, ucon: UART + UART6 + UART_UCON, ufcon: UART + UART6 + UART_UFCON, umcon: UART + UART6 + UART_UMCON, utrstat: UART + UART6 + UART_UTRSTAT, uerstat: UART + UART6 + UART_UERSTAT, ufstat: UART + UART6 + UART_UFSTAT, umstat: UART + UART6 + UART_UMSTAT, utxh: UART + UART6 + UART_UTXH, urxh: UART + UART6 + UART_URXH, ubaud: UART + UART6 + UART_UBAUD, udivslot: UART + UART6 + UART_UDIVSLOT },
];

pub static mut UARTS: [UARTSettings; NUM_UARTS] = [UARTSettings {
    ureg: 0,
    baud: 0,
    sample_rate: 0,
    flow_control: 0,
    fifo: 0,
    mode: 0,
    clock: 0,
}; NUM_UARTS];

/// RX buffer state corresponding to the C `UARTSettings` fields which are not
/// present in the shared `UARTSettings` type.
pub static mut UART_BUFFERS: [*mut u8; NUM_UARTS] = [core::ptr::null_mut(); NUM_UARTS];
pub static mut UART_BUFFER_SIZES: [u32; NUM_UARTS] = [0; NUM_UARTS];
pub static mut UART_BUFFER_READ: [u32; NUM_UARTS] = [0; NUM_UARTS];
pub static mut UART_BUFFER_WRITTEN: [u32; NUM_UARTS] = [0; NUM_UARTS];

static PREV_PRINTF_HANDLER: crate::alloc::sync::Mutex<Option<util::PrintfHandler>> =
    crate::alloc::sync::Mutex::new(None);

pub static mut UartHasInit: i32 = 0;

pub const UART_COMMAND_BUFFER_SIZE: u32 = 256;
pub static mut UartCommandBufferSize: u32 = UART_COMMAND_BUFFER_SIZE;
pub static mut UART_COMMAND_BUFFER: [u8; UART_COMMAND_BUFFER_SIZE as usize] =
    [0; UART_COMMAND_BUFFER_SIZE as usize];
pub static mut UartCommandBufferRead: u32 = 0;

static UART_TASK: crate::alloc::sync::Mutex<Option<Box<crate::tasks::TaskDescriptor>>> =
    crate::alloc::sync::Mutex::new(None);

fn free_rx_buffer(idx: usize) {
    unsafe {
        let ptr = UART_BUFFERS[idx];
        let size = UART_BUFFER_SIZES[idx] as usize;
        if !ptr.is_null() {
            let _ = Vec::from_raw_parts(ptr, size, size);
            UART_BUFFERS[idx] = core::ptr::null_mut();
            UART_BUFFER_SIZES[idx] = 0;
        }
    }
}

fn uart_irq_handler(token: u32) {
    let idx = token as usize;
    if idx >= NUM_UARTS {
        return;
    }

    unsafe {
        let utrstat = read_reg(0, HW_UARTS[idx].utrstat);
        write_reg(0, HW_UARTS[idx].utrstat, utrstat);
        let mut size = read_reg(0, HW_UARTS[idx].uerstat);
        write_reg(0, HW_UARTS[idx].uerstat, size);
        if utrstat & 0x40 != 0 {
            size = UART_BUFFER_SIZES[idx];
        }
        let _ = size;
        if utrstat & 0x18 == 0 {
            return;
        }
        if UARTS[idx].fifo != 0 {
            loop {
                let ufstat = read_reg(0, HW_UARTS[idx].ufstat);
                let can_read =
                    (ufstat & UART_UFSTAT_RXFIFO_FULL) | (ufstat & UART_UFSTAT_RXCOUNT_MASK);
                if can_read == 0
                    || UART_BUFFER_WRITTEN[idx] > UART_BUFFER_SIZES[idx]
                    || UART_BUFFERS[idx].is_null()
                {
                    break;
                }
                let pos = ((UART_BUFFER_WRITTEN[idx] + UART_BUFFER_READ[idx])
                    & (UART_BUFFER_SIZES[idx] - 1)) as usize;
                *UART_BUFFERS[idx].add(pos) = read8(HW_UARTS[idx].urxh as usize);
                UART_BUFFER_WRITTEN[idx] =
                    (UART_BUFFER_WRITTEN[idx] & (UART_BUFFER_SIZES[idx] - 1)) + 1;
            }
        } else if utrstat & UART_UTRSTAT_RECEIVEDATAREADY != 0 {
            if !UART_BUFFERS[idx].is_null() && UART_BUFFER_SIZES[idx] != 0 {
                let pos = ((UART_BUFFER_WRITTEN[idx] + UART_BUFFER_READ[idx])
                    & (UART_BUFFER_SIZES[idx] - 1)) as usize;
                *UART_BUFFERS[idx].add(pos) = read8(HW_UARTS[idx].urxh as usize);
                UART_BUFFER_WRITTEN[idx] =
                    (UART_BUFFER_WRITTEN[idx] & (UART_BUFFER_SIZES[idx] - 1)) + 1;
            }
        }
    }
}

fn uart_run(_v: *mut u8) {
    loop {
        let read = unsafe {
            let read_off = UartCommandBufferRead as usize;
            let remaining = UART_COMMAND_BUFFER_SIZE.saturating_sub(UartCommandBufferRead);
            if remaining == 0 || read_off >= UART_COMMAND_BUFFER.len() {
                0
            } else {
                uart_read(
                    0,
                    &mut UART_COMMAND_BUFFER
                        [read_off..read_off + remaining as usize],
                    10000,
                )
            }
        };
        if read > 0 {
            unsafe {
                UartCommandBufferRead += read as u32;
            }
        }

        unsafe {
            let mut line_end = None;
            for i in 0..UART_COMMAND_BUFFER_SIZE as usize {
                if UART_COMMAND_BUFFER[i] == b'\n' || UART_COMMAND_BUFFER[i] == b'\r' {
                    line_end = Some(i);
                    break;
                }
            }

            if let Some(i) = line_end {
                arm::enter_critical_section();
                let mut safe_command = vec![0u8; i + 1];
                safe_command[..i].copy_from_slice(&UART_COMMAND_BUFFER[..i]);
                for b in UART_COMMAND_BUFFER.iter_mut() {
                    *b = 0;
                }
                UartCommandBufferRead = 0;
                arm::leave_critical_section();

                let safe_command_string =
                    String::from_utf8_lossy(&safe_command[..i]).into_owned();
                let argv = crate::commands::command_parse(&safe_command_string);
                util::buffer_printf(&format!("UART: Starting {}\n", safe_command_string));
                if crate::commands::command_run(&argv) == 0 {
                    util::buffer_printf(&format!("UART: Done: {}\n", safe_command_string));
                } else {
                    util::buffer_printf(&format!(
                        "UART: Unknown command: {}\n",
                        safe_command_string
                    ));
                }
            }

            arm::enter_critical_section();
            if UartCommandBufferRead == UartCommandBufferSize {
                for b in UART_COMMAND_BUFFER.iter_mut() {
                    *b = 0;
                }
                UartCommandBufferRead = 0;
            }
            arm::leave_critical_section();
        }

        crate::tasks::task_sleep(500);
    }
}

pub fn uart_printf_handler(text: &str) {
    if unsafe { UartHasInit } != 0 {
        let _ = uart_write(0, text.as_bytes());
    }

    if let Ok(prev) = PREV_PRINTF_HANDLER.lock() {
        if let Some(h) = *prev {
            h(text);
        }
    }
}

pub fn uart_setup() -> i32 {
    if unsafe { UartHasInit } != 0 {
        return 0;
    }

    *UART_TASK.lock().unwrap() = Some(task_init("uart reader", TASK_DEFAULT_STACK_SIZE));

    unsafe {
        for b in UART_COMMAND_BUFFER.iter_mut() {
            *b = 0;
        }
    }

    for i in 0..NUM_UARTS {
        clock_gate_switch(UART_CLOCKGATE + i as u32, ON);

        // set all uarts to transmit 8 bit frames, one stop bit per frame, no parity, no infrared mode
        unsafe {
            write_reg(0, HW_UARTS[i].ulcon, UART_8BITS);

            // set all uarts to use polling for rx/tx, no breaks, no loopback, no error status interrupts,
            // no timeouts, pulse interrupts for rx/tx, peripheral clock. Basically, the defaults.
            write_reg(
                0,
                HW_UARTS[i].ucon,
                (UART_UCON_MODE_IRQORPOLL << UART_UCON_RXMODE_SHIFT)
                    | (UART_UCON_MODE_IRQORPOLL << UART_UCON_TXMODE_SHIFT),
            );

            // Initialize the settings array a bit so the helper functions can be used properly
            UARTS[i].ureg = i as u32;
            UARTS[i].baud = 115200;
        }

        if i == 5 {
            unsafe {
                write_reg(0, HW_UARTS[i].ulcon, UART_ULCON_UNKN);
            }
        }

        uart_set_clk(i as i32, UART_CLOCK_EXT_UCLK0 as i32);
        uart_set_sample_rate(i as i32, 16);
    }

    // Set flow control
    uart_set_flow_control(0, crate::platforms::types::OFF);
    uart_set_flow_control(1, ON);
    uart_set_flow_control(2, ON);
    uart_set_flow_control(3, ON);
    uart_set_flow_control(4, ON);
    uart_set_flow_control(5, ON);
    uart_set_flow_control(6, ON);

    // Reset and enable fifo
    for i in 0..NUM_UARTS {
        uart_set_fifo(i as i32, ON);
    }

    for i in 0..NUM_UARTS {
        uart_set_mode(i as i32, UART_POLL_MODE);
    }

    let prev = util::add_printf_handler(Some(uart_printf_handler));
    if let Ok(mut slot) = PREV_PRINTF_HANDLER.lock() {
        *slot = prev;
    }
    unsafe {
        UartHasInit = 1; // TRUE
    }

    // Set UART0 to IRQ mode with a 0x400 bytes buffer
    uart_set_rx_buf(0, UART_IRQ_MODE, 0x400);

    // Install and enable the UART interrupts
    for i in 0..NUM_UARTS {
        interrupt_install((UART_INTERRUPT + i as u32) as i32, uart_irq_handler, i as u32);
        interrupt_enable((UART_INTERRUPT + i as u32) as i32);
    }

    // Run a new task for handling UART commands (from UART0)
    if let Ok(mut guard) = UART_TASK.lock() {
        if let Some(task) = guard.as_mut() {
            task_start(task.as_mut(), uart_run, core::ptr::null_mut());
        }
    }

    0
}

pub fn uart_send_break_signal(ureg: i32, send: OnOff) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1;
    }
    let u = ureg as usize;
    unsafe {
        // Preserve the original A4 source quirk: the ON path ORs the bit into
        // the *address* passed to GET_REG rather than the register value.
        if send == ON {
            let v = read_reg(0, HW_UARTS[u].ucon | UART_UCON_BREAK_SIGNAL);
            write_reg(0, HW_UARTS[u].ucon, v);
        } else {
            let v = read_reg(0, HW_UARTS[u].ucon) & !UART_UCON_BREAK_SIGNAL;
            write_reg(0, HW_UARTS[u].ucon, v);
        }
    }

    0
}

pub fn uart_set(ureg: i32, baud: u32, bits: u32, parity: u32, stop: u32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    unsafe {
        UARTS[u].baud = baud;
    }

    let mut setting;
    setting = match bits {
        5 => UART_5BITS,
        6 => UART_6BITS,
        7 => UART_7BITS,
        8 => UART_8BITS,
        _ => return -1,
    };

    match parity {
        0 => {}
        1 => {
            setting |= 0x20;
        }
        2 => {
            // The C code sets the parity bits and then falls through to the
            // default case, returning -1 without writing ULCON.
            return -1;
        }
        _ => {
            return -1;
        }
    }

    match stop {
        1 => {}
        2 => {
            setting |= 0x4;
        }
        _ => {
            return -1;
        }
    }

    unsafe {
        write_reg(0, HW_UARTS[u].ulcon, setting);
        let baud = UARTS[u].baud;
        uart_set_baud_rate(ureg, baud);
    }
    uart_set_fifo(ureg, ON);

    0
}

pub fn uart_set_fifo(ureg: i32, fifo: OnOff) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    unsafe {
        if fifo == ON {
            write_reg(0, HW_UARTS[u].ufcon, UART_FIFO_RESET_TX | UART_FIFO_RESET_RX);
            write_reg(0, HW_UARTS[u].ufcon, UART_FIFO_ENABLE);
        } else {
            write_reg(0, HW_UARTS[u].ufcon, UART_FIFO_DISABLE);
        }
        UARTS[u].fifo = fifo;
    }

    0
}

pub fn uart_set_clk(ureg: i32, clock: i32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }

    if clock != UART_CLOCK_PCLK as i32
        && clock != UART_CLOCK_EXT_UCLK0 as i32
        && clock != UART_CLOCK_EXT_UCLK1 as i32
    {
        return -1; // Invalid clock
    }
    let u = ureg as usize;

    unsafe {
        let v = read_reg(0, HW_UARTS[u].ucon);
        write_reg(
            0,
            HW_UARTS[u].ucon,
            (v & !UART_CLOCK_SELECTION_MASK) | ((clock as u32) << UART_CLOCK_SELECTION_SHIFT),
        );
        UARTS[u].clock = clock as u32;
        let baud = UARTS[u].baud;
        uart_set_baud_rate(ureg, baud);
    }

    0
}

pub fn uart_set_baud_rate(ureg: i32, baud: u32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    unsafe {
        let clock_frequency = if UARTS[u].clock == UART_CLOCK_PCLK {
            clock_get_frequency(FrequencyBase::Peripheral)
        } else {
            clock_get_frequency(FrequencyBase::Fixed)
        };
        let denom = baud.saturating_mul(UARTS[u].sample_rate).max(1);
        let div_val = clock_frequency / denom - 1;

        let v = read_reg(0, HW_UARTS[u].ubaud);
        write_reg(
            0,
            HW_UARTS[u].ubaud,
            (v & !UART_DIVVAL_MASK) | (div_val & UART_DIVVAL_MASK),
        );

        UARTS[u].baud = baud;
    }

    0
}

pub fn uart_set_sample_rate(ureg: i32, rate: i32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }

    // Switches over the valid values just as the C code does; the computed
    // register value is not actually written by the A4 implementation.
    let _new_sample_rate = match rate {
        4 => UART_SAMPLERATE_4,
        8 => UART_SAMPLERATE_8,
        16 => UART_SAMPLERATE_16,
        _ => return -1,
    };

    let u = ureg as usize;
    unsafe {
        UARTS[u].sample_rate = rate as u32;
        let baud = UARTS[u].baud;
        uart_set_baud_rate(ureg, baud);
    }

    0
}

pub fn uart_set_flow_control(ureg: i32, flow_control: OnOff) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    unsafe {
        if flow_control == ON {
            if u == 0 {
                return -1; // uart0 does not support flow control
            }
            write_reg(0, HW_UARTS[u].umcon, UART_UMCON_AFC_BIT);
        } else if u != 0 {
            write_reg(0, HW_UARTS[u].umcon, UART_UMCON_NRTS_BIT);
        }
        UARTS[u].flow_control = flow_control;
    }

    0
}

pub fn uart_set_mode(ureg: i32, mode: u32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    unsafe {
        UARTS[u].mode = mode;

        if mode == UART_POLL_MODE || mode == UART_IRQ_MODE {
            // Setup some defaults, like no loopback mode
            let v = read_reg(0, HW_UARTS[u].ucon)
                & !UART_UCON_UNKMASK
                & !UART_UCON_UNKMASK
                & !UART_UCON_LOOPBACKMODE;
            write_reg(0, HW_UARTS[u].ucon, v);

            // Use polling mode
            let v = read_reg(0, HW_UARTS[u].ucon);
            write_reg(
                0,
                HW_UARTS[u].ucon,
                (v & !UART_UCON_RXMODE_MASK & !UART_UCON_TXMODE_MASK)
                    | (UART_UCON_MODE_IRQORPOLL << UART_UCON_RXMODE_SHIFT)
                    | (UART_UCON_MODE_IRQORPOLL << UART_UCON_TXMODE_SHIFT),
            );

            if mode == UART_IRQ_MODE {
                let v = read_reg(0, HW_UARTS[u].ucon);
                write_reg(0, HW_UARTS[u].ucon, v | UART_UCON_MODE_IRQ);
            }
        }
    }

    0
}

pub fn uart_set_rx_buf(ureg: i32, mode: u32, size: u32) -> i32 {
    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    let mut buffer = vec![0u8; size as usize];
    let ptr = buffer.as_mut_ptr();
    core::mem::forget(buffer);
    if ptr.is_null() {
        return -1;
    }

    unsafe {
        let v = read_reg(0, HW_UARTS[u].ucon);
        write_reg(0, HW_UARTS[u].ucon, v & !0x1000);
        free_rx_buffer(u);
        UART_BUFFERS[u] = ptr;
        UART_BUFFER_SIZES[u] = size;
        UART_BUFFER_READ[u] = 0;
        UART_BUFFER_WRITTEN[u] = 0;
    }
    uart_set_mode(ureg, mode);

    0
}

pub fn uart_write(ureg: i32, buffer: &[u8]) -> i32 {
    if unsafe { UartHasInit } == 0 {
        uart_setup();
    }

    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    unsafe {
        let settings = &UARTS[u];
        if settings.mode != UART_POLL_MODE && settings.mode != UART_IRQ_MODE {
            return -1; // unhandled uart mode
        }

        let uart = &HW_UARTS[u];
        let mut written = 0usize;
        while written < buffer.len() {
            if settings.fifo != 0 {
                // spin until the tx fifo buffer is no longer full
                while (read_reg(0, uart.ufstat) & UART_UFSTAT_TXFIFO_FULL) != 0 {
                    core::hint::spin_loop();
                }
            } else {
                // spin while not Transmitter Empty
                while (read_reg(0, uart.utrstat) & UART_UTRSTAT_TRANSMITTEREMPTY) == 0 {
                    core::hint::spin_loop();
                }
            }

            if settings.flow_control != 0 {
                // only need to do this when there is flow control
                while (read_reg(0, uart.utrstat) & UART_UTRSTAT_TRANSMITTEREMPTY) == 0 {
                    core::hint::spin_loop();
                }

                // spin while not Clear To Send
                #[cfg(target_arch = "arm")]
                while (read_reg(0, uart.umstat) & UART_UMSTAT_CTS) == 0 {
                    core::hint::spin_loop();
                }
            }

            write_reg(0, uart.utxh, buffer[written] as u32);

            written += 1;
        }

        written as i32
    }
}

pub fn uart_read(ureg: i32, buffer: &mut [u8], timeout: u64) -> i32 {
    if unsafe { UartHasInit } == 0 {
        return -1;
    }

    if ureg < 0 || ureg as usize >= NUM_UARTS {
        return -1; // Invalid ureg
    }
    let u = ureg as usize;

    unsafe {
        let settings = &UARTS[u];
        let uart = &HW_UARTS[u];

        if settings.mode != UART_POLL_MODE && settings.mode != UART_IRQ_MODE {
            return -1; // unhandled uart mode
        }

        let start_time = timer_get_system_microtime();
        let mut written = 0usize;

        if settings.mode == UART_POLL_MODE {
            while written < buffer.len() {
                let can_read = if settings.fifo != 0 {
                    let ufstat = read_reg(0, uart.ufstat);
                    (ufstat & UART_UFSTAT_RXFIFO_FULL) | (ufstat & UART_UFSTAT_RXCOUNT_MASK)
                } else {
                    read_reg(0, uart.utrstat) & UART_UTRSTAT_RECEIVEDATAREADY
                };

                if can_read != 0 {
                    if read_reg(0, uart.uerstat) != 0 {
                        let _discard = read_reg(0, uart.urxh);
                    } else {
                        buffer[written] = read_reg(0, uart.urxh) as u8;
                        written += 1;
                    }
                } else if timer_get_system_microtime().wrapping_sub(start_time) >= timeout {
                    break;
                } else if cfg!(not(target_arch = "arm")) {
                    // No hardware data source exists in host simulation.
                    if written == 0 {
                        break;
                    }
                }
            }
        } else if settings.mode == UART_IRQ_MODE {
            loop {
                if UART_BUFFER_WRITTEN[u] != 0 {
                    let v = read_reg(0, uart.ucon);
                    write_reg(0, uart.ucon, v & !0x1000);
                    while UART_BUFFER_WRITTEN[u] != 0 && written < buffer.len() {
                        let ptr = UART_BUFFERS[u];
                        if ptr.is_null() {
                            break;
                        }
                        buffer[written] = *ptr.add(UART_BUFFER_READ[u] as usize);
                        written += 1;
                        UART_BUFFER_READ[u] =
                            (UART_BUFFER_READ[u] + 1) & (UART_BUFFER_SIZES[u].wrapping_sub(1));
                        UART_BUFFER_WRITTEN[u] -= 1;
                    }
                    let v = read_reg(0, uart.ucon);
                    write_reg(0, uart.ucon, v | 0x1000);
                }
                if timer_get_system_microtime().wrapping_sub(start_time) >= timeout {
                    break;
                }
                if cfg!(not(target_arch = "arm")) {
                    // Nothing arrives during host simulation.
                    break;
                }
            }
        }

        written as i32
    }
}

pub fn register_commands() {}
