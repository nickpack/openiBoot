//! Port of `plat-s5l8720/pmu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::clcd::lcd_shutdown;
use super::i2c::{i2c_rx, i2c_tx};
use super::platform::*;
use super::timer::{has_elapsed, timer_get_system_microtime, udelay};
use super::usbphy::{usb_set_charger_identification_mode, USBChargerIdentificationDN, USBChargerIdentificationDP, USBChargerIdentificationNone};
use crate::platforms::types::PowerSupplyType;
use core::sync::atomic::{AtomicU32, Ordering};
use crate::alloc::sync::Mutex;

static GPMEM_CACHED_PRESENT: AtomicU32 = AtomicU32::new(0);
static GPMEM_CACHE: Mutex<[u8; (PMU_MAXREG + 1) as usize]> = Mutex::new([0; (PMU_MAXREG + 1) as usize]);

pub fn pmu_init_boot() {}

pub fn pmu_init() {
    pmu_set_iboot_stage(0);
}

pub fn pmu_write_oocshdwn(data: i32) {
    let registers = [1u8];
    let mut discard = [0u8; 5];
    let poweroff_data: [u8; 4] = [7, 0xD1, 0xFF, 0xF0];
    i2c_rx(PMU_I2C_BUS as i32, PMU_GETADDR as i32, registers.as_ptr(), 1, discard.as_mut_ptr(), 3);
    i2c_tx(PMU_I2C_BUS as i32, PMU_SETADDR as i32, poweroff_data.as_ptr() as *mut u8, poweroff_data.len() as i32);
    pmu_write_reg(PMU_OOCSHDWN as i32, data, 0);
    crate::arch_arm::arm::enter_critical_section();
    #[cfg(target_arch = "arm")]
    loop { udelay(100_000); }
    #[cfg(not(target_arch = "arm"))]
    {
        // Host simulation: do not block forever waiting for poweroff.
        let _ = udelay;
    }
}

pub fn pmu_poweroff() {
    crate::openiboot::openiboot_shutdown();
    pmu_write_oocshdwn(PMU_OOCSHDWN_GOSTBY as i32);
    lcd_shutdown();
}

pub fn pmu_set_iboot_stage(stage: u8) {
    let mut state = 0u8;
    if pmu_get_gpmem_reg(PMU_IBOOTSTATE as i32, &mut state) == 0 && (state as i8) >= 0 {
        pmu_set_gpmem_reg(PMU_IBOOTSTAGE as i32, stage);
    }
}

pub fn pmu_get_gpmem_reg(reg: i32, out: &mut u8) -> i32 {
    if reg < 0 || reg > PMU_MAXREG as i32 { return -1; }
    let r = reg as u32;
    let bit = 1u32.checked_shl(r).unwrap_or(0);
    let present = GPMEM_CACHED_PRESENT.load(Ordering::Relaxed);
    if present & bit == 0 {
        let registers = [(r + 0x67) as u8];
        let mut value = 0u8;
        if i2c_rx(PMU_I2C_BUS as i32, PMU_GETADDR as i32, registers.as_ptr(), 1, &mut value as *mut u8, 1) != 0 { return -1; }
        if let Ok(mut cache) = GPMEM_CACHE.lock() { cache[r as usize] = value; }
        GPMEM_CACHED_PRESENT.fetch_or(bit, Ordering::Relaxed);
    }
    if let Ok(cache) = GPMEM_CACHE.lock() { *out = cache[r as usize]; 0 } else { -1 }
}

pub fn pmu_set_gpmem_reg(reg: i32, data: u8) -> i32 {
    if pmu_write_reg(reg + 0x67, data as i32, 1) == 0 {
        if reg >= 0 && reg <= PMU_MAXREG as i32 {
            if let Ok(mut cache) = GPMEM_CACHE.lock() { cache[reg as usize] = data; }
            let bit = 1u32.checked_shl(reg as u32).unwrap_or(0);
            GPMEM_CACHED_PRESENT.fetch_or(bit, Ordering::Relaxed);
        }
        0
    } else { -1 }
}

pub fn pmu_get_reg(reg: i32) -> i32 {
    let registers = [reg as u8];
    let mut out = [0u8; 1];
    i2c_rx(PMU_I2C_BUS as i32, PMU_GETADDR as i32, registers.as_ptr(), 1, out.as_mut_ptr(), 1);
    out[0] as i32
}

pub fn pmu_get_regs(reg: i32, out: &mut [u8], count: i32) -> i32 {
    let registers = [reg as u8];
    let n = count.max(0) as usize;
    if out.len() < n { return u32::MAX as i32; }
    i2c_rx(PMU_I2C_BUS as i32, PMU_GETADDR as i32, registers.as_ptr(), 1, out.as_mut_ptr(), n as i32) as i32
}

pub fn pmu_write_reg(reg: i32, data: i32, verify: i32) -> i32 {
    let mut command = [reg as u8, data as u8];
    i2c_tx(PMU_I2C_BUS as i32, PMU_SETADDR as i32, command.as_mut_ptr(), 2);
    if verify == 0 { return 0; }
    let mut out = [0u8; 1];
    pmu_get_regs(reg, &mut out, 1);
    if out[0] as i32 == data { 0 } else { -1 }
}

pub fn pmu_write_regs(regs: &[PMURegisterData], num: i32) -> i32 {
    for i in 0..num.max(0) as usize {
        if i >= regs.len() { break; }
        pmu_write_reg(regs[i].reg as i32, regs[i].data as i32, 1);
    }
    0
}

pub fn query_adc(flags: i32, result: &mut u32) -> i32 {
    let _ = pmu_get_reg(PMU_ADCSTS as i32);
    if flags == 0x3 {
        pmu_write_reg(PMU_ADCCON as i32, flags | 0x20, 0);
        udelay(80000);
    }
    pmu_write_reg(PMU_ADCCON as i32, flags | 0x10, 0);
    let start = timer_get_system_microtime();
    while pmu_get_reg(PMU_ADCSTS as i32) & 0x2 == 0 {
        if has_elapsed(start, 40000) != 0 { return -1; }
    }
    let mut out = [0u8; 2];
    pmu_get_regs(PMU_ADCOUT1 as i32, &mut out, 2);
    *result = ((out[1] as u32) << 2) | ((out[0] as u32) & 0x3);
    0
}

pub fn pmu_get_battery_voltage() -> i32 {
    (pmu_get_reg(PMU_VOLTAGE1 as i32) << 8) | pmu_get_reg(PMU_VOLTAGE2 as i32)
}

#[allow(dead_code)]
fn bcd_to_int(_bcd: i32) -> i32 { 0 }

pub fn get_dayofweek_str(day: i32) -> Option<&'static str> {
    match day {
        0 => Some("Sunday"), 1 => Some("Monday"), 2 => Some("Tuesday"), 3 => Some("Wednesday"),
        4 => Some("Thursday"), 5 => Some("Friday"), 6 => Some("Saturday"), _ => None,
    }
}

pub fn pmu_get_epoch() -> u64 { 0 }

pub fn epoch_to_date(
    epoch: u64,
    year: &mut i32,
    month: &mut i32,
    day: &mut i32,
    day_of_week: &mut i32,
    hour: &mut i32,
    minute: &mut i32,
    second: &mut i32,
) {
    let secs = epoch;
    *second = (secs % 60) as i32;
    *minute = ((secs / 60) % 60) as i32;
    *hour = ((secs / 3600) % 24) as i32;
    let days = (secs / 86400) as i64;
    *day_of_week = ((days + 4) % 7) as i32;
    let mut y = 1970i32;
    let mut d = days;
    loop {
        let leap = (y & 3) == 0;
        let yd = if leap { 366 } else { 365 };
        if d < yd { break; }
        d -= yd;
        y += 1;
    }
    *year = y;
    let months = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut m = 1i32;
    for (idx, &mlen) in months.iter().enumerate() {
        let len = if idx == 1 && (y & 3) == 0 { 29 } else { mlen };
        if d < len as i64 { break; }
        d -= len as i64;
        m += 1;
    }
    *month = m;
    *day = d as i32 + 1;
}

pub fn pmu_date(
    year: &mut i32,
    month: &mut i32,
    day: &mut i32,
    day_of_week: &mut i32,
    hour: &mut i32,
    minute: &mut i32,
    second: &mut i32,
) {
    epoch_to_date(pmu_get_epoch(), year, month, day, day_of_week, hour, minute, second);
}

fn identify_usb_charger() -> PowerSupplyType {
    let mut dn = 0u32;
    let mut dp = 0u32;
    usb_set_charger_identification_mode(USBChargerIdentificationDN);
    udelay(2000);
    if query_adc(6, &mut dn) != 0 { dn = 0; }
    usb_set_charger_identification_mode(USBChargerIdentificationDP);
    udelay(2000);
    if query_adc(6, &mut dp) != 0 { dp = 0; }
    usb_set_charger_identification_mode(USBChargerIdentificationNone);
    if dn < 0xCC || dp < 0xCC { return PowerSupplyType::PowerSupplyTypeUSBHost; }
    let x = (dn.wrapping_mul(1000) / dp) as i32;
    if x - 1291 <= 214 { return PowerSupplyType::PowerSupplyTypeUSBBrick1000mA; }
    if x - 901 <= 219 && dp <= 479 { return PowerSupplyType::PowerSupplyTypeUSBBrick500mA; }
    PowerSupplyType::PowerSupplyTypeUSBHost
}

pub fn pmu_get_power_supply() -> PowerSupplyType {
    if pmu_get_reg(0x4) & (1 << 3) != 0 {
        identify_usb_charger()
    } else if pmu_get_reg(0x6) & (1 << 3) != 0 {
        PowerSupplyType::PowerSupplyTypeFirewire
    } else {
        PowerSupplyType::PowerSupplyTypeBattery
    }
}

pub fn pmu_charge_settings(_use_usb: i32, _suspend_usb: i32, _stop_charger: i32) {}
pub fn pmu_gpio(_gpio: i32, _is_output: i32, _value: i32) -> i32 { 0 }

pub fn register_commands() {
    fn cmd_time(_argv: &[String]) -> u32 {
        let (mut y, mut mo, mut d, mut dow, mut h, mut mi, mut s) = (0, 0, 0, 0, 0, 0, 0);
        pmu_date(&mut y, &mut mo, &mut d, &mut dow, &mut h, &mut mi, &mut s);
        crate::util::buffer_printf(&format!(
            "Current time: {:02}:{:02}:{:02}, {} {:02}/{:02}/{:02} GMT\r\n",
            h, mi, s, get_dayofweek_str(dow).unwrap_or("Unknown"), mo, d, y
        ));
        0
    }
    fn cmd_poweroff(_argv: &[String]) -> u32 { pmu_poweroff(); 0 }
    fn cmd_pmu_voltage(_argv: &[String]) -> u32 {
        crate::util::buffer_printf(&format!("battery voltage: {} mV\r\n", pmu_get_battery_voltage()));
        0
    }
    fn cmd_pmu_powersupply(_argv: &[String]) -> u32 {
        let power = pmu_get_power_supply();
        let name = match power {
            PowerSupplyType::PowerSupplyTypeError => "Unknown",
            PowerSupplyType::PowerSupplyTypeBattery => "Battery",
            PowerSupplyType::PowerSupplyTypeFirewire => "Firewire",
            PowerSupplyType::PowerSupplyTypeUSBHost => "USB host",
            PowerSupplyType::PowerSupplyTypeUSBBrick500mA => "500 mA brick",
            PowerSupplyType::PowerSupplyTypeUSBBrick1000mA => "1000 mA brick",
            PowerSupplyType::PowerSupplyTypeUSBBrick2000mA => "2000 mA brick",
        };
        crate::util::buffer_printf(&format!("power supply type: {}\r\n", name));
        0
    }
    fn cmd_pmu_charge(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            crate::util::buffer_printf(&format!("Usage: {} <on|off>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        if argv[1] == "on" {
            pmu_charge_settings(1, 0, 0);
            crate::util::buffer_printf("Charger on\r\n");
        } else if argv[1] == "off" {
            pmu_charge_settings(0, 0, 1);
            crate::util::buffer_printf("Charger off\r\n");
        } else {
            crate::util::buffer_printf(&format!("Usage: {} <on|off>\r\n", argv[0]));
            return crate::error::EINVAL;
        }
        0
    }
    fn cmd_pmu_nvram(_argv: &[String]) -> u32 {
        for (i, (name, reg)) in [
            ("iBootState", PMU_IBOOTSTATE),
            ("iBootDebug", PMU_IBOOTDEBUG),
            ("iBootStage", PMU_IBOOTSTAGE),
            ("iBootErrorCount", PMU_IBOOTERRORCOUNT),
            ("iBootErrorStage", PMU_IBOOTERRORSTAGE),
        ].iter().enumerate() {
            let mut reg_val = 0u8;
            pmu_get_gpmem_reg(*reg as i32, &mut reg_val);
            crate::util::buffer_printf(&format!("{}: [{}] {:02x}\r\n", i, name, reg_val));
        }
        0
    }
    for (name, description, routine) in [
        ("time", "display the current time according to the RTC", cmd_time as crate::commands::CommandRoutine),
        ("poweroff", "power off the device", cmd_poweroff),
        ("pmu_voltage", "get the battery voltage", cmd_pmu_voltage),
        ("pmu_powersupply", "get the power supply type", cmd_pmu_powersupply),
        ("pmu_charge", "turn on and off the power charger", cmd_pmu_charge),
        ("pmu_nvram", "list powernvram registers", cmd_pmu_nvram),
    ] {
        crate::commands::register_command(crate::commands::OpibCommand { name, description, routine });
    }
}
