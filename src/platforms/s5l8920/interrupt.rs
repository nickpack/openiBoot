//! Port of `plat-s5l8920/interrupt.c`.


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
        for vic in [VIC0, VIC1, VIC2] {
            write_reg(vic, VICINTENCLEAR, 0xFFFF_FFFF);
            write_reg(vic, VICINTENABLE, 0);
            write_reg(vic, VICINTSELECT, 0);
            write_reg(vic, VICSWPRIORITYMASK, 0xffff);
        }
        for i in 0..VIC_INTERRUPT_SEPARATOR {
            write_reg(VIC0, VICVECTADDRS + i * 4, i);
            write_reg(VIC1, VICVECTADDRS + i * 4, VIC_INTERRUPT_SEPARATOR + i);
            write_reg(VIC2, VICVECTADDRS + i * 4, VIC_INTERRUPT_SEPARATOR * 2 + i);
        }
        for h in INTERRUPT_HANDLER_TABLE.iter_mut() {
            *h = InterruptHandler::default();
        }
    }
    0
}

pub fn interrupt_install(irq_no: i32, handler: InterruptServiceRoutine, token: u32) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT { return -1; }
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

fn vic_for(irq: u32) -> Option<(u32, u32)> {
    if irq < VIC_INTERRUPT_SEPARATOR {
        Some((VIC0, irq))
    } else if irq < VIC_INTERRUPT_SEPARATOR * 2 {
        Some((VIC1, irq - VIC_INTERRUPT_SEPARATOR))
    } else if irq < VIC_INTERRUPT_SEPARATOR * 3 {
        Some((VIC2, irq - VIC_INTERRUPT_SEPARATOR * 2))
    } else {
        None
    }
}

pub fn interrupt_enable(irq_no: i32) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT { return -1; }
    if let Some((vic, bit)) = vic_for(irq_no as u32) {
        arm::enter_critical_section();
        unsafe {
            let v = read_reg(vic, VICINTENABLE);
            write_reg(vic, VICINTENABLE, v | (1 << bit));
        }
        arm::leave_critical_section();
    }
    0
}

pub fn interrupt_disable(irq_no: i32) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT { return -1; }
    if let Some((vic, bit)) = vic_for(irq_no as u32) {
        arm::enter_critical_section();
        unsafe {
            let v = read_reg(vic, VICINTENABLE);
            write_reg(vic, VICINTENABLE, v & !(1 << bit));
        }
        arm::leave_critical_section();
    }
    0
}

pub fn interrupt_set_int_type(irq_no: i32, type_: u8) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT { return -1; }
    let vic = (irq_no >> 5) as u32;
    let irq = (irq_no & 0x1F) as u32;
    arm::enter_critical_section();
    unsafe {
        let reg = VIC0 + VICINTSELECT + (vic << 16);
        let val = read_reg(0, reg);
        if type_ & 1 != 0 {
            write_reg(0, reg, val | (1 << irq));
            crate::arch_arm::asmhelpers::enable_cpu_fiq();
        } else {
            write_reg(0, reg, val & !(1 << irq));
        }
    }
    arm::leave_critical_section();
    if type_ & 2 != 0 { return -1; }
    0
}

pub fn interrupt_clear(irq_no: i32) -> i32 {
    if irq_no < 0 || irq_no as usize >= VIC_MAX_INTERRUPT { return -1; }
    if let Some((vic, bit)) = vic_for(irq_no as u32) {
        arm::enter_critical_section();
        unsafe {
            let v = read_reg(vic, VICINTENCLEAR);
            write_reg(vic, VICINTENCLEAR, v | (1 << bit));
        }
        arm::leave_critical_section();
    }
    0
}
