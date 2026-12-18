//! Port of `plat-s5l8900/interrupt.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{InterruptHandler, InterruptServiceRoutine};
use crate::arch_arm::arm;

pub use crate::platforms::InterruptHandlerTable as INTERRUPT_HANDLER_TABLE;

pub fn interrupt_setup() -> i32 {
    unsafe {
        let id0 = 0xfff
            & (read_reg(VIC0, VICPERIPHID0)
                | (read_reg(VIC0, VICPERIPHID1) << 8)
                | (read_reg(VIC0, VICPERIPHID2) << 16)
                | (read_reg(VIC0, VICPERIPHID3) << 24));
        if id0 != 0x192 {
            return -1;
        }
        let id1 = 0xfff
            & (read_reg(VIC1, VICPERIPHID0)
                | (read_reg(VIC1, VICPERIPHID1) << 8)
                | (read_reg(VIC1, VICPERIPHID2) << 16)
                | (read_reg(VIC1, VICPERIPHID3) << 24));
        if id1 != 0x192 {
            return -1;
        }
        write_reg(EDGEIC, EDGEICCONFIG0, EDGEIC_CONFIG0RESET);
        write_reg(EDGEIC, EDGEICCONFIG1, EDGEIC_CONFIG1RESET);
        write_reg(VIC0, VICINTENCLEAR, 0xFFFF_FFFF);
        write_reg(VIC1, VICINTENCLEAR, 0xFFFF_FFFF);
        write_reg(VIC0, VICINTSELECT, 0);
        write_reg(VIC1, VICINTSELECT, 0);
        write_reg(VIC0, VICSWPRIORITYMASK, 0xffff);
        write_reg(VIC1, VICSWPRIORITYMASK, 0xffff);
        for i in 0..(VIC_INTERRUPT_SEPARATOR as u32) {
            write_reg(VIC0, VICVECTADDRS + i * 4, i);
            write_reg(VIC1, VICVECTADDRS + i * 4, VIC_INTERRUPT_SEPARATOR + i);
        }
        let table = core::ptr::addr_of_mut!(INTERRUPT_HANDLER_TABLE)
            as *mut [InterruptHandler; VIC_MAX_INTERRUPT];
        for i in 0..VIC_MAX_INTERRUPT {
            core::ptr::write((*table).as_mut_ptr().add(i), InterruptHandler::default());
        }
    }
    0
}

pub fn interrupt_install(irq_no: i32, handler: InterruptServiceRoutine, token: u32) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT {
        return -1;
    }
    arm::enter_critical_section();
    unsafe {
        let h = &mut INTERRUPT_HANDLER_TABLE[irq_no as usize];
        h.set_handler(Some(handler));
        h.token = token;
        h.use_edge_ic = 0;
    }
    arm::leave_critical_section();
    0
}

pub fn interrupt_enable(irq_no: i32) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT {
        return -1;
    }
    let irq = irq_no as u32;
    arm::enter_critical_section();
    unsafe {
        if irq < VIC_INTERRUPT_SEPARATOR {
            let v = read_reg(VIC0, VICINTENABLE);
            write_reg(VIC0, VICINTENABLE, v | (1 << irq));
        } else {
            let bit = irq - VIC_INTERRUPT_SEPARATOR;
            let v = read_reg(VIC1, VICINTENABLE);
            write_reg(VIC1, VICINTENABLE, v | (1 << bit));
        }
    }
    arm::leave_critical_section();
    0
}

pub fn interrupt_disable(irq_no: i32) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT {
        return -1;
    }
    let irq = irq_no as u32;
    arm::enter_critical_section();
    unsafe {
        if irq < VIC_INTERRUPT_SEPARATOR {
            let v = read_reg(VIC0, VICINTENABLE);
            write_reg(VIC0, VICINTENABLE, v & !(1 << irq));
        } else {
            let bit = irq - VIC_INTERRUPT_SEPARATOR;
            let v = read_reg(VIC1, VICINTENABLE);
            write_reg(VIC1, VICINTENABLE, v & !(1 << bit));
        }
    }
    arm::leave_critical_section();
    0
}
