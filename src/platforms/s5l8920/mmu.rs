//! Port of `plat-s5l8920/mmu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::platform::*;
use crate::arch_arm::asmhelpers;

pub static mut CURRENT_PAGE_TABLE: *mut u32 = core::ptr::null_mut();

fn page_table() -> *mut u32 { unsafe { CURRENT_PAGE_TABLE } }

pub fn mmu_setup() -> i32 {
    unsafe { CURRENT_PAGE_TABLE = PAGE_TABLE as *mut u32; }
    initialize_pagetable();
    asmhelpers::write_domain_access_control_register(crate::arch_arm::arm::ARM11_DOMAIN_ACCESS_CONTROL_D0_ALL);
    asmhelpers::write_translation_table_base_register0(page_table() as *mut u8);
    asmhelpers::invalidate_unified_tlb_unlocked_entries();
    mmu_enable();
    asmhelpers::invalidate_unified_tlb_unlocked_entries();
    0
}

pub fn mmu_enable() {
    let ctrl = asmhelpers::read_control_register_config_data();
    asmhelpers::write_control_register_config_data(ctrl | 0x1);
}

pub fn mmu_disable() {
    let ctrl = asmhelpers::read_control_register_config_data();
    asmhelpers::write_control_register_config_data(ctrl & !0x4);
    let ctrl = asmhelpers::read_control_register_config_data();
    asmhelpers::write_control_register_config_data(ctrl & !0x1);
}

pub fn initialize_pagetable() {
    asmhelpers::set_c9c012(asmhelpers::get_c9c012() | 0x0200_0000);
    mmu_map_section_range(MemoryStart, MemoryEnd, MemoryStart, false, false);
    mmu_map_section_range(RAMStart, RAMEnd, RAMStart, true, true);
    mmu_map_section_range(HiMemStart, HiMemEnd, RAMStart, false, false);
    mmu_map_section_range(AMC0Start, AMC0End, AMC0Map, false, false);
}

pub fn mmu_map_section(section: u32, target: u32, cacheable: Boolean, bufferable: Boolean) {
    let entry = (target & MMU_SECTION_MASK)
        | if cacheable { MMU_CACHEABLE } else { 0 }
        | if bufferable { MMU_BUFFERABLE } else { 0 }
        | MMU_AP_BOTHWRITE
        | MMU_EXECUTENEVER
        | MMU_SECTION;
    let table = page_table();
    if !table.is_null() {
        #[cfg(target_arch = "arm")]
        unsafe {
            let section_entry = table.add((section >> 20) as usize);
            core::ptr::write_volatile(section_entry, entry);
            asmhelpers::clean_data_cache_line_mva(section_entry as u32);
        }
        #[cfg(not(target_arch = "arm"))]
        { let _ = (table, section, entry); }
    }
    asmhelpers::invalidate_unified_tlb_unlocked_entries();
}

pub fn mmu_map_section_range(range_start: u32, range_end: u32, target: u32, cacheable: Boolean, bufferable: Boolean) {
    let mut current = range_start;
    let mut cur_target = target;
    let mut started = false;
    while current < range_end {
        if started && current == 0 { break; }
        started = true;
        mmu_map_section(current, cur_target, cacheable, bufferable);
        cur_target = cur_target.wrapping_add(crate::platforms::types::MMU_SECTION_SIZE);
        let next = current.wrapping_add(crate::platforms::types::MMU_SECTION_SIZE);
        if next <= current { break; }
        current = next;
    }
}

pub fn get_address_map(_address: u32, _address_map_base: &mut u32) -> *mut PhysicalAddressMap {
    core::ptr::null_mut()
}

pub fn get_physical_address(address: u32) -> u32 {
    let table = page_table();
    if table.is_null() { return address; }
    let page_data = unsafe { *table.add((address >> 20) as usize) };
    let pbase = page_data & MMU_SECTION_MASK;
    (address & !MMU_SECTION_MASK) | pbase
}
