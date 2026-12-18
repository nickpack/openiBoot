//! Port of `plat-a4/accel.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::i2c::{i2c_rx, i2c_tx};
use super::platform::*;

pub fn accel_get_reg(reg: i32) -> i32 {
    let registers = [reg as u8];
    let mut out = [0u8];
    i2c_rx(
        ACCEL_I2C_BUS as i32,
        ACCEL_GETADDR as i32,
        registers.as_ptr(),
        1,
        out.as_mut_ptr(),
        1,
    );
    out[0] as i32
}

pub fn accel_write_reg(reg: i32, data: i32, verify: i32) -> i32 {
    let mut command = [reg as u8, data as u8];
    i2c_tx(
        ACCEL_I2C_BUS as i32,
        ACCEL_SETADDR as i32,
        command.as_mut_ptr(),
        2,
    );
    if verify == 0 {
        return 0;
    }
    let accel_reg = [reg as u8];
    let mut buffer = [0u8];
    i2c_rx(
        ACCEL_I2C_BUS as i32,
        ACCEL_GETADDR as i32,
        accel_reg.as_ptr(),
        1,
        buffer.as_mut_ptr(),
        1,
    );
    if buffer[0] as i32 == data { 0 } else { -1 }
}

pub fn accel_init() {
    let whoami = accel_get_reg(ACCEL_WHOAMI as i32);
    if whoami != ACCEL_WHOAMI_VALUE as i32 {
        crate::util::buffer_printf("accel: incorrect whoami value\n");
        return;
    }

    accel_write_reg(ACCEL_CTRL_REG2 as i32, ACCEL_CTRL_REG2_BOOT as i32, 0);
    accel_write_reg(
        ACCEL_CTRL_REG1 as i32,
        (ACCEL_CTRL_REG1_PM0 | ACCEL_CTRL_REG1_XEN | ACCEL_CTRL_REG1_YEN | ACCEL_CTRL_REG1_ZEN)
            as i32,
        0,
    );
}

pub fn accel_get_x() -> i32 {
    accel_get_reg(ACCEL_OUTX as i32) as i8 as i32
}

pub fn accel_get_y() -> i32 {
    accel_get_reg(ACCEL_OUTY as i32) as i8 as i32
}

pub fn accel_get_z() -> i32 {
    accel_get_reg(ACCEL_OUTZ as i32) as i8 as i32
}

/// Register the module init hook (the C `MODULE_INIT(accel_init)`).
pub fn register_init() {
    crate::init::register_init(accel_init);
}

pub fn register_commands() {
    fn cmd_accel(_argv: &[String]) -> u32 {
        let x = accel_get_x();
        let y = accel_get_y();
        let z = accel_get_z();
        crate::util::buffer_printf(&format!("x: {}, y: {}, z: {}\r\n", x, y, z));
        crate::error::SUCCESS
    }
    crate::commands::register_command(crate::commands::OpibCommand {
        name: "accel",
        description: "display accelerometer data",
        routine: cmd_accel,
    });
}
