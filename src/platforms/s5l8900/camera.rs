//! Port of `plat-s5l8900/camera.c`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use super::gpio::{gpio_custom_io, gpio_pin_output};
use super::i2c::i2c_rx;
use super::platform::*;
use super::timer::udelay;

fn camera_readw(addr: u16) -> u16 {
    let registers = [(addr >> 8) as u8, addr as u8];
    let mut buffer = [0xDEu8, 0xADu8];
    i2c_rx(1, CAMERA_ADDR as i32, registers.as_ptr(), 2, buffer.as_mut_ptr(), 2);
    ((buffer[0] as u16) << 8) | buffer[1] as u16
}

pub fn camera_setup() -> i32 {
    gpio_custom_io(CAMERA_GPIO_CLOCK_ENABLE as i32, 0x02);
    gpio_pin_output(CAMERA_GPIO_POWER_ON as i32, 1);
    gpio_pin_output(CAMERA_GPIO_STANDBY as i32, 1);
    gpio_pin_output(CAMERA_GPIO_RESET as i32, 0);
    udelay(1000);
    gpio_pin_output(CAMERA_GPIO_STANDBY as i32, 0);
    gpio_pin_output(CAMERA_GPIO_RESET as i32, 1);
    udelay(1000);
    let model_id = camera_readw(0x3000);
    if model_id != 0x1580 {
        crate::util::buffer_printf(&format!(
            "camera: unrecognized sensor model ID = 0x{:x}!\r\n",
            model_id
        ));
        return -1;
    }
    crate::util::buffer_printf(&format!("camera: sensor model ID = 0x{:x}\r\n", model_id));
    0
}

pub fn camera_init() {
    camera_setup();
}
