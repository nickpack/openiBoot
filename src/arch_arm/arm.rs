//! Port of `arch-arm/arm.c` and `arch-arm/includes/arm/arm.h`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
pub const ARM11_CPSR_FIQDISABLE: u32 = 0x40;
pub const ARM11_CPSR_IRQDISABLE: u32 = 0x80;
pub const ARM11_CPSR_MODEMASK: u32 = 0x1F;
pub const ARM11_CPSR_IRQMODE: u32 = 0x12;
pub const ARM11_CPSR_FIQMODE: u32 = 0x11;
pub const ARM11_CPSR_ABORTMODE: u32 = 0x17;
pub const ARM11_CPSR_UNDEFINEDMODE: u32 = 0x1B;
pub const ARM11_CPSR_SUPERVISORMODE: u32 = 0x13;

pub const ARM11_CONTROL_INSTRUCTIONCACHE: u32 = 0x1000;
pub const ARM11_CONTROL_DATACACHE: u32 = 0x4;
pub const ARM11_CONTROL_BRANCHPREDICTION: u32 = 0x800;
pub const ARM11_CONTROL_RETURNSTACK: u32 = 0x1;
pub const ARM11_CONTROL_STRICTALIGNMENTCHECKING: u32 = 0x2;
pub const ARM11_CONTROL_UNALIGNEDDATAACCESS: u32 = 0x400000;

pub const ARM11_AUXCONTROL_RETURNSTACK: u32 = 0x1;
pub const ARM11_AUXCONTROL_DYNAMICBRANCHPREDICTION: u32 = 0x2;
pub const ARM11_AUXCONTROL_STATICBRANCHPREDICTION: u32 = 0x4;
pub const ARM_A8_AUXCONTROL_SPECULATIVEACCESSAXI: u32 = 0x8;

pub const ARM11_ACCESSCONTROL_CP10_ALL: u32 = 0x3 << 20;
pub const ARM11_ACCESSCONTROL_CP11_ALL: u32 = 0x3 << 22;
pub const ARM11_VFP_ENABLE: u32 = 0x4000_0000;

pub const PERIPHERALPORT: u32 = 0x3800_0000;
pub const ARM11_PERIPHERALPORTSIZE128MB: u32 = 17;

pub const ARM11_DOMAIN_ACCESS_CONTROL_D0_PRIVILEGED: u32 = 0x1 << 0;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D0_ALL: u32 = 0x3 << 0;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D1_PRIVILEGED: u32 = 0x1 << 2;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D1_ALL: u32 = 0x3 << 2;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D2_PRIVILEGED: u32 = 0x1 << 4;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D2_ALL: u32 = 0x3 << 4;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D3_PRIVILEGED: u32 = 0x1 << 6;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D3_ALL: u32 = 0x3 << 6;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D4_PRIVILEGED: u32 = 0x1 << 8;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D4_ALL: u32 = 0x3 << 8;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D5_PRIVILEGED: u32 = 0x1 << 10;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D5_ALL: u32 = 0x3 << 10;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D6_PRIVILEGED: u32 = 0x1 << 12;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D6_ALL: u32 = 0x3 << 12;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D7_PRIVILEGED: u32 = 0x1 << 14;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D7_ALL: u32 = 0x3 << 14;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D8_PRIVILEGED: u32 = 0x1 << 16;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D8_ALL: u32 = 0x3 << 16;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D9_PRIVILEGED: u32 = 0x1 << 18;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D9_ALL: u32 = 0x3 << 18;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D10_PRIVILEGED: u32 = 0x1 << 20;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D10_ALL: u32 = 0x3 << 20;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D11_PRIVILEGED: u32 = 0x1 << 22;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D11_ALL: u32 = 0x3 << 22;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D12_PRIVILEGED: u32 = 0x1 << 24;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D12_ALL: u32 = 0x3 << 24;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D13_PRIVILEGED: u32 = 0x1 << 26;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D13_ALL: u32 = 0x3 << 26;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D14_PRIVILEGED: u32 = 0x1 << 28;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D14_ALL: u32 = 0x3 << 28;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D15_PRIVILEGED: u32 = 0x1 << 30;
pub const ARM11_DOMAIN_ACCESS_CONTROL_D15_ALL: u32 = 0x3 << 30;

use crate::arch_arm::asmhelpers;

pub fn increment_critical_lock() {
    asmhelpers::increment_critical_lock();
}

pub fn decrement_critical_lock() {
    let _ = asmhelpers::decrement_critical_lock();
}

pub fn enter_critical_section() {
    asmhelpers::enter_critical_section();
}

pub fn leave_critical_section() {
    asmhelpers::leave_critical_section();
}

pub fn arm_setup() -> i32 {
    asmhelpers::clean_and_invalidate_cpu_data_cache();
    asmhelpers::clear_cpu_instruction_cache();

    let mut ctrl = asmhelpers::read_control_register_config_data();
    ctrl &= !ARM11_CONTROL_INSTRUCTIONCACHE;
    ctrl &= !ARM11_CONTROL_DATACACHE;
    asmhelpers::write_control_register_config_data(ctrl);

    asmhelpers::give_full_access_cp10_cp11();
    asmhelpers::enable_vfp();

    let is_arm11 = matches!(
        crate::platforms::active_platform(),
        crate::platforms::Platform::S5l8900 | crate::platforms::Platform::S5l8720
    );

    #[cfg(target_arch = "arm")]
    if is_arm11 {
        // ARM11 maps the peripheral port of size 128 MB to 0x38000000.
        asmhelpers::write_peripheral_port_memory_remap_register(
            PERIPHERALPORT | ARM11_PERIPHERALPORTSIZE128MB,
        );
    }

    asmhelpers::invalidate_cpu_data_cache();
    asmhelpers::clear_cpu_instruction_cache();

    ctrl = asmhelpers::read_control_register_config_data();
    ctrl |= ARM11_CONTROL_INSTRUCTIONCACHE;
    asmhelpers::write_control_register_config_data(ctrl);
    ctrl = asmhelpers::read_control_register_config_data();
    ctrl |= ARM11_CONTROL_DATACACHE;
    asmhelpers::write_control_register_config_data(ctrl);

    ctrl = asmhelpers::read_control_register_config_data();
    if is_arm11 {
        ctrl = (ctrl & !ARM11_CONTROL_STRICTALIGNMENTCHECKING)
            | ARM11_CONTROL_UNALIGNEDDATAACCESS;
    } else {
        ctrl &= !ARM11_CONTROL_STRICTALIGNMENTCHECKING;
    }
    asmhelpers::write_control_register_config_data(ctrl);
    asmhelpers::write_control_register_config_data(
        asmhelpers::read_control_register_config_data() | ARM11_CONTROL_BRANCHPREDICTION,
    );

    let aux = asmhelpers::read_auxiliary_control_register();
    if is_arm11 {
        asmhelpers::write_auxiliary_control_register(
            aux | ARM11_AUXCONTROL_RETURNSTACK
                | ARM11_AUXCONTROL_DYNAMICBRANCHPREDICTION
                | ARM11_AUXCONTROL_STATICBRANCHPREDICTION,
        );
    } else {
        asmhelpers::write_auxiliary_control_register(aux | ARM_A8_AUXCONTROL_SPECULATIVEACCESSAXI);
    }
    0
}

pub fn arm_disable_caches() {
    asmhelpers::clean_and_invalidate_cpu_data_cache();
    asmhelpers::clear_cpu_instruction_cache();
    let mut ctrl = asmhelpers::read_control_register_config_data();
    ctrl &= !ARM11_CONTROL_INSTRUCTIONCACHE;
    asmhelpers::write_control_register_config_data(ctrl);
    ctrl &= !ARM11_CONTROL_DATACACHE;
    asmhelpers::write_control_register_config_data(ctrl);
}

pub fn data_cache_operation(mode: u8, mut buffer: u32, size: u32) {
    if mode & (1 << 3) != 0 {
        if buffer == 0 && (mode & 1) != 0 && size == 0 {
            asmhelpers::clean_cpu_data_cache();
        }
        return;
    }
    enter_critical_section();
    if buffer == 0 && size <= 1 && (size & 1) == 0 {
        if mode & 3 == 1 {
            asmhelpers::clean_cpu_data_cache();
        } else if mode & 3 == 3 {
            asmhelpers::clean_and_invalidate_cpu_data_cache();
        }
    } else {
        let buffer_end = buffer.wrapping_add(size);
        if mode & 3 == 1 {
            buffer &= 0xFFFF_FFC0;
            while buffer < buffer_end {
                asmhelpers::clean_data_cache_line_mva(buffer);
                buffer = buffer.wrapping_add(64);
            }
        } else if mode & 3 == 2 {
            while buffer < buffer_end {
                asmhelpers::invalidate_data_cache_line_mva(buffer);
                buffer = buffer.wrapping_add(64);
            }
        } else if mode & 3 == 3 {
            buffer &= 0xFFFF_FFC0;
            while buffer < buffer_end {
                asmhelpers::clean_and_invalidate_data_cache_line_mva(buffer);
                buffer = buffer.wrapping_add(64);
            }
        }
    }
    if mode & 4 != 0 {
        asmhelpers::data_synchronization_barrier();
    }
    leave_critical_section();
}

// Re-exported names matching the original C API.
pub fn enter_critical_section_alias() {
    enter_critical_section();
}

pub fn reboot() {
    asmhelpers::reboot();
}
