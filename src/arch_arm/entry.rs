//! ARM reset vector, exception handlers and interrupt dispatch, ported from
//! `arch-arm/entry.sx`.
//!
//! On bare-metal ARM targets the reset/vector/exception code is emitted with
//! `global_asm!` and mirrors the original assembly. On the host the interrupt
//! dispatcher and logical relocation/BSS helpers remain available for tests
//! and simulation.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::InterruptHandler;
use crate::platforms::{active_platform, Platform};

pub const OPENIBOOT_LOAD: usize = 0x0;

pub const VIC_IRQ_STATUS: u32 = 0x000;
pub const VIC_ADDRESS: u32 = 0xF00;
pub const VIC_INTERRUPT_SEPARATOR: u32 = 0x20;
pub const EDGEIC: u32 = 0x38E0_2000;
pub const EDGEIC_LOW_STATUS: u32 = 0x8;
pub const EDGEIC_HIGH_STATUS: u32 = 0xC;

#[no_mangle]
pub extern "C" fn openiboot_entry() -> ! {
    crate::openiboot::openiboot_start();
    loop {}
}

/// Relocation helper used by the ARM reset path.
pub unsafe fn relocate(src: *const u32, dst: *mut u32, words: usize) {
    for i in 0..words {
        *dst.add(i) = *src.add(i);
    }
}

pub fn clear_bss(start: *mut u32, end: *mut u32) {
    let mut p = start;
    while p < end {
        unsafe {
            *p = 0;
        }
        p = unsafe { p.add(1) };
    }
}

fn vic_info() -> (u32, u32, u32, u32, u32) {
    match active_platform() {
        Platform::S5l8900 | Platform::S5l8720 => (
            0x38E0_0000,
            0x38E0_1000,
            0,
            0,
            0x40,
        ),
        Platform::S5l8920 => (
            0xBF20_0000,
            0xBF21_0000,
            0xBF22_0000,
            0,
            0x80,
        ),
        Platform::A4 => (
            0xBF20_0000,
            0xBF21_0000,
            0xBF22_0000,
            0xBF23_0000,
            0x80,
        ),
    }
}

unsafe fn find_active_vic() -> Option<u32> {
    let (vic0, vic1, vic2, vic3, _) = vic_info();
    if read_reg(vic0, VIC_IRQ_STATUS) != 0 {
        return Some(vic0);
    }
    match active_platform() {
        Platform::S5l8900 | Platform::S5l8720 => {
            if read_reg(vic1, VIC_IRQ_STATUS) != 0 {
                Some(vic1)
            } else {
                None
            }
        }
        Platform::S5l8920 => {
            if read_reg(vic1, VIC_IRQ_STATUS) != 0 {
                Some(vic1)
            } else if read_reg(vic2, VIC_IRQ_STATUS) != 0 {
                Some(vic2)
            } else {
                None
            }
        }
        Platform::A4 => {
            if read_reg(vic1, VIC_IRQ_STATUS) != 0 {
                Some(vic1)
            } else if read_reg(vic2, VIC_IRQ_STATUS) != 0 {
                Some(vic2)
            } else if read_reg(vic3, VIC_IRQ_STATUS) != 0 {
                Some(vic3)
            } else {
                None
            }
        }
    }
}

unsafe fn table_entry(irq: u32) -> Option<InterruptHandler> {
    if irq < 0x80 {
        let table = core::ptr::addr_of!(crate::platforms::InterruptHandlerTable);
        Some(core::ptr::read_volatile((*table).as_ptr().add(irq as usize)))
    } else {
        None
    }
}

/// Port of the original Thumb `HandleIRQ` routine.
#[no_mangle]
pub extern "C" fn HandleIRQ() {
    unsafe {
        let vic = match find_active_vic() {
            Some(v) => v,
            None => return,
        };
        let irq = read_reg(vic, VIC_ADDRESS);
        let (_, _, _, _, max) = vic_info();

        // Match the original `CMP R2, #VIC_MaxInterrupt; BHI direct` boundary:
        // only values strictly greater than VIC_MaxInterrupt are direct ISR
        // addresses; equality falls through to the handler table lookup.
        if irq <= max {
            let handler = table_entry(irq);
            if let Some(h) = handler {
                if h.use_edge_ic != 0 {
                    let (offset, bit) = if irq > VIC_INTERRUPT_SEPARATOR {
                        (EDGEIC_HIGH_STATUS, 1u32.wrapping_shl(irq - VIC_INTERRUPT_SEPARATOR))
                    } else {
                        (EDGEIC_LOW_STATUS, 1u32.wrapping_shl(irq))
                    };
                    write_reg(EDGEIC, offset, bit);
                }
                if let Some(service) = h.handler() {
                    let prev = crate::tasks::CurrentRunning;
                    crate::tasks::IRQBackupTask = prev;
                    crate::tasks::CurrentRunning = crate::tasks::IRQTask;
                    service(h.token);
                    crate::tasks::CurrentRunning = crate::tasks::IRQBackupTask;
                }
            }
        } else {
            // VICADDRESS contains an actual handler address for this path.
            if let Some(entry) = core::ptr::NonNull::new(irq as *mut ()) {
                let service: crate::platforms::types::InterruptServiceRoutine =
                    core::mem::transmute(entry.as_ptr() as usize);
                let prev = crate::tasks::CurrentRunning;
                crate::tasks::IRQBackupTask = prev;
                crate::tasks::CurrentRunning = crate::tasks::IRQTask;
                service(0);
                crate::tasks::CurrentRunning = crate::tasks::IRQBackupTask;
            }
        }

        // Writing 1 to VICADDRESS acknowledges the interrupt.
        write_reg(vic, VIC_ADDRESS, 1);
    }
}

/// Port of the original Thumb `HandleFIQ` routine.
#[no_mangle]
pub extern "C" fn HandleFIQ() {
    unsafe {
        let (vic0, vic1, _, _, _) = vic_info();
        let (status, bank_offset) = if read_reg(vic0, VIC_IRQ_STATUS) != 0 {
            (read_reg(vic0, VIC_IRQ_STATUS), 0u32)
        } else if read_reg(vic1, VIC_IRQ_STATUS) != 0 {
            (read_reg(vic1, VIC_IRQ_STATUS), VIC_INTERRUPT_SEPARATOR)
        } else {
            return;
        };
        if status == 0 {
            return;
        }
        let irq = status.trailing_zeros() + bank_offset;
        if let Some(h) = table_entry(irq) {
            if let Some(service) = h.handler() {
                service(h.token);
            }
        }
    }
}

#[cfg(target_arch = "arm")]
const ENTRY_PLATFORM_CODE: u32 = match active_platform() {
    Platform::S5l8900 => 0,
    Platform::S5l8720 => 1,
    Platform::S5l8920 => 2,
    Platform::A4 => 3,
};

#[cfg(target_arch = "arm")]
const ENTRY_GENERAL_STACK: u32 = match active_platform() {
    Platform::S5l8900 | Platform::S5l8720 => 0x0FFF_BFFC,
    Platform::S5l8920 => 0x4FFF_7FFC,
    Platform::A4 => match crate::platforms::active_device() {
        crate::platforms::Device::IPhone4 => 0x5FFF_7FFC,
        _ => 0x4FFF_7FFC,
    },
};

#[cfg(target_arch = "arm")]
core::arch::global_asm!(
    r#"
    .section .vectors, "ax", %progbits
    .code 32
    .global _start

    .equ ArmResetDifferenceFromEntry, (ArmReset + 0x8)

_start:
    b ArmReset
    ldr pc, =ArmUndefinedHandler
    ldr pc, =ArmSyscall
    ldr pc, =ArmPrefetchAbortHandler
    ldr pc, =ArmDataAbortHandler
    ldr pc, =ArmReservedHandler
    ldr pc, =ArmIRQHandler
    ldr pc, =ArmFIQHandler

ArmReset:
    mov r0, pc
    ldr r1, =ArmReset
    add r1, r1, #0x8
    sub r0, r0, r1
    ldr r1, =_start
    cmp r0, r1
    beq ArmReset_zeroBSS

    @ Configure the MIU/peripheral remap for the active SoC.
    ldr r4, ={platform}
    cmp r4, #1
    bhi ArmReset_miu_a8

    @ ARM11: map the 128 MB peripheral port at 0x38000000.
    mov r1, #0x38000000
    add r1, r1, #0x12
    mcr p15, 0, r1, c15, c2, 4

    cmp r4, #0
    bne ArmReset_miu_8720
    mov r1, #0x38000000
    add r1, r1, #0x00100000
    b ArmReset_miu_arm11_common
ArmReset_miu_8720:
    ldr r1, =0x3E00000C
ArmReset_miu_arm11_common:
    ldr r2, [r1]
    bic r2, r2, #0x7
    orr r2, r2, #1
    str r2, [r1]
    b ArmReset_relocate_start

ArmReset_miu_a8:
    cmp r4, #2
    bne ArmReset_miu_a4
    ldr r1, =0xBF100000
    b ArmReset_miu_a8_common
ArmReset_miu_a4:
    ldr r1, =0xBFC00000
ArmReset_miu_a8_common:
    ldr r2, [r1]
    bic r2, r2, #3
    orr r2, r2, #2
    str r2, [r1]

ArmReset_relocate_start:
    ldr r1, =_start
    ldr r2, =OpenIBootEnd
ArmReset_relocate:
    ldr r3, [r0], #4
    subs r2, r2, #4
    str r3, [r1], #4
    bne ArmReset_relocate

    mov r0, #0
    cmp r4, #1
    bls ArmReset_clean_arm11
    @ ARM_A8 cache cleaning loop.
    mov r2, #0x2000
ArmReset_clean_a8_1:
    sub r2, r2, #0x40
    mov r1, #0
ArmReset_clean_a8_2:
    subs r1, r1, #0x40000000
    orr r0, r1, r2
    mcr p15, 0, r0, c7, c10, 2
    bne ArmReset_clean_a8_2
    cmp r2, #0
    bne ArmReset_clean_a8_1
    mov r0, #0
    b ArmReset_clean_done
ArmReset_clean_arm11:
    mcr p15, 0, r0, c7, c10
ArmReset_clean_done:
    mcr p15, 0, r0, c7, c10, 4
    mcr p15, 0, r0, c7, c5
    ldr r1, =_start
    bx r1

ArmReset_zeroBSS:
    ldr r0, =OpenIBootEnd
    ldr r1, =_end
    mov r2, #0
ArmReset_zeroBSS_loop:
    cmp r0, r1
    strlt r2, [r0], #4
    blt ArmReset_zeroBSS_loop

    mrs r0, cpsr
    bic r0, r0, #0x1F

    orr r1, r0, #0x12
    msr cpsr_c, r1
    ldr sp, =ExceptionStack

    orr r1, r0, #0x11
    msr cpsr_c, r1
    ldr sp, =ExceptionStack

    orr r1, r0, #0x17
    msr cpsr_c, r1
    ldr sp, =ExceptionStack

    orr r1, r0, #0x1B
    msr cpsr_c, r1
    ldr sp, =ExceptionStack

    orr r1, r0, #0x13
    msr cpsr_c, r1
    ldr sp, ={general_stack}

    ldr r0, =OpenIBootStart
    mov lr, pc
    bx r0

ArmReset_loopForever:
    b ArmReset_loopForever

DebugReboot:
    ldr r4, ={platform}
    cmp r4, #0
    beq DebugReboot_8900
    cmp r4, #1
    beq DebugReboot_8720
    cmp r4, #2
    beq DebugReboot_8920

    @ CONFIG_A4 debug reboot sequence.
    ldr r1, =0xBF10202C
    ldr r3, =0xBF102024
    movs r0, #0
    movs r2, #1
    str r0, [r1]
    str r2, [r3]
    ldr r2, =0xBF102020
    mov r3, #0x80000000
    str r3, [r2]
    movs r3, #4
    str r3, [r1]
    str r0, [r2]
    b DebugReboot

DebugReboot_8900:
    mov r1, #0x3E000000
    add r1, r1, #0x00300000
    mov r0, #0x100000
    str r0, [r1]
    b DebugReboot

DebugReboot_8720:
    mov r1, #0x3C800000
    mov r0, #0x100000
    str r0, [r1]
    b DebugReboot

DebugReboot_8920:
    ldr r1, =0xBF10021C
    ldr r3, =0xBF100214
    movs r0, #0
    movs r2, #1
    str r0, [r1]
    str r2, [r3]
    ldr r2, =0xBF100210
    mov r3, #0x80000000
    str r3, [r2]
    movs r3, #4
    str r3, [r1]
    str r0, [r2]
    b DebugReboot

    .code 32
ArmIRQHandler:
    sub lr, lr, #4
    stmfd sp!, {{r0-r3, r12, lr}}
    blx ThumbIRQHandler
    ldmfd sp!, {{r0-r3, r12, pc}}^
    b ArmReset

ArmFIQHandler:
    sub lr, lr, #4
    stmfd sp!, {{r0-r3, r12, lr}}
    blx ThumbFIQHandler
    ldmfd sp!, {{r0-r3, r12, pc}}^

    .code 16
    .thumb_func
ThumbIRQHandler:
    push {{lr}}
    ldr r3, =IncrementCriticalLock
    blx r3
    ldr r3, =HandleIRQ
    blx r3
    ldr r3, =DecrementCriticalLock
    blx r3
    pop {{pc}}

    .thumb_func
ThumbFIQHandler:
    push {{lr}}
    ldr r3, =IncrementCriticalLock
    blx r3
    ldr r3, =HandleFIQ
    blx r3
    ldr r3, =DecrementCriticalLock
    blx r3
    pop {{pc}}

    .code 32
ArmUndefinedHandler:
    stmfd sp!, {{r0-r12, lr}}
    mov r0, sp
    blx ThumbUndefinedHandler
    ldmfd sp!, {{r0-r12, pc}}^

ArmSyscall:
    stmfd sp!, {{r0-r12, lr}}
    mrs r0, spsr
    stmfd sp!, {{r0}}
    mov r0, sp
    blx ThumbSyscall
    ldmfd sp!, {{r0}}
    msr spsr_cf, r0
    ldmfd sp!, {{r0-r12, pc}}^

ArmPrefetchAbortHandler:
    sub lr, lr, #4
    stmfd sp!, {{r0-r12, lr}}
    mrs r0, spsr
    stmfd sp!, {{r0}}
    mov r0, sp
    blx ThumbPrefetchAbortHandler
    ldmfd sp!, {{r0}}
    msr spsr_cf, r0
    ldmfd sp!, {{r0-r12, pc}}^

ArmDataAbortHandler:
    sub lr, lr, #8
    stmfd sp!, {{r0-r12, lr}}
    mrs r0, spsr
    stmfd sp!, {{r0}}
    mov r0, sp
    blx ThumbDataAbortHandler
    ldmfd sp!, {{r0}}
    msr spsr_cf, r0
    ldmfd sp!, {{r0-r12, pc}}^

ArmReservedHandler:
    stmfd sp!, {{r0-r12, lr}}
    mov r0, sp
    blx ThumbReservedHandler
    ldmfd sp!, {{r0-r12, pc}}^

    .code 16
    .thumb_func
ThumbUndefinedHandler:
    bl panic
    bx lr

    .thumb_func
ThumbSyscall:
    bl panic
    bx lr

    .thumb_func
ThumbPrefetchAbortHandler:
    bl panic
    bx lr

    .thumb_func
ThumbDataAbortHandler:
    bl panic
    bx lr

    .thumb_func
ThumbReservedHandler:
    bl panic
    bx lr

    .thumb_func
panic:
    b panic

    .data
    .align 2
    .global ExceptionStackEnd
    .global ExceptionStack
ExceptionStackEnd:
    .space 0x800
ExceptionStack:

"#,
    platform = const ENTRY_PLATFORM_CODE,
    general_stack = const ENTRY_GENERAL_STACK
);
