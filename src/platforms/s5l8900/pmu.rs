//! Port of `plat-s5l8900/pmu.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::gpio::gpio_pin_output;
use super::i2c::{i2c_rx, i2c_tx};
use super::lcd::lcd_shutdown;
use super::platform::*;
use super::timer::udelay;
use crate::platforms::mmio::read_reg;
use core::sync::atomic::{AtomicU32, Ordering};
use crate::alloc::sync::Mutex;

static GPMEM_CACHED_PRESENT: AtomicU32 = AtomicU32::new(0);
static GPMEM_CACHE: Mutex<[u8; (PMU_MAXREG + 1) as usize]> = Mutex::new([0; (PMU_MAXREG + 1) as usize]);

pub fn pmu_init_boot() {
    pmu_charge_settings(1, 0, 0);
}

pub fn pmu_init() {
    pmu_set_iboot_stage(0);
}

pub fn pmu_write_oocshdwn(data: i32) {
    let registers = [2u8];
    let mut discard = [0u8; 5];
    let poweroff_data: [u8; 6] = [7, 0xAA, 0xFC, 0, 0, 0];
    i2c_rx(pmu_i2c_bus(), PMU_GETADDR as i32, registers.as_ptr(), 1, discard.as_mut_ptr(), 4);
    i2c_tx(pmu_i2c_bus(), PMU_SETADDR as i32, poweroff_data.as_ptr() as *mut u8, poweroff_data.len() as i32);
    pmu_write_reg(PMU_OOCSHDWN as i32, data, 0);
    loop {
        udelay(100_000);
    }
}

pub fn pmu_poweroff() {
    crate::openiboot::openiboot_shutdown();
    lcd_shutdown();
    pmu_gpio(radio_gpio_bb_on() as i32, 1, 0);
    pmu_write_reg(0x0d, 0x1, 0);
    pmu_write_reg(0x0f, 0x7, 0);
    pmu_write_reg(0x76, 0x80, 0);
    pmu_write_reg(PMU_OOCSHDWN as i32, 3, 0);
}

pub fn pmu_set_iboot_stage(stage: u8) {
    let mut state = 0u8;
    if pmu_get_gpmem_reg(PMU_IBOOTSTATE as i32, &mut state) == 0 && (state as i8) >= 0 {
        pmu_set_gpmem_reg(PMU_IBOOTSTAGE as i32, stage);
    }
}

pub fn pmu_get_gpmem_reg(reg: i32, out: &mut u8) -> i32 {
    if reg < 0 || reg > PMU_MAXREG as i32 {
        return -1;
    }
    let r = reg as u32;
    let present = GPMEM_CACHED_PRESENT.load(Ordering::Relaxed);
    if present & (1 << r) == 0 {
        let registers = [(r + 0x67) as u8];
        let mut value = 0u8;
        if i2c_rx(pmu_i2c_bus(), PMU_GETADDR as i32, registers.as_ptr(), 1, &mut value as *mut u8, 1) != 0 {
            return -1;
        }
        if let Ok(mut cache) = GPMEM_CACHE.lock() {
            cache[r as usize] = value;
        }
        GPMEM_CACHED_PRESENT.fetch_or(1 << r, Ordering::Relaxed);
    }
    if let Ok(cache) = GPMEM_CACHE.lock() {
        *out = cache[r as usize];
        0
    } else {
        -1
    }
}

pub fn pmu_set_gpmem_reg(reg: i32, data: u8) -> i32 {
    if pmu_write_reg(reg + 0x67, data as i32, 1) == 0 {
        if reg >= 0 && reg <= PMU_MAXREG as i32 {
            if let Ok(mut cache) = GPMEM_CACHE.lock() {
                cache[reg as usize] = data;
            }
            GPMEM_CACHED_PRESENT.fetch_or(1 << (reg as u32), Ordering::Relaxed);
        }
        0
    } else {
        -1
    }
}

pub fn pmu_get_reg(reg: i32) -> i32 {
    let registers = [reg as u8];
    let mut out = [0u8; 1];
    i2c_rx(pmu_i2c_bus(), PMU_GETADDR as i32, registers.as_ptr(), 1, out.as_mut_ptr(), 1);
    out[0] as i32
}

pub fn pmu_get_regs(reg: i32, out: &mut [u8], count: i32) -> i32 {
    let registers = [reg as u8];
    let n = count.max(0) as usize;
    if out.len() < n {
        return u32::MAX as i32;
    }
    i2c_rx(pmu_i2c_bus(), PMU_GETADDR as i32, registers.as_ptr(), 1, out.as_mut_ptr(), n as i32) as i32
}

pub fn pmu_write_reg(reg: i32, data: i32, verify: i32) -> i32 {
    let mut command = [reg as u8, data as u8];
    i2c_tx(pmu_i2c_bus(), PMU_SETADDR as i32, command.as_mut_ptr(), 2);
    if verify == 0 {
        return 0;
    }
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

pub fn query_adc(flags: i32) -> i32 {
    pmu_write_reg(PMU_ADCC3 as i32, 0, 0);
    pmu_write_reg(PMU_ADCC3 as i32, 0, 0);
    udelay(30);
    pmu_write_reg(PMU_ADCC2 as i32, 0, 0);
    pmu_write_reg(
        PMU_ADCC1 as i32,
        (PMU_ADCC1_ADCSTART
            | (PMU_ADCC1_ADC_AV_16 << PMU_ADCC1_ADC_AV_SHIFT)
            | (PMU_ADCC1_ADCINMUX_BATSNS_DIV << PMU_ADCC1_ADCINMUX_SHIFT)) as i32
            | flags,
        0,
    );
    udelay(30000);
    let lower = pmu_get_reg(PMU_ADCS3 as i32);
    if lower & 0x80 == 0x80 {
        let upper = pmu_get_reg(PMU_ADCS1 as i32);
        ((upper << 2) | (lower & 0x3)) * 6000 / 1023
    } else {
        -1
    }
}

pub fn pmu_get_battery_voltage() -> i32 { query_adc(0) }

fn bcd_to_int(bcd: i32) -> i32 {
    (bcd & 0xF) + (((bcd >> 4) & 0xF) * 10)
}

pub fn get_dayofweek_str(day: i32) -> Option<&'static str> {
    match day {
        0 => Some("Sunday"), 1 => Some("Monday"), 2 => Some("Tuesday"), 3 => Some("Wednesday"),
        4 => Some("Thursday"), 5 => Some("Friday"), 6 => Some("Saturday"), _ => None,
    }
}

const DAYS_IN_MONTHS_LEAP_YEAR: [i32; 12] = [0, 31, 60, 91, 121, 152, 182, 213, 244, 274, 305, 335];
const DAYS_IN_MONTHS: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

pub fn pmu_get_epoch() -> u64 {
    let mut rtc_data = [0u8; 7];
    let mut rtc_data2 = [0u8; 7];
    loop {
        pmu_get_regs(PMU_RTCSC as i32, &mut rtc_data, 7);
        pmu_get_regs(PMU_RTCSC as i32, &mut rtc_data2, 7);
        if rtc_data2[0] == rtc_data[0] { break; }
    }
    let mut secs = bcd_to_int((rtc_data[0] & PMU_RTCSC_MASK as u8) as i32) as u64;
    secs += 60 * bcd_to_int((rtc_data[1] & PMU_RTCMN_MASK as u8) as i32) as u64;
    secs += 3600 * bcd_to_int((rtc_data[2] & PMU_RTCHR_MASK as u8) as i32) as u64;
    let mut days = bcd_to_int((rtc_data[4] & PMU_RTCDT_MASK as u8) as i32) - 1;
    let years = 2000 + bcd_to_int((rtc_data[6] & PMU_RTCYR_MASK as u8) as i32);
    for i in 1970..years {
        days += if (i & 3) != 0 { 365 } else { 366 };
    }
    let month = ((rtc_data[5] & PMU_RTCMT_MASK as u8) as i32).clamp(1, 12) as usize - 1;
    days += if (years & 3) != 0 { DAYS_IN_MONTHS[month] } else { DAYS_IN_MONTHS_LEAP_YEAR[month] };
    secs += (days as u64) * 86400;
    let offset = unsafe { read_reg(0, 0) } as i32;
    secs = secs.wrapping_add(offset as i64 as u64);
    secs
}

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
    let mut epoch = epoch as i64;
    let mut dec = 0i64;
    let mut days_since_1970 = 0i64;
    let mut i = 1970i32;
    while epoch >= dec {
        epoch -= dec;
        if (i & 3) != 0 {
            dec = 365 * 86400;
            if epoch >= dec { days_since_1970 += 365i64; }
        } else {
            dec = 366 * 86400;
            if epoch >= dec { days_since_1970 += 366i64; }
        }
        i += 1;
    }
    *year = i - 1;
    let months = if ((i - 1) & 3) != 0 { &DAYS_IN_MONTHS } else { &DAYS_IN_MONTHS_LEAP_YEAR };
    *month = 1;
    for m in 0..12 {
        let d = (months[m] as i64) * 86400;
        if epoch < d {
            let prev = if m == 0 { 0 } else { months[m - 1] } as i64;
            days_since_1970 += prev as i64;
            epoch -= prev * 86400;
            *month = m as i32;
            break;
        }
    }
    for d in 0..31 {
        if epoch < 86400 { *day = d + 1; days_since_1970 += d as i64; break; }
        epoch -= 86400;
    }
    *day_of_week = ((days_since_1970 + 4) % 7) as i32;
    for h in 0..24 {
        if epoch < 3600 { *hour = h; break; }
        epoch -= 3600;
    }
    for m in 0..60 {
        if epoch < 60 { *minute = m; break; }
        epoch -= 60;
    }
    *second = epoch as i32;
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
    gpio_pin_output(pmu_gpio_charger_identify_dn() as i32, 1);
    let mut dn = query_adc((PMU_ADCC1_ADCINMUX_ADCIN2_DIV << PMU_ADCC1_ADCINMUX_SHIFT) as i32);
    if dn < 0 { dn = 0; }
    gpio_pin_output(pmu_gpio_charger_identify_dn() as i32, 0);
    gpio_pin_output(pmu_gpio_charger_identify_dp() as i32, 1);
    let mut dp = query_adc((PMU_ADCC1_ADCINMUX_ADCIN2_DIV << PMU_ADCC1_ADCINMUX_SHIFT) as i32);
    if dp < 0 { dp = 0; }
    gpio_pin_output(pmu_gpio_charger_identify_dp() as i32, 0);
    if dn < 99 || dp < 99 { return PowerSupplyTypeUSBHost; }
    if dp == 0 { return PowerSupplyTypeUSBHost; }
    let x = (dn * 1000) / dp;
    if (x - 1291) <= 214 { return PowerSupplyTypeUSBBrick1000mA; }
    if (x - 901) <= 219 && dn <= 367 { return PowerSupplyTypeUSBBrick500mA; }
    PowerSupplyTypeUSBHost
}

pub fn pmu_get_power_supply() -> PowerSupplyType {
    let mbcs1 = pmu_get_reg(PMU_MBCS1 as i32);
    if mbcs1 & (PMU_MBCS1_ADAPTPRES as i32) != 0 {
        PowerSupplyTypeFirewire
    } else if mbcs1 & (PMU_MBCS1_USBOK as i32) != 0 {
        identify_usb_charger()
    } else {
        PowerSupplyTypeBattery
    }
}

pub fn pmu_charge_settings(use_usb: i32, suspend_usb: i32, stop_charger: i32) {
    let ty = pmu_get_power_supply();
    let suspend = if ty != PowerSupplyTypeUSBHost { 0 } else { suspend_usb };
    gpio_pin_output(PMU_GPIO_CHARGER_USB_SUSPEND as i32, if suspend != 0 { 1 } else { 0 });
    if stop_charger != 0 {
        gpio_pin_output(PMU_GPIO_CHARGER_SUSPEND as i32, 1);
        gpio_pin_output(PMU_GPIO_CHARGER_SHUTDOWN as i32, 1);
    } else {
        gpio_pin_output(PMU_GPIO_CHARGER_SUSPEND as i32, 0);
        gpio_pin_output(PMU_GPIO_CHARGER_SHUTDOWN as i32, 0);
    }
    if ty == PowerSupplyTypeUSBBrick500mA || ty == PowerSupplyTypeUSBBrick1000mA || (ty == PowerSupplyTypeUSBHost && use_usb != 0) {
        gpio_pin_output(PMU_GPIO_CHARGER_USB_500_1000 as i32, 1);
    } else {
        gpio_pin_output(PMU_GPIO_CHARGER_USB_500_1000 as i32, 0);
    }
    if ty == PowerSupplyTypeUSBBrick1000mA {
        gpio_pin_output(PMU_GPIO_CHARGER_USB_1000 as i32, 1);
    } else {
        gpio_pin_output(PMU_GPIO_CHARGER_USB_1000 as i32, 0);
    }
}

pub fn pmu_gpio(gpio: i32, is_output: i32, value: i32) -> i32 {
    if !(1..=3).contains(&gpio) { return -1; }
    let mask = 1 << (gpio - 1);
    pmu_write_reg(PMU_GPIO1CFG as i32 + (gpio - 1), if value == 0 { 0 } else { 0x7 }, 0);
    if is_output != 0 {
        pmu_write_reg(PMU_GPIOCTL as i32, pmu_get_reg(PMU_GPIOCTL as i32) & !mask, 0);
    } else {
        pmu_write_reg(PMU_GPIOCTL as i32, pmu_get_reg(PMU_GPIOCTL as i32) | mask, 0);
    }
    0
}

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
        let p = pmu_get_power_supply();
        crate::util::buffer_printf(&format!("power supply type: {:?}\r\n", p));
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
            ("iBootState", PMU_IBOOTSTATE), ("iBootDebug", PMU_IBOOTDEBUG), ("iBootStage", PMU_IBOOTSTAGE),
            ("iBootErrorCount", PMU_IBOOTERRORCOUNT), ("iBootErrorStage", PMU_IBOOTERRORSTAGE),
        ].iter().enumerate() {
            let mut reg_val = 0u8;
            pmu_get_gpmem_reg(*reg as i32, &mut reg_val);
            crate::util::buffer_printf(&format!("{}: [{}] {:02x}\r\n", i, name, reg_val));
        }
        0
    }
    for (name, desc, routine) in [
        ("time", "display the current time according to the RTC", cmd_time as crate::commands::CommandRoutine),
        ("poweroff", "power off the device", cmd_poweroff),
        ("pmu_voltage", "get the battery voltage", cmd_pmu_voltage),
        ("pmu_powersupply", "get the power supply type", cmd_pmu_powersupply),
        ("pmu_charge", "turn on and off the power charger", cmd_pmu_charge),
        ("pmu_nvram", "list powernvram registers", cmd_pmu_nvram),
    ] {
        crate::commands::register_command(crate::commands::OpibCommand { name, description: desc, routine });
    }
}
