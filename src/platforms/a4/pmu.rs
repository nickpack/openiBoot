//! Port of `plat-a4/pmu.c`.

#![allow(non_upper_case_globals, unused_assignments)]


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clcd::{lcd_set_backlight_level, lcd_shutdown};
use super::clock::clock_gate_switch;
use super::i2c::{i2c_rx, i2c_tx};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime, udelay};
use crate::error::{SUCCESS, EINVAL};
use crate::platforms::mmio::{read_reg, write_reg};
use crate::platforms::types::{PowerSupplyType, PMURegisterData, ON};
use core::sync::atomic::{AtomicU32, Ordering};
use crate::alloc::sync::Mutex;

// Listed in includes/pmu.h rather than the generated A4 register file.
pub const PMU_IBOOTSTATE: u8 = 0xF;
pub const PMU_IBOOTDEBUG: u8 = 0x0;
pub const PMU_IBOOTSTAGE: u8 = 0x1;
pub const PMU_IBOOTERRORCOUNT: u8 = 0x2;
pub const PMU_IBOOTERRORSTAGE: u8 = 0x3;

static GPMEM_CACHED_PRESENT: AtomicU32 = AtomicU32::new(0);
static GPMEM_CACHE: Mutex<[u8; (PMU_MAXREG + 1) as usize]> =
    Mutex::new([0u8; (PMU_MAXREG + 1) as usize]);

#[derive(Clone, Copy)]
struct PmuLdo {
    base_voltage: u16,
    step_size: u8,
    step_count: u8,
    step_mask: u8,
    gate_mask: u8,
    reg: u8,
    mask: u8,
}

const PMU_LDO: [PmuLdo; 19] = [
    PmuLdo { base_voltage: 2500, step_size: 50, step_count: 21, step_mask: 0x1F, gate_mask: 1, reg: 0x14, mask: 4 },
    PmuLdo { base_voltage: 1650, step_size: 5, step_count: 31, step_mask: 0x1F, gate_mask: 0, reg: 0x14, mask: 8 },
    PmuLdo { base_voltage: 2500, step_size: 50, step_count: 16, step_mask: 0x1F, gate_mask: 0, reg: 0x14, mask: 0x10 },
    PmuLdo { base_voltage: 1800, step_size: 50, step_count: 30, step_mask: 0x1F, gate_mask: 0, reg: 0x14, mask: 0x20 },
    PmuLdo { base_voltage: 2500, step_size: 50, step_count: 22, step_mask: 0x1F, gate_mask: 2, reg: 0x14, mask: 0x40 },
    PmuLdo { base_voltage: 2500, step_size: 50, step_count: 22, step_mask: 0x1F, gate_mask: 4, reg: 0x14, mask: 0x80 },
    PmuLdo { base_voltage: 1500, step_size: 100, step_count: 31, step_mask: 0x1F, gate_mask: 0, reg: 0x15, mask: 1 },
    PmuLdo { base_voltage: 2000, step_size: 50, step_count: 31, step_mask: 0x1F, gate_mask: 0, reg: 0x15, mask: 2 },
    PmuLdo { base_voltage: 1200, step_size: 25, step_count: 12, step_mask: 0xF, gate_mask: 0, reg: 0x15, mask: 4 },
    PmuLdo { base_voltage: 1700, step_size: 50, step_count: 26, step_mask: 0x1F, gate_mask: 8, reg: 0x15, mask: 8 },
    PmuLdo { base_voltage: 1700, step_size: 50, step_count: 26, step_mask: 0x1F, gate_mask: 0, reg: 0x15, mask: 0x10 },
    PmuLdo { base_voltage: 600, step_size: 25, step_count: 28, step_mask: 0x1F, gate_mask: 0, reg: 0x15, mask: 0x20 },
    PmuLdo { base_voltage: 0, step_size: 0, step_count: 0, step_mask: 0, gate_mask: 0, reg: 0x16, mask: 2 },
    PmuLdo { base_voltage: 0, step_size: 0, step_count: 0, step_mask: 0, gate_mask: 0, reg: 0x16, mask: 1 },
    PmuLdo { base_voltage: 0, step_size: 0, step_count: 0, step_mask: 0, gate_mask: 0, reg: 0x16, mask: 0x10 },
    PmuLdo { base_voltage: 0, step_size: 0, step_count: 0, step_mask: 0, gate_mask: 0, reg: 0x16, mask: 0x20 },
    PmuLdo { base_voltage: 0, step_size: 0, step_count: 0, step_mask: 0, gate_mask: 0, reg: 0x16, mask: 8 },
    PmuLdo { base_voltage: 0, step_size: 0, step_count: 0, step_mask: 0, gate_mask: 0, reg: 0x18, mask: 4 },
    PmuLdo { base_voltage: 0, step_size: 0, step_count: 0, step_mask: 0, gate_mask: 0, reg: 0x18, mask: 0x80 },
];

pub fn pmu_init_boot() {
    pmu_set_iboot_stage(0x20);
}

pub fn pmu_init() {
    pmu_set_iboot_stage(0);
}

pub fn pmu_setup_gpio(_idx: i32, _dir: i32, _pol: i32) -> u32 {
    if _idx >= PMU_GPIO_COUNT as i32 {
        return EINVAL;
    }

    let reg = (PMU_GPIO as i32 + _idx) as u8;
    let mut val = pmu_get_reg(reg as i32) as u8;

    val &= 0x1D;

    if _dir == 0 {
        // Input
        val |= 0x40;
    } else {
        // Output
        if _pol != 0 {
            val |= 2; // High
        } else {
            val &= !2; // Low
        }
    }

    pmu_write_reg(reg as i32, val as i32, 1);
    SUCCESS
}

pub fn pmu_setup_ldo(_idx: i32, _v: u16, _enable_gates: u8, _enable: u8) -> u32 {
    if _idx >= PMU_LDO_COUNT as i32 || _idx < 0 {
        return EINVAL;
    }

    let ldo = &PMU_LDO[_idx as usize];

    if ldo.base_voltage != 0 && _v == 0 {
        return EINVAL;
    }

    if ldo.gate_mask != 0 {
        let mut val = pmu_get_reg(PMU_LDO_GATES as i32) as u8;
        val &= !ldo.gate_mask;
        if _enable != 0 && _enable_gates != 0 {
            val |= ldo.gate_mask;
        }

        let ret = pmu_write_reg(PMU_LDO_GATES as i32, val as i32, 1);
        if ret != 0 {
            return ret as u32;
        }
    }

    if ldo.base_voltage != 0 {
        // C performs the subtraction as signed int, divides, then truncates
        // to uint8 before comparing against step_count.
        let diff = _v as i32 - ldo.base_voltage as i32;
        let steps = (diff / ldo.step_size as i32) as u8;
        if steps > ldo.step_count {
            crate::util::buffer_printf(&format!(
                "pmu: Power too great for {}: {} > {}!\n",
                _idx, steps, ldo.step_count
            ));
            return EINVAL;
        }

        let mut val = pmu_get_reg(PMU_LDO_V as i32 + _idx) as u8;
        val &= !ldo.step_mask;
        val |= steps & ldo.step_mask;
        let ret = pmu_write_reg(PMU_LDO_V as i32 + _idx, val as i32, 1);
        if ret != 0 {
            return ret as u32;
        }
    }

    let mut val = pmu_get_reg(ldo.reg as i32) as u8;
    val &= !ldo.mask;

    if _enable != 0 {
        val |= ldo.mask;
    }

    if _idx == 0x16 {
        // This is some haxxy dependancy code.
        // Basically, pins 4 and 5 from 0x16
        // rely on pin 3 being enabled.
        //
        // (Actually it's broken on disable,
        //  but I'll fix it when it needs fixing.)
        //  -- Ricky26
        if (ldo.mask & 8) == 0 {
            if val & 0x30 != 0 {
                val |= 8;
            } else {
                val &= !8;
            }
        }
    }

    let ret = pmu_write_reg(ldo.reg as i32, val as i32, 1);
    if ret != 0 {
        return ret as u32;
    }
    SUCCESS
}

pub fn pmu_get_reg(reg: i32) -> i32 {
    let registers = [reg as u8];
    let mut out = [0u8; 1];

    i2c_rx(
        PMU_I2C_BUS as i32,
        PMU_GETADDR as i32,
        registers.as_ptr(),
        1,
        out.as_mut_ptr(),
        1,
    );
    out[0] as i32
}

pub fn pmu_get_regs(reg: i32, out: *mut u8, count: i32) -> i32 {
    let registers = [reg as u8];

    i2c_rx(
        PMU_I2C_BUS as i32,
        PMU_GETADDR as i32,
        registers.as_ptr(),
        1,
        out,
        count,
    ) as i32
}

pub fn pmu_write_reg(reg: i32, data: i32, verify: i32) -> i32 {
    let mut command = [reg as u8, data as u8];

    i2c_tx(
        PMU_I2C_BUS as i32,
        PMU_SETADDR as i32,
        command.as_mut_ptr(),
        2,
    );

    if verify == 0 {
        return 0;
    }

    let pmu_reg = [reg as u8];
    let mut buffer = 0u8;
    i2c_rx(
        PMU_I2C_BUS as i32,
        PMU_GETADDR as i32,
        pmu_reg.as_ptr(),
        1,
        &mut buffer as *mut u8,
        1,
    );

    if buffer as i32 == data {
        0
    } else {
        -1
    }
}

pub fn pmu_write_regs(regs: &[PMURegisterData], num: i32) -> i32 {
    let n = num.max(0) as usize;
    for i in 0..n {
        if i >= regs.len() {
            break;
        }
        pmu_write_reg(regs[i].reg as i32, regs[i].data as i32, 1);
    }
    0
}

pub fn pmu_write_oocshdwn(data: i32) {
    let poweroff_data: [u8; 6] = [0xC0, 0xFF, 0xBF, 0xFF, 0xAE, 0xFF];
    let mut buffer = [0u8; 7];

    pmu_get_reg(PMU_UNK2_REG as i32);

    buffer[0] = PMU_UNK1_REG as u8;
    buffer[1..7].copy_from_slice(&poweroff_data);

    i2c_tx(
        PMU_I2C_BUS as i32,
        PMU_SETADDR as i32,
        buffer.as_mut_ptr(),
        buffer.len() as i32,
    );

    if data == 1 {
        // sub_5FF0D99C();  // Something to do with gas gauge.
        let mut reg = PMU_UNKREG_START as u8;
        while reg <= PMU_UNKREG_END as u8 {
            let result = pmu_get_reg(reg as i32) as u8;

            if !((result & 0xE0) <= 0x5F || (result & 2) == 0) {
                pmu_write_reg(reg as i32, (result & 0xFD) as i32, 0);
            }

            if reg == 0xFF {
                break;
            }
            reg += 1;
        }
    }

    pmu_write_reg(PMU_OOCSHDWN_REG as i32, data, 0);

    loop {
        udelay(100000);
    }
}

pub fn pmu_poweroff() {
    crate::openiboot::openiboot_shutdown();
    lcd_set_backlight_level(0);
    lcd_shutdown();
    pmu_set_iboot_stage(0);
    pmu_write_oocshdwn(1);
}

pub fn pmu_set_iboot_stage(stage: u8) {
    let mut state = 0u8;

    pmu_get_gpmem_reg(PMU_IBOOTSTATE as i32, &mut state);

    if (state & 0xD0) != 0x80 {
        // There was some check here, omitted for now. -Oranav
        pmu_set_gpmem_reg(PMU_IBOOTSTAGE as i32, stage);
    }
}

pub fn pmu_get_gpmem_reg(reg: i32, out: &mut u8) -> i32 {
    if reg < 0 || reg > PMU_MAXREG as i32 {
        return -1;
    }

    let r = reg as u32;
    // Check whether the register is already cached.
    if (GPMEM_CACHED_PRESENT.load(Ordering::Relaxed) & (1u32 << r)) == 0 {
        let registers = [(r ^ 0x80) as u8];
        let mut value = 0u8;

        if i2c_rx(
            PMU_I2C_BUS as i32,
            PMU_GETADDR as i32,
            registers.as_ptr(),
            1,
            &mut value as *mut u8,
            1,
        ) != 0
        {
            return -1;
        }

        if let Ok(mut cache) = GPMEM_CACHE.lock() {
            cache[r as usize] = value;
        }
        GPMEM_CACHED_PRESENT.fetch_or(1u32 << r, Ordering::Relaxed);
    }

    if let Ok(cache) = GPMEM_CACHE.lock() {
        *out = cache[r as usize];
        0
    } else {
        -1
    }
}

pub fn pmu_set_gpmem_reg(reg: i32, data: u8) -> i32 {
    if reg < 0 || reg > PMU_MAXREG as i32 {
        return -1;
    }

    let r = reg as u32;
    let cached = GPMEM_CACHED_PRESENT.load(Ordering::Relaxed) & (1u32 << r) != 0;
    let different = match GPMEM_CACHE.lock() {
        Ok(cache) => cache[r as usize] != data,
        Err(_) => true,
    };

    // If the data isn't cached, or if the cached data differs than what we
    // write, write it.
    if !cached || different {
        if let Ok(mut cache) = GPMEM_CACHE.lock() {
            cache[r as usize] = data;
        }
        GPMEM_CACHED_PRESENT.fetch_or(1u32 << r, Ordering::Relaxed);
        pmu_write_reg(reg ^ 0x80, data as i32, 0);
    }

    0
}

pub fn query_adc(mux: i32) -> i32 {
    let mut buf = [0u8; 2];
    let mut mux_masked: u32 = (mux & 0xF) as u32;
    let mut result: u32;

    result = pmu_get_reg(PMU_ADC_REG as i32) as u32;

    if mux == 3 {
        mux_masked |= 0x20;
        pmu_write_reg(PMU_MUXSEL_REG as i32, mux_masked as i32, 0);
        udelay(80000);
    }

    pmu_write_reg(PMU_MUXSEL_REG as i32, (mux_masked | 0x10) as i32, 0);

    let start_time = timer_get_system_microtime();
    loop {
        udelay(1000);
        if has_elapsed(start_time, 50000) != 0 {
            return -1;
        }

        result = pmu_get_reg(PMU_ADC_REG as i32) as u32;
        if result & 0x20 != 0 {
            break;
        }
    }

    pmu_get_regs(PMU_ADCVAL_REG as i32, buf.as_mut_ptr(), 2);
    pmu_write_reg(PMU_MUXSEL_REG as i32, 0, 0);

    ((buf[1] as i32) << 4) | (buf[0] as i32 & 0xF)
}

pub fn usbphy_charger_identify(sel: u8) {
    if sel > PMU_CHARGER_IDENTIFY_MAX as u8 {
        return;
    }

    clock_gate_switch(USB_CLOCKGATE_UNK1, ON);
    unsafe {
        let old = read_reg(USB_PHY, OPHYUNK3);
        write_reg(USB_PHY, OPHYUNK3, (old & !0x6) | ((sel as u32) * 2));
    }
    clock_gate_switch(USB_CLOCKGATE_UNK1, 0);
}

pub fn identify_usb_charger() -> PowerSupplyType {
    let mut dn: i32;
    let mut dp: i32;

    usbphy_charger_identify(PMU_CHARGER_IDENTIFY_DN as u8);
    udelay(2000);

    dn = query_adc(PMU_ADCMUX_USBCHARGER as i32);
    if dn < 0 {
        dn = 0;
    }

    usbphy_charger_identify(PMU_CHARGER_IDENTIFY_DP as u8);
    udelay(2000);

    dp = query_adc(PMU_ADCMUX_USBCHARGER as i32);
    if dp < 0 {
        dp = 0;
    }

    usbphy_charger_identify(PMU_CHARGER_IDENTIFY_NONE as u8);

    if dn < 99 || dp < 99 {
        return PowerSupplyType::PowerSupplyTypeUSBHost;
    }

    let x = (dn * 1000) / dp;

    if x <= 0x5E1 {
        PowerSupplyType::PowerSupplyTypeUSBBrick1000mA
    } else if x < 0x460 || x > 0x307 {
        PowerSupplyType::PowerSupplyTypeUSBHost
    } else {
        PowerSupplyType::PowerSupplyTypeUSBBrick2000mA
    }
}

pub fn pmu_get_power_supply() -> PowerSupplyType {
    let val = pmu_get_reg(PMU_POWERSUPPLY_REG as i32) as u8;

    if val & PMU_POWERSUPPLY_USB as u8 != 0 {
        identify_usb_charger()
    } else if val & PMU_POWERSUPPLY_FIREWIRE as u8 != 0 {
        PowerSupplyType::PowerSupplyTypeFirewire
    } else {
        PowerSupplyType::PowerSupplyTypeBattery
    }
}

pub fn pmu_get_battery_voltage() -> i32 {
    (pmu_get_reg(PMU_VOLTAGE_HIGH_REG as i32) << 8)
        | pmu_get_reg(PMU_VOLTAGE_LOW_REG as i32)
}

/// Register the C `MODULE_INIT_BOOT(pmu_init_boot)` and
/// `MODULE_INIT(pmu_init)` hooks.
pub fn register_init() {
    crate::init::register_boot_init(pmu_init_boot);
    crate::init::register_init(pmu_init);
}

pub fn register_commands() {
    fn cmd_poweroff(_argv: &[String]) -> u32 {
        pmu_poweroff();
        SUCCESS
    }

    fn cmd_pmu_voltage(_argv: &[String]) -> u32 {
        crate::util::buffer_printf(&format!(
            "battery voltage: {} mV\r\n",
            pmu_get_battery_voltage()
        ));
        SUCCESS
    }

    fn cmd_pmu_powersupply(_argv: &[String]) -> u32 {
        let power = pmu_get_power_supply();
        crate::util::buffer_printf("power supply type: ");
        match power {
            PowerSupplyType::PowerSupplyTypeError => {
                crate::util::buffer_printf("Unknown");
            }
            PowerSupplyType::PowerSupplyTypeBattery => {
                crate::util::buffer_printf("Battery");
            }
            PowerSupplyType::PowerSupplyTypeFirewire => {
                crate::util::buffer_printf("Firewire");
            }
            PowerSupplyType::PowerSupplyTypeUSBHost => {
                crate::util::buffer_printf("USB host");
            }
            PowerSupplyType::PowerSupplyTypeUSBBrick500mA => {
                crate::util::buffer_printf("500 mA brick");
            }
            PowerSupplyType::PowerSupplyTypeUSBBrick1000mA => {
                crate::util::buffer_printf("1000 mA brick");
            }
            PowerSupplyType::PowerSupplyTypeUSBBrick2000mA => {
                crate::util::buffer_printf("2000 mA brick");
            }
        }
        crate::util::buffer_printf("\r\n");
        SUCCESS
    }

    fn cmd_pmu_nvram(_argv: &[String]) -> u32 {
        let mut reg = 0u8;

        pmu_get_gpmem_reg(PMU_IBOOTSTATE as i32, &mut reg);
        crate::util::buffer_printf(&format!("0: [iBootState] {:02x}\r\n", reg));
        pmu_get_gpmem_reg(PMU_IBOOTDEBUG as i32, &mut reg);
        crate::util::buffer_printf(&format!("1: [iBootDebug] {:02x}\r\n", reg));
        pmu_get_gpmem_reg(PMU_IBOOTSTAGE as i32, &mut reg);
        crate::util::buffer_printf(&format!("2: [iBootStage] {:02x}\r\n", reg));
        pmu_get_gpmem_reg(PMU_IBOOTERRORCOUNT as i32, &mut reg);
        crate::util::buffer_printf(&format!("3: [iBootErrorCount] {:02x}\r\n", reg));
        pmu_get_gpmem_reg(PMU_IBOOTERRORSTAGE as i32, &mut reg);
        crate::util::buffer_printf(&format!("4: [iBootErrorStage] {:02x}\r\n", reg));

        SUCCESS
    }

    crate::commands::register_command(crate::commands::OpibCommand {
        name: "poweroff",
        description: "power off the device",
        routine: cmd_poweroff,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "pmu_voltage",
        description: "get the battery voltage",
        routine: cmd_pmu_voltage,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "pmu_powersupply",
        description: "get the power supply type",
        routine: cmd_pmu_powersupply,
    });
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "pmu_nvram",
        description: "list powernvram registers",
        routine: cmd_pmu_nvram,
    });
}
