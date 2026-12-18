//! Port of `plat-s5l8900/dma.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::interrupt::{interrupt_enable, interrupt_install};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime};
use crate::arch_arm::arm;
use crate::arch_arm::asmhelpers::clean_and_invalidate_cpu_data_cache;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::ON;
use core::sync::atomic::{AtomicI32, Ordering};

const CONTROLLER_LOOKUP: [i32; 7] = [1, 1, 1, 1, 2, 2, 3];
const ADDRESS_LOOKUP: [u32; 7] = [0x3B800000, 0x3E100010, 0x3CA00010, 0x3CA00038, 0x3CC00024, 0x3DB00024, 0];
const PERIPHERAL_LOOKUP: [[u32; 2]; 7] = [[0x10,0x01],[0x10,0x06],[0x0A,0x10],[0x0B,0x10],[0x07,0x10],[0x09,0x10],[0x00,0x00]];

fn peripheral_lookup(index: u32, controller_index: usize) -> u32 {
    PERIPHERAL_LOOKUP.get(index as usize)
        .and_then(|row| row.get(controller_index))
        .copied()
        .unwrap_or(0)
}

pub static mut REQUESTS: [[DMARequest; DMA_NUMCHANNELS]; DMA_NUMCONTROLLERS] =
    [[DMARequest { started: 0, done: 0, handler: None }; DMA_NUMCHANNELS]; DMA_NUMCONTROLLERS];

#[derive(Clone, Copy)]
struct DmaListState {
    lists: [*mut DMALinkedList; DMA_NUMCHANNELS],
    list_lens: [usize; DMA_NUMCHANNELS],
    static_lists: [DMALinkedList; DMA_NUMCHANNELS],
}
unsafe impl Send for DmaListState {}
static mut LIST_STATE: [[DmaListState; DMA_NUMCHANNELS]; DMA_NUMCONTROLLERS] = [
    [DmaListState { lists: [core::ptr::null_mut(); DMA_NUMCHANNELS], list_lens: [0; DMA_NUMCHANNELS], static_lists: [DMALinkedList { source: 0, destination: 0, next: core::ptr::null_mut(), control: 0 }; DMA_NUMCHANNELS] }; DMA_NUMCHANNELS],
    [DmaListState { lists: [core::ptr::null_mut(); DMA_NUMCHANNELS], list_lens: [0; DMA_NUMCHANNELS], static_lists: [DMALinkedList { source: 0, destination: 0, next: core::ptr::null_mut(), control: 0 }; DMA_NUMCHANNELS] }; DMA_NUMCHANNELS],
];

static FREE0: [AtomicI32; DMA_NUMCHANNELS] = [const { AtomicI32::new(0) }; DMA_NUMCHANNELS];
static FREE1: [AtomicI32; DMA_NUMCHANNELS] = [const { AtomicI32::new(0) }; DMA_NUMCHANNELS];

pub fn dma_setup() -> i32 {
    clock_gate_switch(DMAC0_CLOCKGATE, ON);
    clock_gate_switch(DMAC1_CLOCKGATE, ON);
    interrupt_install(DMAC0_INTERRUPT as i32, dma_irq_handler, 1);
    interrupt_install(DMAC1_INTERRUPT as i32, dma_irq_handler, 2);
    interrupt_enable(DMAC0_INTERRUPT as i32);
    interrupt_enable(DMAC1_INTERRUPT as i32);
    0
}

fn dma_irq_handler(controller: u32) {
    let (status_reg, clear_reg) = if controller == 1 {
        (DMAC0 + DMAC_INT_TC_STATUS, DMAC0 + DMAC_INT_TC_CLEAR)
    } else {
        (DMAC1 + DMAC_INT_TC_STATUS, DMAC1 + DMAC_INT_TC_CLEAR)
    };
    let status = unsafe { read_reg(0, status_reg) };
    for ch in 0..DMA_NUMCHANNELS {
        if status & (1 << ch) != 0 {
            dispatch_request(controller as i32, ch);
            unsafe { write_reg(0, clear_reg, 1 << ch) }
        }
    }
}

fn dispatch_request(controller: i32, channel: usize) {
    unsafe {
        let req = &mut REQUESTS[(controller - 1) as usize][channel];
        req.done = 1;
        if let Some(h) = req.handler {
            h(1, controller, channel as i32);
        }
    }
}

fn get_free_channel(controller: &mut i32, channel: &mut i32) -> i32 {
    arm::enter_critical_section();
    if *controller & 1 != 0 {
        for i in 0..DMA_NUMCHANNELS {
            if FREE0[i].load(Ordering::Relaxed) == 0 {
                *controller = 1; *channel = i as i32;
                FREE0[i].store(1, Ordering::Relaxed);
                arm::leave_critical_section();
                return 0;
            }
        }
    }
    if *controller & 2 != 0 {
        for i in 0..DMA_NUMCHANNELS {
            if FREE1[i].load(Ordering::Relaxed) == 0 {
                *controller = 2; *channel = i as i32;
                FREE1[i].store(1, Ordering::Relaxed);
                arm::leave_critical_section();
                return 0;
            }
        }
    }
    arm::leave_critical_section();
    crate::error::ERROR_BUSY as i32
}

pub fn dma_request(
    source: i32, source_transfer_width: i32, source_burst_size: i32,
    destination: i32, destination_transfer_width: i32, destination_burst_size: i32,
    controller: &mut i32, channel: &mut i32, handler: Option<crate::platforms::types::DMAHandler>,
) -> i32 {
    if source < 0 || source as usize >= CONTROLLER_LOOKUP.len() || destination < 0 || destination as usize >= CONTROLLER_LOOKUP.len() {
        return crate::error::ERROR_DMA as i32;
    }
    if *controller == 0 {
        *controller = CONTROLLER_LOOKUP[source as usize] & CONTROLLER_LOOKUP[destination as usize];
        if *controller == 0 { return crate::error::ERROR_DMA as i32; }
        let mut guard = 0u32;
        while get_free_channel(controller, channel) == crate::error::ERROR_BUSY as i32 {
            guard += 1;
            if cfg!(not(target_arch = "arm")) && guard > 1_000_000 {
                return crate::error::ERROR_BUSY as i32;
            }
        }
        unsafe {
            let req = &mut REQUESTS[(*controller - 1) as usize][*channel as usize];
            req.started = 1; req.done = 0; req.handler = handler;
        }
    }
    let (ctrl_reg, cfg_reg) = if *controller == 1 {
        (DMAC0 + DMAC0_CONTROL0 + (*channel as u32) * DMA_CHANNEL_REG_SIZE, DMAC0 + DMAC_CONFIGURATION)
    } else if *controller == 2 {
        (DMAC1 + DMAC0_CONTROL0 + (*channel as u32) * DMA_CHANNEL_REG_SIZE, DMAC1 + DMAC_CONFIGURATION)
    } else { return crate::error::ERROR_DMA as i32; };
    let mut config = 0u32;
    unsafe { write_reg(0, cfg_reg, DMAC_CONFIGURATION_ENABLE); }
    config |= ((source_transfer_width / 2) as u32) << DMAC0_CONTROL0_SWIDTHSHIFT;
    config |= ((destination_transfer_width / 2) as u32) << DMAC0_CONTROL0_DWIDTHSHIFT;
    for x in 0..7u32 {
        if (1 << (x + 1)) >= source_burst_size as u32 { config |= x << DMAC0_CONTROL0_SBSIZESHIFT; break; }
    }
    for x in 0..7u32 {
        if (1 << (x + 1)) >= destination_burst_size as u32 { config |= x << DMAC0_CONTROL0_DBSIZESHIFT; break; }
    }
    config |= 1 << DMAC0_CONTROL0_TERMINALCOUNTINTERRUPTENABLE;
    config |= 1 << DMAC0_CONTROL0_SOURCEAHBMASTERSELECT;
    unsafe { write_reg(0, ctrl_reg, config); }
    0
}

pub fn dma_perform(source: u32, destination: u32, size: i32, continue_list: i32, controller: &mut i32, channel: &mut i32) -> i32 {
    let c = *controller as usize;
    let ch = *channel as usize;
    if c == 0 || c > 2 || ch >= DMA_NUMCHANNELS { return crate::error::ERROR_DMA as i32; }
    let mut offset = (ch as u32) * DMA_CHANNEL_REG_SIZE;
    if *controller == 1 { offset += DMAC0; } else { offset += DMAC1; }
    let src_addr = offset + DMAC0_SRC_ADDRESS;
    let dest_addr = offset + DMAC0_DEST_ADDRESS;
    let lli = offset + DMAC0_LLI;
    let control0 = offset + DMAC0_CONTROL0;
    let configuration = offset + DMAC0_CONFIGURATION;
    let reg_control0 = unsafe { read_reg(0, control0) };
    let dwidth = (reg_control0 >> DMAC0_CONTROL0_DWIDTHSHIFT) & 0x7;
    let transfers = size / (1i32 << dwidth);
    let mut transfers = transfers;
    let src_is_periph = (source as usize) < ADDRESS_LOOKUP.len();
    let dst_is_periph = (destination as usize) < ADDRESS_LOOKUP.len();
    let source_peripheral;
    let dest_peripheral;
    let flow_control;
    let mut source_increment = 0u32;
    let mut destination_increment = 0u32;
    let mut src = source;
    let mut dest = destination;
    if src_is_periph {
        src = ADDRESS_LOOKUP[source as usize];
        source_peripheral = peripheral_lookup(source, c - 1);
        if dst_is_periph {
            dest = ADDRESS_LOOKUP[destination as usize];
            dest_peripheral = peripheral_lookup(destination, c - 1);
            flow_control = DMAC0_CONFIGURATION_FLOWCNTRL_P2P;
        } else {
            dest_peripheral = peripheral_lookup(DMA_MEMORY as u32, c - 1);
            flow_control = DMAC0_CONFIGURATION_FLOWCNTRL_P2M;
            destination_increment = 1 << DMAC0_CONTROL0_DESTINATIONINCREMENT;
        }
    } else if dst_is_periph {
        dest = ADDRESS_LOOKUP[destination as usize];
        source_peripheral = peripheral_lookup(DMA_MEMORY as u32, c - 1);
        dest_peripheral = peripheral_lookup(destination, c - 1);
        flow_control = DMAC0_CONFIGURATION_FLOWCNTRL_M2P;
        source_increment = 1 << DMAC0_CONTROL0_SOURCEINCREMENT;
    } else {
        source_peripheral = peripheral_lookup(DMA_MEMORY as u32, c - 1);
        dest_peripheral = peripheral_lookup(DMA_MEMORY as u32, c - 1);
        flow_control = DMAC0_CONFIGURATION_FLOWCNTRL_M2M;
        source_increment = 1 << DMAC0_CONTROL0_SOURCEINCREMENT;
        destination_increment = 1 << DMAC0_CONTROL0_DESTINATIONINCREMENT;
    }
    // Matches the C expression: the increment constants are bit indices, so
    // OR-ing them unshifted contributes nothing outside SIZEMASK (0xFFF).
    let control0_mask = !(DMAC0_CONTROL0_SIZEMASK
        | DMAC0_CONTROL0_SOURCEINCREMENT
        | DMAC0_CONTROL0_DESTINATIONINCREMENT);
    unsafe {
        write_reg(0, src_addr, src);
        write_reg(0, dest_addr, dest);
        if continue_list == 0 {
            if transfers > 0xFFF {
                write_reg(0, control0, read_reg(0, control0) & !(1 << DMAC0_CONTROL0_TERMINALCOUNTINTERRUPTENABLE));
                let prev = LIST_STATE[c - 1][ch].lists[ch];
                if !prev.is_null() {
                    let prev_len = LIST_STATE[c - 1][ch].list_lens[ch];
                    drop(Vec::from_raw_parts(prev, prev_len, prev_len));
                }
                let count = ((transfers + 0xDFF) / 0xE00) as usize;
                let mut vec = vec![DMALinkedList { source: 0, destination: 0, next: core::ptr::null_mut(), control: 0 }; count];
                let base = vec.as_mut_ptr();
                core::mem::forget(vec);
                LIST_STATE[c - 1][ch].lists[ch] = base;
                LIST_STATE[c - 1][ch].list_lens[ch] = count;
                write_reg(0, lli, base as u32);
                let mut item = base;
                loop {
                    transfers -= 0xE00;
                    if source_increment != 0 { src = src.wrapping_add(0xE00u32.wrapping_shl(dwidth)); }
                    if destination_increment != 0 { dest = dest.wrapping_add(0xE00u32.wrapping_shl(dwidth)); }
                    (*item).source = src;
                    (*item).destination = dest;
                    let cur_ctrl = read_reg(0, control0);
                    if transfers <= 0xE00 {
                        (*item).control = destination_increment | source_increment | (control0_mask & cur_ctrl)
                            | ((transfers as u32) & DMAC0_CONTROL0_SIZEMASK) | (1 << DMAC0_CONTROL0_TERMINALCOUNTINTERRUPTENABLE);
                        (*item).next = core::ptr::null_mut();
                        break;
                    } else {
                        (*item).control = destination_increment | source_increment | (control0_mask & cur_ctrl) | 0xE00;
                        (*item).next = item.add(1);
                        item = item.add(1);
                    }
                }
                clean_and_invalidate_cpu_data_cache();
                transfers = 0xE00;
            } else {
                write_reg(0, lli, 0);
            }
        } else {
            LIST_STATE[c - 1][ch].static_lists[ch].control = reg_control0;
            let ptr = &LIST_STATE[c - 1][ch].static_lists[ch] as *const DMALinkedList;
            write_reg(0, lli, ptr as u32);
        }
        write_reg(0, control0, (read_reg(0, control0) & control0_mask) | destination_increment | source_increment | ((transfers as u32) & DMAC0_CONTROL0_SIZEMASK));
        write_reg(0, configuration,
            DMAC0_CONFIGURATION_CHANNELENABLED | DMAC0_CONFIGURATION_TERMINALCOUNTINTERRUPTMASK
                | (flow_control << DMAC0_CONFIGURATION_FLOWCNTRLSHIFT)
                | (dest_peripheral << DMAC0_CONFIGURATION_DESTPERIPHERALSHIFT)
                | (source_peripheral << DMAC0_CONFIGURATION_SRCPERIPHERALSHIFT));
    }
    0
}

pub fn dma_finish(controller: i32, channel: i32, timeout: i32) -> i32 {
    if controller < 1 || controller > 2 || channel < 0 || channel as usize >= DMA_NUMCHANNELS { return -1; }
    let c = (controller - 1) as usize;
    let ch = channel as usize;
    let start = timer_get_system_microtime();
    let mut guard = 0;
    loop {
        let done = unsafe { REQUESTS[c][ch].done != 0 };
        if done { break; }
        // On host, complete immediately so blocking DMA callers do not hang.
        if cfg!(not(target_arch = "arm")) {
            dispatch_request(controller, ch);
            break;
        }
        guard += 1;
        if has_elapsed(start, (timeout.max(0) as u64) * 1000) != 0 { return -1; }
        if guard > 1_000_000 { return -1; }
    }
    arm::enter_critical_section();
    unsafe {
        REQUESTS[c][ch].started = 0;
        REQUESTS[c][ch].done = 0;
    }
    if controller == 1 { FREE0[ch].store(0, Ordering::Relaxed); }
    else { FREE1[ch].store(0, Ordering::Relaxed); }
    arm::leave_critical_section();
    0
}

pub fn dma_shutdown() -> i32 {
    unsafe {
        write_reg(0, DMAC0 + DMAC_CONFIGURATION, !DMAC_CONFIGURATION_ENABLE);
        write_reg(0, DMAC1 + DMAC_CONFIGURATION, !DMAC_CONFIGURATION_ENABLE);
    }
    0
}

pub fn dma_dstpos(controller: i32, channel: i32) -> u32 {
    let mut off = channel as u32 * DMA_CHANNEL_REG_SIZE;
    if controller == 1 { off += DMAC0; } else if controller == 2 { off += DMAC1; }
    unsafe { read_reg(0, off + DMAC0_DEST_ADDRESS) }
}
pub fn dma_srcpos(controller: i32, channel: i32) -> u32 {
    let mut off = channel as u32 * DMA_CHANNEL_REG_SIZE;
    if controller == 1 { off += DMAC0; } else if controller == 2 { off += DMAC1; }
    unsafe { read_reg(0, off + DMAC0_SRC_ADDRESS) }
}
pub fn dma_pause(controller: i32, channel: i32) {
    let mut off = channel as u32 * DMA_CHANNEL_REG_SIZE;
    if controller == 1 { off += DMAC0; } else if controller == 2 { off += DMAC1; }
    unsafe { let v = read_reg(0, off + DMAC0_CONFIGURATION); write_reg(0, off + DMAC0_CONFIGURATION, v & !DMAC0_CONFIGURATION_CHANNELENABLED); }
}
pub fn dma_resume(controller: i32, channel: i32) {
    let mut off = channel as u32 * DMA_CHANNEL_REG_SIZE;
    if controller == 1 { off += DMAC0; } else if controller == 2 { off += DMAC1; }
    unsafe { let v = read_reg(0, off + DMAC0_CONFIGURATION); write_reg(0, off + DMAC0_CONFIGURATION, v | DMAC0_CONFIGURATION_CHANNELENABLED); }
}

pub fn register_commands() {
    fn cmd_dma(argv: &[String]) -> u32 {
        if argv.len() < 4 {
            crate::util::buffer_printf(&format!("Usage: {} <source> <dest> <size>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        let source = crate::util::parse_number_u32(&argv[1]);
        let dest = crate::util::parse_number_u32(&argv[2]);
        let size = crate::util::parse_number_u32(&argv[3]) as i32;
        let mut controller = 0;
        let mut channel = 0;
        let req = dma_request(DMA_MEMORY as i32, 4, 8, DMA_MEMORY as i32, 4, 8, &mut controller, &mut channel, None);
        crate::util::buffer_printf(&format!("dma_request: {}\r\n", req));
        let perf = dma_perform(source, dest, size, 0, &mut controller, &mut channel);
        crate::util::buffer_printf(&format!("dma_perform(controller: {}, channel {}): {}\r\n", controller, channel, perf));
        let fin = dma_finish(controller, channel, 500);
        crate::util::buffer_printf(&format!("dma_finish(controller: {}, channel {}): {}\r\n", controller, channel, fin));
        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "dma", description: "perform a DMA transfer", routine: cmd_dma,
    });
}
