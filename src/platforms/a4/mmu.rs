//! Port of `plat-a4/mmu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::arch_arm::{asmhelpers, arm};
use crate::util;

pub static mut CURRENT_PAGE_TABLE: *mut u32 = core::ptr::null_mut();

#[cfg(not(target_arch = "arm"))]
static mut HOST_PAGE_TABLE: [u32; 4096] = [0; 4096];

fn page_table() -> *mut u32 {
    unsafe { CURRENT_PAGE_TABLE }
}

pub fn mmu_setup() -> i32 {
    unsafe {
        #[cfg(target_arch = "arm")]
        {
            CURRENT_PAGE_TABLE = page_table() as *mut u32;
        }
        #[cfg(not(target_arch = "arm"))]
        {
            HOST_PAGE_TABLE = [0; 4096];
            CURRENT_PAGE_TABLE = HOST_PAGE_TABLE.as_mut_ptr();
        }
    }

    // Initialize the page table
    initialize_pagetable();

    // Disable checking TLB permissions for domain 0, which is the only domain
    // we're using so anyone can access anywhere in memory.
    asmhelpers::write_domain_access_control_register(
        arm::ARM11_DOMAIN_ACCESS_CONTROL_D0_ALL,
    );

    asmhelpers::write_translation_table_base_register0(page_table() as *mut u8);
    asmhelpers::invalidate_unified_tlb_unlocked_entries();
    mmu_enable();
    asmhelpers::invalidate_unified_tlb_unlocked_entries();

    0
}

pub fn mmu_enable() {
    asmhelpers::write_control_register_config_data(
        asmhelpers::read_control_register_config_data() | 0x1,
    );
}

pub fn mmu_disable() {
    let ctrl = asmhelpers::read_control_register_config_data();
    asmhelpers::write_control_register_config_data(ctrl & !0x4);
    let ctrl = asmhelpers::read_control_register_config_data();
    asmhelpers::write_control_register_config_data(ctrl & !0x1);
}

pub fn initialize_pagetable() {
    // Initialize the page table with a default identity mapping
    mmu_map_section_range(MemoryStart, MemoryEnd, MemoryStart, false, false);

    mmu_map_section_range(AMC0, AMC0End, AMC0, true, true);

    // Make memory cachable and bufferable
    mmu_map_section_range(RAMStart, ram_end(), RAMStart, true, true);

    // unknown
    mmu_map_section_range(AMC0Higher, AMC0HigherEnd, AMC0, false, false);

    // Remap upper half of memory to the lower half...
    mmu_map_section_range(MemoryHigher, MemoryEnd, RAMStart, false, false);
}

pub fn mmu_map_section(section: u32, target: u32, cacheable: Boolean, bufferable: Boolean) {
    let entry = (target & MMU_SECTION_MASK)
        | if cacheable { MMU_CACHEABLE } else { 0 }
        | if bufferable { MMU_BUFFERABLE } else { 0 }
        | MMU_AP_BOTHWRITE // set AP to 11 (APX is always 0, R/W for everyone)
        | MMU_EXECUTENEVER
        | MMU_SECTION; // this is a section

    #[cfg(target_arch = "arm")]
    unsafe {
        let table = page_table();
        if !table.is_null() {
            let section_entry = table.add((section >> 20) as usize);
            core::ptr::write_volatile(section_entry, entry);
            asmhelpers::clean_data_cache_line_mva(section_entry as u32);
        }
    }
    #[cfg(not(target_arch = "arm"))]
    unsafe {
        let table = page_table();
        if !table.is_null() {
            *table.add((section >> 20) as usize) = entry;
        }
    }

    asmhelpers::invalidate_unified_tlb_unlocked_entries();
}

pub fn mmu_map_section_range(
    range_start: u32,
    range_end: u32,
    target: u32,
    cacheable: Boolean,
    bufferable: Boolean,
) {
    let mut current_section = range_start;
    let mut cur_target_section = target;
    let mut started = false;

    loop {
        if current_section >= range_end {
            break;
        }
        if started && current_section == 0 {
            // We need this check because if rangeEnd is 0xFFFFFFFF, currentSection
            // will always be < rangeEnd, since we overflow the uint32.
            break;
        }
        started = true;
        mmu_map_section(current_section, cur_target_section, cacheable, bufferable);
        cur_target_section = cur_target_section.wrapping_add(MMU_SECTION_SIZE);
        current_section = current_section.wrapping_add(MMU_SECTION_SIZE);
    }
}

pub fn get_physical_address(address: u32) -> u32 {
    let table = page_table();
    if table.is_null() {
        return address;
    }
    let page_data = unsafe { *table.add((address >> 20) as usize) };
    let pbase = page_data & MMU_SECTION_MASK;
    (address & !MMU_SECTION_MASK) | pbase
}

fn cmd_mmu_dump(_argv: &[String]) -> u32 {
    #[cfg(target_arch = "arm")]
    let base = asmhelpers::read_translation_table_base_register0() as *const u32;
    #[cfg(not(target_arch = "arm"))]
    let base = unsafe { CURRENT_PAGE_TABLE as *const u32 };

    let read_entry = |i: usize| -> u32 {
        if base.is_null() {
            return 0;
        }
        unsafe { *base.add(i) }
    };

    let mut out = String::new();
    out.push_str("MMU pagetable:\r\n");
    let mut last_valid = false;
    let mut last: u32 = 0;

    for i in 0..(0xFFFF_FFFFu32 >> 20) {
        let from = (i as u32) << 20;
        let entry = read_entry(i as usize);

        if entry & MMU_SECTION == 0 {
            out.push_str(&format!("\t0x{:08x}\t\tUNMAPPED\r\n", from));
            last_valid = false;
        } else {
            let to = entry & MMU_SECTION_MASK;
            if last_valid && last.wrapping_add(MMU_SECTION_SIZE) == to {
                last = to;
                continue;
            }
            out.push_str(&format!("\t0x{:08x}\t\t0x{:08x}\r\n", from, to));
            last_valid = true;
            last = to;
        }
    }

    util::buffer_printf(&out);
    crate::error::SUCCESS
}

pub fn register_commands() {
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "mmu_dump",
        description: "Dump current MMU mappings.",
        routine: cmd_mmu_dump,
    });
}
