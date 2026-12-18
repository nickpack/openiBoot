//! ARM coprocessor/cache helpers. On ARM bare-metal targets these execute
//! the original coprocessor instructions; on host builds they degrade to
//! no-ops or software state.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use core::sync::atomic::{AtomicU32, Ordering};

static CTRL: AtomicU32 = AtomicU32::new(0);
static AUX: AtomicU32 = AtomicU32::new(0);
static TTBR: AtomicU32 = AtomicU32::new(0);
static C9C012: AtomicU32 = AtomicU32::new(0);

#[cfg(target_arch = "arm")]
core::arch::global_asm!(
    r#"
    .text
    .code 32

    .global oib_mrc_p15_c1_c0_0
.global ReadControlRegisterConfigData
oib_mrc_p15_c1_c0_0:
ReadControlRegisterConfigData:
    mrc p15, 0, r0, c1, c0, 0
    bx lr

    .global oib_mcr_p15_c1_c0_0
.global WriteControlRegisterConfigData
oib_mcr_p15_c1_c0_0:
WriteControlRegisterConfigData:
    mcr p15, 0, r0, c1, c0, 0
    bx lr

    .global oib_mrc_p15_c1_c0_1
.global ReadAuxiliaryControlRegister
oib_mrc_p15_c1_c0_1:
ReadAuxiliaryControlRegister:
    mrc p15, 0, r0, c1, c0, 1
    bx lr

    .global oib_mcr_p15_c1_c0_1
.global WriteAuxiliaryControlRegister
oib_mcr_p15_c1_c0_1:
WriteAuxiliaryControlRegister:
    mcr p15, 0, r0, c1, c0, 1
    bx lr

    .global oib_mcr_p15_c3_c0_0
.global WriteDomainAccessControlRegister
oib_mcr_p15_c3_c0_0:
WriteDomainAccessControlRegister:
    mcr p15, 0, r0, c3, c0, 0
    bx lr

    .global oib_mrc_p15_c5_c0_1
.global ReadDataFaultStatusRegister
oib_mrc_p15_c5_c0_1:
ReadDataFaultStatusRegister:
    mrc p15, 0, r0, c5, c0, 1
    bx lr

    .global oib_mrc_p15_c6_c0_1
.global ReadFaultAddressRegister
oib_mrc_p15_c6_c0_1:
ReadFaultAddressRegister:
    mrc p15, 0, r0, c6, c0, 1
    bx lr

    .global oib_mcr_p15_c15_c2_4
.global WritePeripheralPortMemoryRemapRegister
oib_mcr_p15_c15_c2_4:
WritePeripheralPortMemoryRemapRegister:
    mcr p15, 0, r0, c15, c2, 4
    bx lr

    .global oib_give_full_access_cp10_cp11
.global GiveFullAccessCP10CP11
oib_give_full_access_cp10_cp11:
GiveFullAccessCP10CP11:
    mrc p15, 0, r0, c1, c0, 2
    ldr r1, =0x00F00000
    orr r0, r0, r1
    mcr p15, 0, r0, c1, c0, 2
    bx lr

    .global oib_enable_vfp
.global EnableVFP
oib_enable_vfp:
EnableVFP:
    vmrs r2, fpexc
    orr r2, r2, #0x40000000
    vmsr fpexc, r2
    bx lr

    .global oib_wfi_arm11
oib_wfi_arm11:
    mov r0, #0
    mcr p15, 0, r0, c7, c0, 4
    bx lr

    .global oib_wfi_a8
oib_wfi_a8:
    .inst 0xE320F003
    bx lr

    .global oib_mcr_p15_c2_c0_0
.global WriteTranslationTableBaseRegister0
oib_mcr_p15_c2_c0_0:
WriteTranslationTableBaseRegister0:
    mcr p15, 0, r0, c2, c0, 0
    bx lr

    .global oib_mrc_p15_c2_c0_0
.global ReadTranslationTableBaseRegister0
oib_mrc_p15_c2_c0_0:
ReadTranslationTableBaseRegister0:
    mrc p15, 0, r0, c2, c0, 0
    bx lr

    .global oib_invalidate_unified_tlb
.global InvalidateUnifiedTLBUnlockedEntries
oib_invalidate_unified_tlb:
InvalidateUnifiedTLBUnlockedEntries:
    mov r0, #0
    mcr p15, 0, r0, c8, c7
    bx lr

    .global oib_dsb
.global DataSynchronizationBarrier
oib_dsb:
DataSynchronizationBarrier:
    mov r0, #0
    mcr p15, 0, r0, c7, c10, 4
    bx lr

    .global oib_clear_instruction_cache
.global ClearCPUInstructionCache
oib_clear_instruction_cache:
ClearCPUInstructionCache:
    mov r0, #0
    mcr p15, 0, r0, c7, c5
    nop
    nop
    nop
    nop
    bx lr

    .global oib_clean_data_cache_line
.global CleanDataCacheLineMVA
oib_clean_data_cache_line:
CleanDataCacheLineMVA:
    mcr p15, 0, r0, c7, c10, 1
    bx lr

    .global oib_invalidate_data_cache_line
.global InvalidateDataCacheLineMVA
oib_invalidate_data_cache_line:
InvalidateDataCacheLineMVA:
    mcr p15, 0, r0, c7, c6, 1
    bx lr

    .global oib_clean_invalidate_data_cache_line
.global CleanAndInvalidateDataCacheLineMVA
oib_clean_invalidate_data_cache_line:
CleanAndInvalidateDataCacheLineMVA:
    mcr p15, 0, r0, c7, c14, 1
    bx lr

    .global oib_clean_data_cache_arm11
oib_clean_data_cache_arm11:
    mov r0, #0
    mcr p15, 0, r0, c7, c10
    mcr p15, 0, r0, c7, c10, 4
    bx lr

    .global oib_invalidate_data_cache_arm11
oib_invalidate_data_cache_arm11:
    mov r0, #0
    mcr p15, 0, r0, c7, c6
    bx lr

    .global oib_clean_invalidate_data_cache_arm11
oib_clean_invalidate_data_cache_arm11:
    mov r0, #0
    mcr p15, 0, r0, c7, c14
    mcr p15, 0, r0, c7, c10, 4
    bx lr

    .global oib_clean_data_cache_a8
oib_clean_data_cache_a8:
    mov r2, #0x2000
oib_clean_a8_outer:
    sub r2, r2, #0x40
    mov r1, #0
oib_clean_a8_inner:
    subs r1, r1, #0x40000000
    orr r0, r1, r2
    mcr p15, 0, r0, c7, c10, 2
    bne oib_clean_a8_inner
    cmp r2, #0
    bne oib_clean_a8_outer
    mov r0, #0
    mcr p15, 0, r0, c7, c10, 4
    bx lr

    .global oib_invalidate_data_cache_a8
oib_invalidate_data_cache_a8:
    mov r2, #0x2000
oib_inval_a8_outer:
    sub r2, r2, #0x40
    mov r1, #0
oib_inval_a8_inner:
    subs r1, r1, #0x40000000
    orr r0, r1, r2
    mcr p15, 0, r0, c7, c6, 2
    bne oib_inval_a8_inner
    cmp r2, #0
    bne oib_inval_a8_outer
    bx lr

    .global oib_clean_invalidate_data_cache_a8
oib_clean_invalidate_data_cache_a8:
    mov r2, #0x2000
oib_clean_inval_a8_outer:
    sub r2, r2, #0x40
    mov r1, #0
oib_clean_inval_a8_inner:
    subs r1, r1, #0x40000000
    orr r0, r1, r2
    mcr p15, 0, r0, c7, c14, 2
    bne oib_clean_inval_a8_inner
    cmp r2, #0
    bne oib_clean_inval_a8_outer
    mov r0, #0
    mcr p15, 0, r0, c7, c10, 4
    bx lr

    .global oib_get_c9c012
.global GetC9C012
oib_get_c9c012:
GetC9C012:
    mrc p15, 1, r0, c9, c0, 2
    bx lr

    .global oib_set_c9c012
.global SetC9C012
oib_set_c9c012:
SetC9C012:
    mcr p15, 1, r0, c9, c0, 2
    bx lr

    .global oib_enable_cpu_irq
    .global EnableCPUIRQ
oib_enable_cpu_irq:
EnableCPUIRQ:
    mrs r0, cpsr
    bic r0, r0, #0x80
    msr cpsr_c, r0
    bx lr

    .global oib_enable_cpu_fiq
    .global EnableCPUFIQ
oib_enable_cpu_fiq:
EnableCPUFIQ:
    mrs r0, cpsr
    bic r0, r0, #0x40
    msr cpsr_c, r0
    bx lr

    .global oib_disable_cpu_irq
    .global DisableCPUIRQ
oib_disable_cpu_irq:
DisableCPUIRQ:
    mrs r0, cpsr
    orr r0, r0, #0x80
    msr cpsr_c, r0
    bx lr

    .global oib_disable_cpu_fiq
    .global DisableCPUFIQ
oib_disable_cpu_fiq:
DisableCPUFIQ:
    mrs r0, cpsr
    orr r0, r0, #0x40
    msr cpsr_c, r0
    bx lr

    .global oib_call_arm
.global CallArm
oib_call_arm:
CallArm:
    bx r0

    .global oib_call_thumb
.global CallThumb
oib_call_thumb:
CallThumb:
    bx r0

    .global oib_endless_loop
.global EndlessLoop
oib_endless_loop:
EndlessLoop:
    b oib_endless_loop

    @ Original C ABI symbols from arch-arm/asmhelpers.sx.
    .code 16
    .global IncrementCriticalLock
    .thumb_func
IncrementCriticalLock:
    ldr r3, =CurrentRunning
    ldr r2, [r3]
    ldr r3, [r2, #0x18]
    adds r3, r3, #1
    str r3, [r2, #0x18]
    bx lr

    .global DecrementCriticalLock
    .thumb_func
DecrementCriticalLock:
    ldr r3, =CurrentRunning
    ldr r2, [r3]
    ldr r3, [r2, #0x18]
    subs r3, r3, #1
    str r3, [r2, #0x18]
    bx lr

    .global EnterCriticalSection
    .thumb_func
EnterCriticalSection:
    push {{lr}}
    ldr r0, =DisableCPUIRQ
    blx r0
    ldr r0, =DisableCPUFIQ
    blx r0
    ldr r1, =CurrentRunning
    ldr r2, [r1]
    ldr r0, [r2, #0x18]
    adds r0, r0, #1
    str r0, [r2, #0x18]
    pop {{pc}}

    .global LeaveCriticalSection
    .thumb_func
LeaveCriticalSection:
    push {{lr}}
    ldr r1, =CurrentRunning
    ldr r2, [r1]
    ldr r0, [r2, #0x18]
    subs r0, r0, #1
    str r0, [r2, #0x18]
    bne LeaveCriticalSection_return
    ldr r0, =EnableCPUFIQ
    blx r0
    ldr r0, =EnableCPUIRQ
    blx r0
LeaveCriticalSection_return:
    pop {{pc}}

    .code 32
    .global SwapTask
SwapTask:
    ldr r1, =CurrentRunning
    ldr r1, [r1]
    add r1, r1, #0x1c
    str r4, [r1, #0x00]
    str r5, [r1, #0x04]
    str r6, [r1, #0x08]
    str r7, [r1, #0x0c]
    str r8, [r1, #0x10]
    str r9, [r1, #0x14]
    str r10, [r1, #0x18]
    str r11, [r1, #0x1c]
    str sp, [r1, #0x20]
    str lr, [r1, #0x24]

    add r1, r0, #0x1c
    ldr r4, [r1, #0x00]
    ldr r5, [r1, #0x04]
    ldr r6, [r1, #0x08]
    ldr r7, [r1, #0x0c]
    ldr r8, [r1, #0x10]
    ldr r9, [r1, #0x14]
    ldr r10, [r1, #0x18]
    ldr r11, [r1, #0x1c]
    ldr sp, [r1, #0x20]
    ldr lr, [r1, #0x24]

    ldr r1, =CurrentRunning
    str r0, [r1]
    bx lr

    .global StartTask
StartTask:
    mov r0, r4
    mov r1, r5
    blx task_run
    ldr r3, =Reboot
    bx r3
"#
);

#[cfg(target_arch = "arm")]
extern "C" {
    fn oib_mrc_p15_c1_c0_0() -> u32;
    fn oib_mcr_p15_c1_c0_0(v: u32);
    fn oib_mrc_p15_c1_c0_1() -> u32;
    fn oib_mcr_p15_c1_c0_1(v: u32);
    fn oib_mcr_p15_c3_c0_0(v: u32);
    fn oib_mrc_p15_c5_c0_1() -> u32;
    fn oib_mrc_p15_c6_c0_1() -> u32;
    fn oib_mcr_p15_c15_c2_4(v: u32);
    fn oib_give_full_access_cp10_cp11();
    fn oib_enable_vfp();
    fn oib_wfi_arm11();
    fn oib_wfi_a8();
    fn oib_mcr_p15_c2_c0_0(v: u32);
    fn oib_mrc_p15_c2_c0_0() -> u32;
    fn oib_invalidate_unified_tlb();
    fn oib_dsb();
    fn oib_clear_instruction_cache();
    fn oib_clean_data_cache_line(mva: u32);
    fn oib_invalidate_data_cache_line(mva: u32);
    fn oib_clean_invalidate_data_cache_line(mva: u32);
    fn oib_clean_data_cache_arm11();
    fn oib_invalidate_data_cache_arm11();
    fn oib_clean_invalidate_data_cache_arm11();
    fn oib_clean_data_cache_a8();
    fn oib_invalidate_data_cache_a8();
    fn oib_clean_invalidate_data_cache_a8();
    fn oib_get_c9c012() -> u32;
    fn oib_set_c9c012(v: u32);
    fn oib_enable_cpu_irq();
    fn oib_enable_cpu_fiq();
    fn oib_disable_cpu_irq();
    fn oib_disable_cpu_fiq();
    fn oib_call_arm(addr: u32);
    fn oib_call_thumb(addr: u32);
    fn oib_endless_loop() -> !;
    fn IncrementCriticalLock();
    fn DecrementCriticalLock();
    #[allow(dead_code)] // entered/exited only from the assembly helpers
    fn EnterCriticalSection();
    #[allow(dead_code)]
    fn LeaveCriticalSection();
    fn SwapTask(td: *mut crate::tasks::TaskDescriptor);
    fn StartTask();
}

#[cfg(target_arch = "arm")]
fn is_arm_a8() -> bool {
    matches!(
        crate::platforms::active_platform(),
        crate::platforms::Platform::S5l8920 | crate::platforms::Platform::A4
    )
}

pub fn read_control_register_config_data() -> u32 {
    #[cfg(target_arch = "arm")]
    unsafe {
        return oib_mrc_p15_c1_c0_0();
    }
    #[cfg(not(target_arch = "arm"))]
    CTRL.load(Ordering::Relaxed)
}

pub fn write_control_register_config_data(v: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_mcr_p15_c1_c0_0(v);
    }
    CTRL.store(v, Ordering::Relaxed);
}

pub fn read_auxiliary_control_register() -> u32 {
    #[cfg(target_arch = "arm")]
    unsafe {
        return oib_mrc_p15_c1_c0_1();
    }
    #[cfg(not(target_arch = "arm"))]
    AUX.load(Ordering::Relaxed)
}

pub fn write_auxiliary_control_register(v: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_mcr_p15_c1_c0_1(v);
    }
    AUX.store(v, Ordering::Relaxed);
}

pub fn write_domain_access_control_register(v: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_mcr_p15_c3_c0_0(v);
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = v;
}

pub fn read_data_fault_status_register() -> u32 {
    #[cfg(target_arch = "arm")]
    unsafe {
        return oib_mrc_p15_c5_c0_1();
    }
    #[cfg(not(target_arch = "arm"))]
    0
}

pub fn read_fault_address_register() -> u32 {
    #[cfg(target_arch = "arm")]
    unsafe {
        return oib_mrc_p15_c6_c0_1();
    }
    #[cfg(not(target_arch = "arm"))]
    0
}

pub fn write_peripheral_port_memory_remap_register(v: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_mcr_p15_c15_c2_4(v);
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = v;
}

pub fn give_full_access_cp10_cp11() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_give_full_access_cp10_cp11();
    }
}

pub fn enable_vfp() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_enable_vfp();
    }
}

pub fn wait_for_interrupt() {
    #[cfg(target_arch = "arm")]
    unsafe {
        if is_arm_a8() {
            oib_wfi_a8();
        } else {
            oib_wfi_arm11();
        }
    }
}

pub fn write_translation_table_base_register0(base: *mut u8) {
    TTBR.store(base as usize as u32, Ordering::Relaxed);
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_mcr_p15_c2_c0_0(base as usize as u32);
    }
}

pub fn read_translation_table_base_register0() -> u32 {
    #[cfg(target_arch = "arm")]
    unsafe {
        return oib_mrc_p15_c2_c0_0();
    }
    #[cfg(not(target_arch = "arm"))]
    TTBR.load(Ordering::Relaxed)
}

pub fn invalidate_unified_tlb_unlocked_entries() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_invalidate_unified_tlb();
    }
}

pub fn data_synchronization_barrier() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_dsb();
    }
}

pub fn clear_cpu_instruction_cache() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_clear_instruction_cache();
    }
}

pub fn clean_data_cache_line_mva(mva: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_clean_data_cache_line(mva);
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = mva;
}

pub fn invalidate_data_cache_line_mva(mva: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_invalidate_data_cache_line(mva);
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = mva;
}

pub fn clean_and_invalidate_data_cache_line_mva(mva: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_clean_invalidate_data_cache_line(mva);
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = mva;
}

pub fn clean_cpu_data_cache() {
    #[cfg(target_arch = "arm")]
    unsafe {
        if is_arm_a8() {
            oib_clean_data_cache_a8();
        } else {
            oib_clean_data_cache_arm11();
        }
        return;
    }
    #[cfg(not(target_arch = "arm"))]
    data_synchronization_barrier();
}

pub fn invalidate_cpu_data_cache() {
    #[cfg(target_arch = "arm")]
    unsafe {
        if is_arm_a8() {
            oib_invalidate_data_cache_a8();
        } else {
            oib_invalidate_data_cache_arm11();
        }
    }
}

pub fn clean_and_invalidate_cpu_data_cache() {
    #[cfg(target_arch = "arm")]
    unsafe {
        if is_arm_a8() {
            oib_clean_invalidate_data_cache_a8();
        } else {
            oib_clean_invalidate_data_cache_arm11();
        }
        return;
    }
    #[cfg(not(target_arch = "arm"))]
    data_synchronization_barrier();
}

pub fn clear_cpu_caches() {
    clean_cpu_data_cache();
    clear_cpu_instruction_cache();
}

pub fn get_c9c012() -> u32 {
    #[cfg(target_arch = "arm")]
    unsafe {
        return oib_get_c9c012();
    }
    #[cfg(not(target_arch = "arm"))]
    C9C012.load(Ordering::Relaxed)
}

pub fn set_c9c012(v: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_set_c9c012(v);
    }
    C9C012.store(v, Ordering::Relaxed);
}

pub fn enable_cpu_irq() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_enable_cpu_irq();
    }
}

pub fn enable_cpu_fiq() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_enable_cpu_fiq();
    }
}

pub fn disable_cpu_irq() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_disable_cpu_irq();
    }
}

pub fn disable_cpu_fiq() {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_disable_cpu_fiq();
    }
}

pub fn call_arm(address: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_call_arm(address);
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = address;
}

pub fn call_thumb(address: u32) {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_call_thumb(address);
    }
    #[cfg(not(target_arch = "arm"))]
    let _ = address;
}

pub fn endless_loop() -> ! {
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_endless_loop();
    }
    #[cfg(not(target_arch = "arm"))]
    loop {}
}

#[cfg(not(target_arch = "arm"))]
static FALLBACK_CRITICAL: AtomicU32 = AtomicU32::new(0);

#[cfg(not(target_arch = "arm"))]
unsafe fn host_current_task() -> *mut crate::tasks::TaskDescriptor {
    core::ptr::read_volatile(core::ptr::addr_of!(crate::tasks::CurrentRunning))
}

pub fn increment_critical_lock() {
    #[cfg(target_arch = "arm")]
    unsafe {
        IncrementCriticalLock();
    }
    #[cfg(not(target_arch = "arm"))]
    unsafe {
        let td = host_current_task();
        if td.is_null() {
            FALLBACK_CRITICAL.fetch_add(1, Ordering::SeqCst);
        } else {
            let p = td as *mut u8;
            let offset = core::mem::offset_of!(crate::tasks::TaskDescriptor, critical_section_nest_count);
            let cur = core::ptr::read_unaligned(p.add(offset) as *const u32);
            core::ptr::write_unaligned(p.add(offset) as *mut u32, cur.wrapping_add(1));
        }
    }
}

pub fn decrement_critical_lock() -> u32 {
    #[cfg(target_arch = "arm")]
    unsafe {
        let td = core::ptr::read_volatile(core::ptr::addr_of!(crate::tasks::CurrentRunning));
        DecrementCriticalLock();
        if td.is_null() {
            return 0;
        }
        let p = td as *const u8;
        let offset = core::mem::offset_of!(crate::tasks::TaskDescriptor, critical_section_nest_count);
        return core::ptr::read_unaligned(p.add(offset) as *const u32);
    }
    #[cfg(not(target_arch = "arm"))]
    unsafe {
        let td = host_current_task();
        if td.is_null() {
            let mut new_val = 0;
            let _ = FALLBACK_CRITICAL.try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                new_val = v.saturating_sub(1);
                Some(new_val)
            });
            return new_val;
        }
        let p = td as *mut u8;
        let offset = core::mem::offset_of!(crate::tasks::TaskDescriptor, critical_section_nest_count);
        let cur = core::ptr::read_unaligned(p.add(offset) as *const u32);
        let next = cur.wrapping_sub(1);
        core::ptr::write_unaligned(p.add(offset) as *mut u32, next);
        next
    }
}

pub fn enter_critical_section() {
    disable_cpu_irq();
    disable_cpu_fiq();
    increment_critical_lock();
}

pub fn leave_critical_section() {
    if decrement_critical_lock() == 0 {
        enable_cpu_fiq();
        enable_cpu_irq();
    }
}

#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn IncrementCriticalLock() {
    increment_critical_lock();
}

#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn DecrementCriticalLock() {
    let _ = decrement_critical_lock();
}

#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn EnterCriticalSection() {
    enter_critical_section();
}

#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn LeaveCriticalSection() {
    leave_critical_section();
}

pub fn swap_task(td: *mut crate::tasks::TaskDescriptor) {
    #[cfg(target_arch = "arm")]
    unsafe {
        SwapTask(td);
    }
    #[cfg(not(target_arch = "arm"))]
    crate::arch_arm::host_context::swap_to(td);
}

#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn SwapTask(td: *mut crate::tasks::TaskDescriptor) {
    swap_task(td);
}

pub fn start_task_address() -> u32 {
    #[cfg(target_arch = "arm")]
    {
        StartTask as *const () as usize as u32
    }
    #[cfg(not(target_arch = "arm"))]
    0
}

#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn StartTask() {
    loop {}
}

#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn ReadControlRegisterConfigData() -> u32 { read_control_register_config_data() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn WriteControlRegisterConfigData(v: u32) { write_control_register_config_data(v) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn ReadAuxiliaryControlRegister() -> u32 { read_auxiliary_control_register() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn WriteAuxiliaryControlRegister(v: u32) { write_auxiliary_control_register(v) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn WriteDomainAccessControlRegister(v: u32) { write_domain_access_control_register(v) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn ReadDataFaultStatusRegister() -> u32 { read_data_fault_status_register() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn ReadFaultAddressRegister() -> u32 { read_fault_address_register() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn WritePeripheralPortMemoryRemapRegister(v: u32) { write_peripheral_port_memory_remap_register(v) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn GiveFullAccessCP10CP11() { give_full_access_cp10_cp11() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn EnableVFP() { enable_vfp() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn WriteTranslationTableBaseRegister0(base: *mut u8) { write_translation_table_base_register0(base) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn ReadTranslationTableBaseRegister0() -> u32 { read_translation_table_base_register0() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn InvalidateUnifiedTLBUnlockedEntries() { invalidate_unified_tlb_unlocked_entries() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn DataSynchronizationBarrier() { data_synchronization_barrier() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn ClearCPUInstructionCache() { clear_cpu_instruction_cache() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn CleanDataCacheLineMVA(mva: u32) { clean_data_cache_line_mva(mva) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn InvalidateDataCacheLineMVA(mva: u32) { invalidate_data_cache_line_mva(mva) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn CleanAndInvalidateDataCacheLineMVA(mva: u32) { clean_and_invalidate_data_cache_line_mva(mva) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn GetC9C012() -> u32 { get_c9c012() }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn SetC9C012(v: u32) { set_c9c012(v) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn CallArm(address: u32) { call_arm(address) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn CallThumb(address: u32) { call_thumb(address) }
#[cfg(not(target_arch = "arm"))]
#[no_mangle]
pub extern "C" fn EndlessLoop() -> ! { endless_loop() }

#[no_mangle]
pub extern "C" fn CleanCPUDataCache() {
    clean_cpu_data_cache();
}

#[no_mangle]
pub extern "C" fn InvalidateCPUDataCache() {
    invalidate_cpu_data_cache();
}

#[no_mangle]
pub extern "C" fn CleanAndInvalidateCPUDataCache() {
    clean_and_invalidate_cpu_data_cache();
}

#[no_mangle]
pub extern "C" fn ClearCPUCaches() {
    clear_cpu_caches();
}

#[no_mangle]
pub extern "C" fn WaitForInterrupt() {
    wait_for_interrupt();
}

/// Port of `arch-arm/asmhelpers.sx` `Reboot`. On A4/S5L8920 this triggers the
/// SoC reset controller registers; on S5L8900/S5L8720 it enables the watchdog.
/// The original never returns, so on bare-metal ARM execution loops forever.
pub fn reboot() {
    use crate::platforms::mmio::write32;
    use crate::platforms::{active_platform, Platform};
    match active_platform() {
        Platform::S5l8900 => unsafe { write32(0x3E30_0000, 0x0010_0000) },
        Platform::S5l8720 => unsafe { write32(0x3C80_0000, 0x0010_0000) },
        Platform::S5l8920 => unsafe {
            write32(0xBF10_021C, 0);
            write32(0xBF10_0214, 1);
            write32(0xBF10_0210, 0x8000_0000);
            write32(0xBF10_021C, 4);
            write32(0xBF10_0210, 0);
        },
        Platform::A4 => unsafe {
            write32(0xBF10_202C, 0);
            write32(0xBF10_2024, 1);
            write32(0xBF10_2020, 0x8000_0000);
            write32(0xBF10_202C, 4);
            write32(0xBF10_2020, 0);
        },
    }
    #[cfg(target_arch = "arm")]
    unsafe {
        oib_endless_loop();
    }
}

#[no_mangle]
pub extern "C" fn Reboot() {
    reboot();
}
