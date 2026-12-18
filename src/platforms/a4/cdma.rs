//! Port of `plat-a4/cdma.c`.

#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code, unused_variables, unused_assignments, static_mut_refs)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clock::clock_gate_switch;
use super::interrupt::{interrupt_enable, interrupt_install, interrupt_set_int_type};
use super::mmu::get_physical_address;
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime};
use crate::arch_arm::arm::{data_cache_operation, enter_critical_section, leave_critical_section};
use crate::platforms::mmio::{get_bits, read_reg, write_reg};
use crate::platforms::types::{DMASegmentInfo, ON};
use crate::util;
use core::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DmaAes {
    pub inverse: u32,
    pub type_: u32,
    pub key: *mut u32,
    pub data_size: u32,
    pub iv_generator: Option<fn(u32, u32, *mut u32)>,
    pub iv_parameter: u32,
}

impl Default for DmaAes {
    fn default() -> Self {
        DmaAes {
            inverse: 0,
            type_: 0,
            key: core::ptr::null_mut(),
            data_size: 0,
            iv_generator: None,
            iv_parameter: 0,
        }
    }
}

pub type dmaAES = DmaAes;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DmaAesCrypto {
    pub unkn0: *mut u32,
    pub unkn1: u32,
    pub buffer: *mut u32,
    pub size: u32,
    pub unkn4: u32,
    pub unkn5: u32,
    pub unkn6: u32,
    pub unkn7: u32,
    pub unkn8: u32,
    pub unkn9: u32,
    pub unkn10: u32,
    pub unkn11: u32,
    pub unkn12: u32,
    pub unkn13: u32,
    pub unkn14: u32,
    pub unkn15: u32,
}

pub type dmaAES_CRYPTO = DmaAesCrypto;

#[derive(Clone, Copy)]
struct SegmentBuffer {
    address: u32,
    value: u32,
    offset: u32,
    length: u32,
    iv: [u32; 4],
}

impl Default for SegmentBuffer {
    fn default() -> Self {
        SegmentBuffer {
            address: 0,
            value: 0,
            offset: 0,
            length: 0,
            iv: [0; 4],
        }
    }
}

#[derive(Clone, Copy)]
struct DmaTxRxInfo {
    unkn0: u8,
    unkn1: u8,
    unkn2: u8,
    unkn3: u8,
    unkn4: u32,
}

const DMA_TX_RX: [DmaTxRxInfo; 8] = [
    DmaTxRxInfo { unkn0: 3, unkn1: 4, unkn2: 0, unkn3: 0, unkn4: 0x8000_0020 },
    DmaTxRxInfo { unkn0: 3, unkn1: 4, unkn2: 0, unkn3: 1, unkn4: 0x8000_00A0 },
    DmaTxRxInfo { unkn0: 3, unkn1: 4, unkn2: 0, unkn3: 1, unkn4: 0x8000_00A4 },
    DmaTxRxInfo { unkn0: 5, unkn1: 8, unkn2: 1, unkn3: 0, unkn4: 0x8100_0020 },
    DmaTxRxInfo { unkn0: 5, unkn1: 8, unkn2: 1, unkn3: 1, unkn4: 0x8120_0014 },
    DmaTxRxInfo { unkn0: 5, unkn1: 8, unkn2: 1, unkn3: 2, unkn4: 0x8120_0018 },
    DmaTxRxInfo { unkn0: 5, unkn1: 8, unkn2: 1, unkn3: 3, unkn4: 0x8130_0014 },
    DmaTxRxInfo { unkn0: 5, unkn1: 8, unkn2: 1, unkn3: 4, unkn4: 0x8130_0018 },
];

#[derive(Clone, Copy)]
struct DmaInfo {
    signalled: u32,
    txrx_register: u32,
    unk_separator: u32,
    segment_buffer: *mut SegmentBuffer,
    dma_segment_number: u32,
    unsegmented_size: u32,
    segments_info: *mut DMASegmentInfo,
    segment_offset: u32,
    previous_segment_offset: u32,
    previous_dma_segment_number: u32,
    previous_unsegmented_size: u32,
    handler: Option<fn(i32)>,
    channel: i32,
    data_size: u32,
    dma_aes_info: *mut DmaAes,
    dma_aes_channel: u32,
    current_segment: u32,
    irq_state: u32,
}

impl Default for DmaInfo {
    fn default() -> Self {
        DmaInfo {
            signalled: 0,
            txrx_register: 0,
            unk_separator: 0,
            segment_buffer: core::ptr::null_mut(),
            dma_segment_number: 0,
            unsegmented_size: 0,
            segments_info: core::ptr::null_mut(),
            segment_offset: 0,
            previous_segment_offset: 0,
            previous_dma_segment_number: 0,
            previous_unsegmented_size: 0,
            handler: None,
            channel: 0,
            data_size: 0,
            dma_aes_info: core::ptr::null_mut(),
            dma_aes_channel: 0,
            current_segment: 0,
            irq_state: 0,
        }
    }
}

static mut DMA_INFO: [DmaInfo; 32] = [DmaInfo {
    signalled: 0,
    txrx_register: 0,
    unk_separator: 0,
    segment_buffer: core::ptr::null_mut(),
    dma_segment_number: 0,
    unsegmented_size: 0,
    segments_info: core::ptr::null_mut(),
    segment_offset: 0,
    previous_segment_offset: 0,
    previous_dma_segment_number: 0,
    previous_unsegmented_size: 0,
    handler: None,
    channel: 0,
    data_size: 0,
    dma_aes_info: core::ptr::null_mut(),
    dma_aes_channel: 0,
    current_segment: 0,
    irq_state: 0,
}; 32];

static DMA_AES_CHANNEL_USED: AtomicU32 = AtomicU32::new(0);
static mut AES_CRYPTO: *mut DmaAesCrypto = core::ptr::null_mut();

pub fn dma_setup() -> i32 {
    clock_gate_switch(0x14, ON);
    0
}

pub fn dma_channel_activate(channel: i32, activate: u32) -> i32 {
    let mut channel_reg = channel;
    if channel < 0 {
        channel_reg += 31;
    }
    channel_reg = (channel_reg >> 5) << 2;
    let shift = ((channel as i8 as i32 % 32) & 31) as u32;
    let cmask = 1u32 << shift;
    let status = unsafe {
        read_reg(
            DMA,
            (DMA_STATUS + channel_reg as u32).wrapping_add(0),
        ) & cmask
    };
    if status != activate {
        if activate != 0 {
            unsafe {
                write_reg(DMA, channel_reg as u32, cmask);
            }
        } else {
            unsafe {
                write_reg(DMA, (DMA_OFF + channel_reg as u32).wrapping_add(0), cmask);
            }
        }
    }
    status as i32
}

pub fn dma_init_channel(
    direction: u8,
    channel: u32,
    segments_info: *mut DMASegmentInfo,
    txrx_register: u32,
    size: u32,
    setting1_index: u32,
    setting2_index: u32,
    handler: Option<fn(i32)>,
) -> i32 {
    if channel >= 32 {
        return -1;
    }
    dma_channel_activate(channel as i32, 1);
    unsafe {
        let dma = &mut DMA_INFO[channel as usize];
        if dma.signalled == 0 {
            let layout = core::alloc::Layout::from_size_align(
                32 * core::mem::size_of::<SegmentBuffer>(),
                0x20,
            )
            .unwrap();
            let ptr = crate::alloc::alloc::alloc_zeroed(layout) as *mut SegmentBuffer;
            if ptr.is_null() {
                util::system_panic("CDMA: can't allocate command chain\r\n");
            }
            dma.segment_buffer = ptr;
            for i in 0..31 {
                let next = ptr.add(i + 1);
                (*ptr.add(i)).address = get_physical_address(next as u32);
            }
            dma.signalled = 1;
            dma.txrx_register = 0;
            dma.unk_separator = 0;

            let irq = DMA_CHANNEL_INTERRUPT_BASE as i32 + channel as i32;
            interrupt_set_int_type(irq, 0);
            interrupt_install(irq, dma_irq_handler, channel);
            interrupt_enable(irq);
        }

        dma.irq_state = 0;

        if txrx_register != dma.txrx_register {
            for i in 0..8usize {
                if txrx_register == DMA_TX_RX[i].unkn4 {
                    dma.txrx_register = txrx_register;
                    dma.unk_separator = ((DMA_TX_RX[i].unkn3 & 0x3F) as u32) << 16;
                    break;
                } else if i == 7 {
                    return -1;
                }
            }
        }

        dma.dma_segment_number = 0;
        dma.segments_info = segments_info;
        dma.segment_offset = 0;
        dma.data_size = size;
        dma.unsegmented_size = size;
        dma.handler = handler;
        dma.channel = channel as i32;

        let setting1: u8 = match setting1_index {
            1 => 0 << 2,
            2 => 1 << 2,
            4 => 2 << 2,
            _ => return -1,
        };
        let setting2: u8 = match setting2_index {
            1 => 0 << 4,
            2 => 1 << 4,
            4 => 2 << 4,
            8 => 3 << 4,
            16 => 4 << 4,
            32 => 5 << 4,
            _ => return -1,
        };

        let channel_reg = channel << 12;
        write_reg(DMA, channel_reg, 2);

        let direction_setting: u32 = if direction == 1 { 1 << 1 } else { 0 };
        write_reg(
            DMA,
            channel_reg + DMA_SETTINGS,
            dma.unk_separator
                | setting1 as u32
                | setting2 as u32
                | direction_setting,
        );
        write_reg(DMA, channel_reg + DMA_TXRX_REGISTER, txrx_register);
        write_reg(DMA, channel_reg + DMA_SIZE, size);

        if !dma.dma_aes_info.is_null() {
            dma.current_segment = 0;
        }

        dma_continue_async(channel as i32);
    }
    0
}

pub fn dma_continue_async(channel: i32) {
    if channel < 0 || channel >= 32 {
        return;
    }
    unsafe {
        let dma = &mut DMA_INFO[channel as usize];
        if dma.unsegmented_size == 0 {
            util::system_panic("CDMA: ASSERT FAILED\r\n");
        }

        dma.previous_unsegmented_size = dma.unsegmented_size;
        dma.previous_dma_segment_number = dma.dma_segment_number;
        dma.previous_segment_offset = dma.segment_offset;
        let mut segment_id: u8 = 0;

        if !dma.dma_aes_info.is_null() {
            while segment_id < 28 {
                if dma.unsegmented_size == 0 {
                    break;
                }

                (*dma.segment_buffer.add(segment_id as usize)).value = 2;
                if let Some(gen) = (*dma.dma_aes_info).iv_generator {
                    gen(
                        (*dma.dma_aes_info).iv_parameter,
                        dma.current_segment,
                        (*dma.segment_buffer.add(segment_id as usize)).iv.as_mut_ptr(),
                    );
                }
                segment_id = segment_id.wrapping_add(1);
                dma.current_segment = dma.current_segment.wrapping_add(1);
                let mut segment_length: u32 = 0;

                let encrypted_segment_offset_end = (*dma.dma_aes_info).data_size;
                let mut encrypted_segment_offset: u32 = 0;
                while encrypted_segment_offset < encrypted_segment_offset_end {
                    if encrypted_segment_offset >= encrypted_segment_offset_end {
                        break;
                    }

                    let seg = &*dma
                        .segments_info
                        .add(dma.dma_segment_number as usize);
                    segment_length = seg.size.wrapping_sub(dma.segment_offset);
                    if encrypted_segment_offset.wrapping_add(segment_length)
                        > encrypted_segment_offset_end
                    {
                        segment_length = encrypted_segment_offset_end - encrypted_segment_offset;
                    }

                    let value = if encrypted_segment_offset == 0 {
                        0x30003
                    } else {
                        0x10003
                    };

                    if (segment_id as usize) < 32 {
                        let sb = &mut *dma.segment_buffer.add(segment_id as usize);
                        sb.value = value;
                        sb.offset = seg.ptr.wrapping_add(dma.segment_offset);
                        sb.length = segment_length;
                    }

                    if segment_length == 0 {
                        util::system_panic(&format!(
                            "Caught trying to generate zero-length cdma segment on channel {}, irqState: {}\r\n",
                            channel, dma.irq_state
                        ));
                    }

                    dma.segment_offset = dma.segment_offset.wrapping_add(segment_length);

                    let seg = &*dma
                        .segments_info
                        .add(dma.dma_segment_number as usize);
                    if dma.segment_offset >= seg.size {
                        dma.dma_segment_number = dma.dma_segment_number.wrapping_add(1);
                        dma.segment_offset = 0;
                    }

                    segment_id = segment_id.wrapping_add(1);
                    encrypted_segment_offset =
                        encrypted_segment_offset.wrapping_add(segment_length);
                }

                dma.unsegmented_size =
                    dma.unsegmented_size.wrapping_sub(encrypted_segment_offset_end);
            }

            if dma.unsegmented_size == 0 && segment_id > 0 {
                if ((segment_id - 1) as usize) < 32 {
                    (*dma.segment_buffer.add((segment_id - 1) as usize)).value |= 0x100;
                }
            }

            if (segment_id as usize) < 32 {
                (*dma.segment_buffer.add(segment_id as usize)).value = 0;
            }
        } else {
            for _ in 0..31 {
                let seg = &*dma
                    .segments_info
                    .add(dma.dma_segment_number as usize);
                let segment_length: u32 = seg.size.wrapping_sub(dma.segment_offset);

                if (segment_id as usize) < 32 {
                    let sb = &mut *dma.segment_buffer.add(segment_id as usize);
                    sb.value = 3;
                    sb.offset = seg.ptr.wrapping_add(dma.segment_offset);
                    sb.length = segment_length;
                }

                if segment_length == 0 {
                    util::system_panic(&format!(
                        "Caught trying to generate zero-length cdma segment on channel {}, irqState: {}\r\n",
                        channel, dma.irq_state
                    ));
                }

                dma.segment_offset = 0;

                if segment_length >= dma.unsegmented_size {
                    if (segment_id as usize) < 32 {
                        (*dma.segment_buffer.add(segment_id as usize)).value |= 0x100;
                    }
                    dma.unsegmented_size = 0;
                    break;
                }

                dma.unsegmented_size = dma.unsegmented_size.wrapping_sub(segment_length);
                dma.dma_segment_number = dma.dma_segment_number.wrapping_add(1);
                segment_id = segment_id.wrapping_add(1);
            }

            if segment_id == 31 {
                (*dma.segment_buffer.add(31)).value = 0;
            } else if ((segment_id + 1) as usize) < 32 {
                (*dma.segment_buffer.add((segment_id + 1) as usize)).value = 0;
            }
        }

        data_cache_operation(
            1,
            dma.segment_buffer as u32,
            32 * (segment_id as u32 + 2),
        );

        let channel_reg = (channel as u32) << 12;
        write_reg(
            DMA,
            channel_reg + 0x14,
            get_physical_address(dma.segment_buffer as u32),
        );

        let mut value = 0x001C_0009u32;
        if !dma.dma_aes_info.is_null() {
            value |= (dma.dma_aes_channel & 0xFF) << 8;
        }
        write_reg(DMA, channel_reg, value);
    }
}

pub fn dma_set_aes(channel: i32, dma_aes_info: *mut DmaAes) -> i32 {
    if channel < 0 || channel >= 32 {
        return -1;
    }
    unsafe {
        let dma = &mut DMA_INFO[channel as usize];
        dma.dma_aes_info = dma_aes_info;
        if dma_aes_info.is_null() {
            return 0;
        }

        let activation = dma_channel_activate(channel, 1);

        if dma.dma_aes_channel == 0 {
            enter_critical_section();
            for i in 2..9u32 {
                if DMA_AES_CHANNEL_USED.load(Ordering::Relaxed) & (1 << i) != 0 {
                    continue;
                }
                DMA_AES_CHANNEL_USED.fetch_or(1 << i, Ordering::Relaxed);
                dma.dma_aes_channel = i;
                break;
            }
            leave_critical_section();

            if dma.dma_aes_channel == 0 {
                let used = DMA_AES_CHANNEL_USED.load(Ordering::Relaxed);
                util::system_panic(&format!(
                    "CDMA: no AES filter contexts: 0x{:08x}\r\n",
                    used
                ));
            }
        }

        let dma_aes_channel_reg = dma.dma_aes_channel << 12;
        let info = &*dma_aes_info;
        let mut value: u32 = ((channel as u32) & 0xFF) << 8;

        if info.inverse & 0xF != 0 {
            value |= 0x20000;
        } else {
            value |= 0x30000;
        }

        let key_bits = get_bits(info.type_, 28, 4);
        match key_bits {
            2 => value |= 0x80000,
            1 => value |= 0x40000,
            0 => {}
            _ => return -1,
        }

        if (info.type_ & 0xFFF) == 0 {
            let key_words = match key_bits {
                2 => 8usize,
                1 => 6usize,
                0 => 4usize,
                _ => return -1,
            };
            for n in (0..key_words).rev() {
                let key_val = if info.key.is_null() {
                    0
                } else {
                    *info.key.add(n)
                };
                write_reg(
                    DMA,
                    DMA_AES + DMA_AES_KEY_0 + 4 * n as u32 + dma_aes_channel_reg,
                    key_val,
                );
            }
            value |= 0x100000;
        } else if (info.type_ & 0xFFF) == 512 {
            value |= 0x200000;
        } else if (info.type_ & 0xFFF) == 513 {
            value |= 0x400000;
        } else if (info.type_ & 0xFFF) != 256 {
            return -1;
        }

        write_reg(DMA, dma_aes_channel_reg + DMA_AES, value);
        dma_channel_activate(channel, activation as u32);
    }
    0
}

pub fn dma_cancel(channel: i32) -> i32 {
    if channel < 0 || channel >= 32 {
        return channel;
    }
    let start_time = timer_get_system_microtime();
    unsafe {
        let dma = &mut DMA_INFO[channel as usize];
        if dma.signalled == 0 {
            return channel;
        }

        dma_channel_activate(channel, 1);

        let channel_reg = (channel as u32) << 12;
        if get_bits(read_reg(DMA, channel_reg), 16, 2) == 1 {
            write_reg(DMA, channel_reg, 2);

            while get_bits(read_reg(DMA, channel_reg), 16, 2) == 1 {
                if has_elapsed(start_time, 10000) != 0 {
                    util::system_panic(&format!(
                        "CDMA: channel {} timeout during abort\r\n",
                        channel
                    ));
                }
            }
        }

        dma.signalled = 1;
        dma_set_aes(channel, core::ptr::null_mut());

        dma_channel_activate(channel, 0)
    }
}

pub fn dma_irq_handler(token: u32) {
    let channel = token as i32;
    if channel < 0 || channel >= 32 {
        return;
    }
    let channel_reg = (channel as u32) << 12;
    unsafe {
        let dma = &mut DMA_INFO[channel as usize];

        let _ = read_reg(DMA, channel_reg);

        if read_reg(DMA, channel_reg) & 0x40000 != 0 {
            util::system_panic(&format!(
                "CDMA: channel {} error interrupt\r\n",
                channel
            ));
        }

        if read_reg(DMA, channel_reg) & 0x100000 != 0 {
            util::system_panic(&format!("CDMA: channel {} spurious CIR\r\n", channel));
        }

        write_reg(DMA, channel_reg, 0x80000);

        if dma.unsegmented_size != 0 || read_reg(DMA, channel_reg + DMA_SIZE) != 0 {
            if read_reg(DMA, channel_reg) & 0x30000 != 0 {
                let _ = read_reg(DMA, channel_reg);
                dma.unsegmented_size = read_reg(DMA, channel_reg + DMA_SIZE)
                    .wrapping_add(dma.unsegmented_size);
                let mut whole_segment =
                    dma.previous_unsegmented_size.wrapping_sub(dma.unsegmented_size);

                let mut segment_id: u8 = 0;
                while segment_id < 32 {
                    let current_segment = if dma.segments_info.is_null() {
                        0
                    } else {
                        (*dma
                            .segments_info
                            .add((dma.previous_dma_segment_number + segment_id as u32) as usize))
                        .size
                        .wrapping_sub(dma.previous_segment_offset)
                    };
                    if whole_segment <= current_segment {
                        break;
                    }
                    whole_segment = whole_segment.wrapping_sub(current_segment);
                    dma.previous_segment_offset = 0;
                    segment_id = segment_id.wrapping_add(1);
                }

                dma.dma_segment_number = segment_id as u32 + dma.previous_dma_segment_number;
                dma.segment_offset = dma.previous_segment_offset.wrapping_add(whole_segment);
                dma.irq_state = 1;
            } else {
                dma.irq_state = 2;
            }
            dma_continue_async(channel);
        } else {
            dma.signalled = 1;
            dma_set_aes(channel, core::ptr::null_mut());

            dma_channel_activate(channel, 0);

            if let Some(h) = dma.handler {
                h(dma.channel);
            }
        }
    }
}

pub fn aes_hw_crypto_operation(
    arg0: u32,
    channel: u32,
    buffer: *mut u32,
    arg3: u32,
    size: u32,
    arg5: u32,
    arg6: u32,
    arg7: u32,
) -> u32 {
    if channel >= 3 || unsafe { AES_CRYPTO.is_null() } {
        return u32::MAX;
    }
    unsafe {
        let channel_reg = channel << 12;
        write_reg(DMA, channel_reg, 2);

        let crypto = &mut *AES_CRYPTO.add(channel as usize);
        crypto.buffer = buffer;
        crypto.unkn0 = &mut crypto.unkn8 as *mut u32;
        crypto.unkn1 = if arg7 != 0 { 0x30103 } else { 0x103 };
        crypto.size = size;
        crypto.unkn9 = 0;

        let unkn0;
        if arg0 != 0 {
            let mut value: u32 = 0;
            match arg5 {
                1 => value |= 0 << 2,
                2 => value |= 1 << 2,
                4 => value |= 2 << 2,
                _ => return u32::MAX,
            }
            match arg6 {
                1 => value |= 0 << 4,
                2 => value |= 1 << 4,
                4 => value |= 2 << 4,
                8 => value |= 3 << 4,
                16 => value |= 4 << 4,
                32 => value |= 5 << 4,
                _ => return u32::MAX,
            }
            if arg0 == 1 {
                value |= 2;
            }
            unkn0 = 0;
            write_reg(DMA, channel_reg + DMA_SETTINGS, value);
            write_reg(DMA, channel_reg + DMA_TXRX_REGISTER, arg3);
        } else {
            unkn0 = 128;
        }

        data_cache_operation(1, crypto as *mut DmaAesCrypto as u32, 0x20);
        write_reg(DMA, channel_reg + DMA_SIZE, size);
        write_reg(
            DMA,
            channel_reg + 0x14,
            crypto as *mut DmaAesCrypto as u32,
        );
        write_reg(
            DMA,
            channel_reg,
            unkn0 | (arg7 << 8) | 0x1C_0000,
        );
    }
    0
}

pub fn wait_for_dma_channel(channel: u32) {
    let channel_reg = channel << 12;
    while get_bits(unsafe { read_reg(DMA, channel_reg) }, 16, 2) == 1 {
        crate::tasks::task_yield();
    }
}

pub fn aes_hw_crypto_cmd(
    encrypt: u32,
    in_buf: *mut u32,
    out_buf: *mut u32,
    size: u32,
    type_: u32,
    key: *mut u32,
    iv: *mut u32,
) -> u32 {
    clock_gate_switch(0x14, ON);
    dma_channel_activate(1, 1);
    dma_channel_activate(2, 1);

    let channel = 1u32;
    let channel_reg = channel << 12;
    let mut value: u32 = (channel & 0xFF) << 8;

    if size & 0xF != 0 {
        util::system_panic("aes_hw_crypto_cmd: bad arguments\r\n");
    }

    if encrypt & 0xF0 != 0 {
        if encrypt & 0xF0 != 0x10 {
            util::system_panic("aes_hw_crypto_cmd: bad arguments\r\n");
        }
        value |= 1 << 17;
    }

    if encrypt & 0xF != 0 {
        if encrypt & 0xF != 1 {
            util::system_panic("aes_hw_crypto_cmd: bad arguments\r\n");
        }
    } else {
        value |= 1 << 16;
    }

    unsafe {
        if !iv.is_null() {
            for i in 0..4 {
                write_reg(0x8780_1010, (i * 4) as u32, *iv.add(i));
            }
        } else {
            for i in 0..4 {
                write_reg(0x8780_1010, (i * 4) as u32, 0);
            }
        }

        let mut key_shift: u32 = 0;
        let mut key_set: u32 = 0;
        if (type_ & 0xFFF) == 0 {
            let key_bits = get_bits(type_, 28, 4);
            match key_bits {
                2 => value |= 2 << 18,
                1 => value |= 1 << 18,
                0 => value |= 0 << 18,
                _ => util::system_panic("aes_hw_crypto_cmd: bad arguments\r\n"),
            }
            let key_words = match key_bits {
                2 => 8usize,
                1 => 6usize,
                0 => 4usize,
                _ => util::system_panic("aes_hw_crypto_cmd: bad arguments\r\n"),
            };
            for n in (0..key_words).rev() {
                let key_val = if key.is_null() { 0 } else { *key.add(n) };
                write_reg(
                    DMA,
                    DMA_AES + DMA_AES_KEY_0 + 4 * n as u32 + channel_reg,
                    key_val,
                );
            }
            key_set = 1;
        } else {
            if (type_ & 0xFFF) == 512 {
                key_shift = 1;
            } else if (type_ & 0xFFF) == 513 {
                key_shift = 0;
            } else {
                key_shift = 2;
            }
            if read_reg(DMA, DMA_AES) & (1 << key_shift) != 0 {
                return u32::MAX;
            }
        }

        if key_shift != 0 {
            value |= 1 << 19;
        }

        value |= (key_set << 20) | (key_shift << 21);
        write_reg(DMA, DMA_AES + channel_reg, value);

        if aes_hw_crypto_operation(0, 1, in_buf, 0, size, 0, 0, 1) != 0
            || aes_hw_crypto_operation(0, 2, out_buf, 0, size, 0, 0, 0) != 0
        {
            util::system_panic("aes_hw_crypto_cmd: bad arguments\r\n");
        }

        data_cache_operation(1, in_buf as u32, size);
        data_cache_operation(3, out_buf as u32, size);
        let v = read_reg(DMA, 1 << 12);
        write_reg(DMA, 1 << 12, v | 1);
        let v = read_reg(DMA, 2 << 12);
        write_reg(DMA, 2 << 12, v | 1);

        wait_for_dma_channel(1);
        wait_for_dma_channel(2);

        if key_set != 0 {
            for n in 0..8usize {
                write_reg(
                    DMA,
                    DMA_AES + channel_reg + DMA_AES_KEY_0 + 4 * n as u32,
                    0,
                );
            }
        }

        dma_channel_activate(1, 0);
        dma_channel_activate(2, 0);
    }
    0
}

pub fn aes_crypto_cmd(
    encrypt: u32,
    in_buf: *mut u8,
    out_buf: *mut u8,
    size: u32,
    type_: u32,
    key: *mut u8,
    iv: *mut u8,
) -> u32 {
    if size & 0xF != 0
        || ((type_ & 0xFFF) == 0 && key.is_null())
        || (encrypt & 0xF) > 1
    {
        util::buffer_printf("aes_crypto_cmd: bad arguments\r\n");
        return u32::MAX;
    }

    let layout = core::alloc::Layout::from_size_align(
        core::mem::size_of::<DmaAesCrypto>() * 3,
        crate::platforms::types::DMA_ALIGN as usize,
    )
    .unwrap();
    unsafe {
        let ptr = crate::alloc::alloc::alloc_zeroed(layout) as *mut DmaAesCrypto;
        if ptr.is_null() {
            util::buffer_printf("aes_crypto_cmd: out of memory\r\n");
            return u32::MAX;
        }
        AES_CRYPTO = ptr;
        let ret = aes_hw_crypto_cmd(
            encrypt,
            in_buf as *mut u32,
            out_buf as *mut u32,
            size,
            type_,
            key as *mut u32,
            iv as *mut u32,
        );
        AES_CRYPTO = core::ptr::null_mut();
        crate::alloc::alloc::dealloc(ptr as *mut u8, layout);
        if ret != 0 {
            return u32::MAX;
        }
    }
    0
}

pub fn register_commands() {
    fn cmd_cdma_aes(argv: &[String]) -> u32 {
        if argv.len() < 6 {
            util::buffer_printf(&format!(
                "Usage: {} [enc/dec] [inBuf] [outBuf] [size] [gid/uid/key] [iv]\r\n",
                argv[0]
            ));
            return crate::error::EINVAL;
        }

        let in_buf = util::parse_number_u32(&argv[2]) as *mut u32;
        let out_buf = util::parse_number_u32(&argv[3]) as *mut u32;
        let size = util::parse_number_u32(&argv[4]);

        let mut key_vec: Vec<u8> = Vec::new();
        let key_type: u32;
        if argv[5] == "gid" {
            key_type = 512 | (2 << 28);
        } else if argv[5] == "uid" {
            key_type = 513 | (2 << 28);
        } else {
            key_vec = util::hex_to_bytes(&argv[5]);
            match key_vec.len() * 8 {
                128 => key_type = 0 << 28,
                192 => key_type = 1 << 28,
                256 => key_type = 2 << 28,
                _ => {
                    util::buffer_printf(&format!(
                        "Usage: {} [enc/dec] [inBuf] [outBuf] [size] [gid/uid/key] [iv]\r\n",
                        argv[0]
                    ));
                    return 0;
                }
            }
        }
        let mut iv_vec: Vec<u8> = Vec::new();
        if argv.len() > 6 {
            iv_vec = util::hex_to_bytes(&argv[6]);
        }

        let key_ptr = if key_vec.is_empty() {
            core::ptr::null_mut()
        } else {
            key_vec.as_mut_ptr()
        };
        let iv_ptr = if iv_vec.is_empty() {
            core::ptr::null_mut()
        } else {
            iv_vec.as_mut_ptr()
        };

        if argv[1] == "enc" {
            aes_crypto_cmd(0x10, in_buf as *mut u8, out_buf as *mut u8, size, key_type, key_ptr, iv_ptr);
        } else if argv[1] == "dec" {
            aes_crypto_cmd(0x11, in_buf as *mut u8, out_buf as *mut u8, size, key_type, key_ptr, iv_ptr);
        } else {
            util::buffer_printf(&format!(
                "Usage: {} [enc/dec] [inBuf] [outBuf] [size] [gid/uid/key] [iv]\r\n",
                argv[0]
            ));
        }

        0
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "cdma_aes",
        description: "use hw crypto on a buffer",
        routine: cmd_cdma_aes,
    });
}
