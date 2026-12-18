//! Register and bitfield definitions for the S5L8900, ported from
//! `plat-s5l8900/includes/hardware/*.h`.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::platforms::{
    device_is_ipad_1g, device_is_iphone_2g, device_is_iphone_3g, device_is_iphone4,
    device_is_ipod_touch_1g,
};

// ---------------------------------------------------------------------------
// Memory / system constants (s5l8900.h)
// ---------------------------------------------------------------------------
pub const MEMORY_START: u32 = 0x0000_0000;
pub const MEMORY_END: u32 = 0xFFFF_FFFF;
pub const LARGE_MEMORY_START: u32 = 0x0800_0000;
pub const RAM_START: u32 = 0x0000_0000;
pub const RAM_END: u32 = 0x0800_0000;
pub const MEMORY_HIGHER: u32 = 0x8000_0000;
pub const EXCEPTION_VECTOR: u32 = MEMORY_START;
pub const OPENIBOOT_LOAD: u32 = 0x0000_0000;
pub const PAGE_TABLE: u32 = RAM_END - 0x4000;
pub const HEAP_START: u32 = LARGE_MEMORY_START + 0x0200_0000;
pub const PERIPHERAL_PORT: u32 = 0x3800_0000;
pub fn amc0() -> u32 {
    if device_is_iphone_3g() { 0x3850_0000 } else { 0x2200_0000 }
}
pub fn rom() -> u32 {
    if device_is_iphone_3g() { 0x5000_0000 } else { 0x2000_0000 }
}
pub const WDT_CTRL: u32 = 0x3E30_0000;
pub const WDT_CNT: u32 = 0x3E30_0004;
pub const WDT_INT: u32 = 0x33;
pub const EDRAM_CLOCKGATE: u32 = 0x1B;
pub const WDT_ENABLE: u32 = 0x100000;
pub const WDT_PRE_SHIFT: u32 = 16;
pub const WDT_PRE_MASK: u32 = 0xF;
pub const WDT_CS_SHIFT: u32 = 12;
pub const WDT_CS_MASK: u32 = 0x7;
pub const WDT_CLR: u32 = 0xA00;
pub const WDT_DIS: u32 = 0xA5;
pub const WDT_INT_EN: u32 = 0x8000;
pub const DMA_ALIGN: u32 = 0x40;

// ---------------------------------------------------------------------------
// Clock (clock.h)
// ---------------------------------------------------------------------------
pub const CLOCK0: u32 = 0x3810_0000;
pub const CLOCK0_CONFIG: u32 = 0x0;
pub const CLOCK0_ADJ1: u32 = 0x8;
pub const CLOCK0_ADJ2: u32 = 0x404;
pub const CLOCK0_ADJ_MASK: u32 = 0xFFFF_F000;
pub const CLOCK_BASE_DIVISOR_MASK: u32 = 0x7;
pub const CLOCK_BASE_DIVISOR_0: u32 = 0x1;
pub const CLOCK_BASE_DIVISOR_1: u32 = 0x3;
pub const CLOCK_BASE_DIVISOR_2: u32 = 0x5;
pub const CLOCK_BASE_DIVISOR_3: u32 = 0;
pub const NUM_PLL: usize = 4;
pub const FREQUENCY_BASE: u32 = 12_000_000;
pub const PLL0_INFREQ_DIV: u32 = FREQUENCY_BASE;
pub const PLL1_INFREQ_DIV: u32 = FREQUENCY_BASE;
pub const PLL2_INFREQ_DIV: u32 = FREQUENCY_BASE;
pub const PLL3_INFREQ_DIV: u32 = 13_500_000;
pub const PLL0_INFREQ_MULT: u32 = 0x4000;
pub const PLL1_INFREQ_MULT: u32 = 0x4000;
pub const PLL2_INFREQ_MULT: u32 = 0x4000;
pub const PLL3_INFREQ_MULT: u32 = FREQUENCY_BASE;
pub const CLOCK1: u32 = 0x3C50_0000;
pub const CLOCK1_CONFIG0: u32 = 0x0;
pub const CLOCK1_CONFIG1: u32 = 0x4;
pub const CLOCK1_CONFIG2: u32 = 0x8;
pub const CLOCK1_PLL0CON: u32 = 0x20;
pub const CLOCK1_PLL1CON: u32 = 0x24;
pub const CLOCK1_PLL2CON: u32 = 0x28;
pub const CLOCK1_PLL3CON: u32 = 0x2C;
pub const CLOCK1_PLL0LCNT: u32 = 0x30;
pub const CLOCK1_PLL1LCNT: u32 = 0x34;
pub const CLOCK1_PLL2LCNT: u32 = 0x38;
pub const CLOCK1_PLL3LCNT: u32 = 0x3C;
pub const CLOCK1_PLLLOCK: u32 = 0x40;
pub const CLOCK1_PLLMODE: u32 = 0x44;
pub const CLOCK1_CL2_GATES: u32 = 0x48;
pub const CLOCK1_CL3_GATES: u32 = 0x4C;

// ---------------------------------------------------------------------------
// UART (uart.h)
// ---------------------------------------------------------------------------
pub const UART: u32 = 0x3CC0_0000;
pub const UART0: u32 = 0x0;
pub const UART1: u32 = 0x4000;
pub const UART2: u32 = 0x8000;
pub const UART3: u32 = 0xC000;
pub const UART4: u32 = 0x10000;
pub const UART_ULCON: u32 = 0x0;
pub const UART_UCON: u32 = 0x4;
pub const UART_UFCON: u32 = 0x8;
pub const UART_UMCON: u32 = 0xC;
pub const UART_UTRSTAT: u32 = 0x10;
pub const UART_UERSTAT: u32 = 0x14;
pub const UART_UFSTAT: u32 = 0x18;
pub const UART_UMSTAT: u32 = 0x1C;
pub const UART_UTXH: u32 = 0x20;
pub const UART_URXH: u32 = 0x24;
pub const UART_UBAUD: u32 = 0x28;
pub const UART_UDIVSLOT: u32 = 0x2C;
pub const NUM_UARTS: usize = 5;
pub const UART_CLOCKGATE: u32 = 0x29;
pub const UART_CLOCK_SELECTION_MASK: u32 = 0x3 << 10;
pub const UART_CLOCK_SELECTION_SHIFT: u32 = 10;
pub const UART_UCON_UNKMASK: u32 = 0x7000;
pub const UART_UCON_LOOPBACKMODE: u32 = 1 << 5;
pub const UART_UCON_RXMODE_SHIFT: u32 = 0;
pub const UART_UCON_RXMODE_MASK: u32 = 0x3 << 0;
pub const UART_UCON_TXMODE_SHIFT: u32 = 2;
pub const UART_UCON_TXMODE_MASK: u32 = 0x3 << 2;
pub const UART_FIFO_RESET_TX: u32 = 0x4;
pub const UART_FIFO_RESET_RX: u32 = 0x2;
pub const UART_FIFO_ENABLE: u32 = 0x1;
pub const UART_DIVVAL_MASK: u32 = 0xFFFF;
pub const UART_SAMPLERATE_MASK: u32 = 0x3 << 16;
pub const UART_SAMPLERATE_SHIFT: u32 = 16;
pub const UART_UCON_MODE_DISABLE: u32 = 0;
pub const UART_UCON_MODE_IRQORPOLL: u32 = 1;
pub const UART_UCON_MODE_DMA0: u32 = 2;
pub const UART_UCON_MODE_DMA1: u32 = 3;
pub const UART_CLOCK_PCLK: u32 = 0;
pub const UART_CLOCK_EXT_UCLK0: u32 = 1;
pub const UART_CLOCK_EXT_UCLK1: u32 = 3;
pub const UART_SAMPLERATE_4: u32 = 2;
pub const UART_SAMPLERATE_8: u32 = 1;
pub const UART_SAMPLERATE_16: u32 = 0;
pub const UART_UMCON_AFC_BIT: u32 = 0x10;
pub const UART_UMCON_NRTS_BIT: u32 = 0x1;
pub const UART_UTRSTAT_TRANSMITTEREMPTY: u32 = 0x4;
pub const UART_UTRSTAT_RECEIVEDATAREADY: u32 = 0x1;
pub const UART_UMSTAT_CTS: u32 = 1;
pub const UART_UFSTAT_TXFIFO_FULL: u32 = 1 << 9;
pub const UART_UFSTAT_RXFIFO_FULL: u32 = 1 << 8;
pub const UART_UFSTAT_TXCOUNT_SHIFT: u32 = 4;
pub const UART_UFSTAT_TXCOUNT_MASK: u32 = 0xF << 4;
pub const UART_UFSTAT_RXCOUNT_MASK: u32 = 0xF;
pub const UART_5BITS: u32 = 0;
pub const UART_6BITS: u32 = 1;
pub const UART_7BITS: u32 = 2;
pub const UART_8BITS: u32 = 3;
pub const UART_ULCON_UNKN: u32 = 0x7;

// ---------------------------------------------------------------------------
// Timer (timer.h)
// ---------------------------------------------------------------------------
pub const EVENT_TIMER: usize = 4;
pub const EventTimer: usize = EVENT_TIMER;
pub fn piezo_timer() -> usize { 1 }
pub fn vibrator_timer() -> usize { 5 }
pub const TIMER: u32 = 0x3E20_0000;
pub const TIMER_0: u32 = 0x0;
pub const TIMER_1: u32 = 0x20;
pub const TIMER_2: u32 = 0x40;
pub const TIMER_3: u32 = 0x60;
pub const TIMER_4: u32 = 0xA0;
pub const TIMER_5: u32 = 0xC0;
pub const TIMER_6: u32 = 0xE0;
pub const TIMER_CONFIG: u32 = 0;
pub const TIMER_STATE: u32 = 0x4;
pub const TIMER_COUNT_BUFFER: u32 = 0x8;
pub const TIMER_COUNT_BUFFER2: u32 = 0xC;
pub const TIMER_PRESCALER: u32 = 0x10;
pub const TIMER_UNKNOWN3: u32 = 0x14;
pub const TIMER_TICKSHIGH: u32 = 0x80;
pub const TIMER_TICKSLOW: u32 = 0x84;
pub const TIMER_UNKREG0: u32 = 0x88;
pub const TIMER_UNKREG1: u32 = 0x8C;
pub const TIMER_UNKREG2: u32 = 0x90;
pub const TIMER_UNKREG3: u32 = 0x94;
pub const TIMER_UNKREG4: u32 = 0x98;
pub const TIMER_IRQSTAT: u32 = 0x10000;
pub const TIMER_IRQLATCH: u32 = 0xF8;
pub const NUM_TIMERS: usize = 7;
pub const TIMER_CLOCKGATE: u32 = 0x25;
pub const TIMER_IRQ: u32 = 0x7;
pub const TIMER_STATE_START: u32 = 1;
pub const TIMER_STATE_STOP: u32 = 0;
pub const TIMER_STATE_MANUALUPDATE: u32 = 2;
pub const TIMER_UNKREG0_RESET1: u32 = 0xA;
pub const TIMER_UNKREG0_RESET2: u32 = 0x18010;
pub const TIMER_UNKREG1_RESET: u32 = 0xFFFF_FFFF;
pub const TIMER_UNKREG2_RESET: u32 = 0xFFFF_FFFF;
pub const TIMER_UNKREG3_RESET: u32 = 0xFFFF_FFFF;
pub const TIMER_UNKREG4_RESET: u32 = 0xFFFF_FFFF;
pub const TIMER_DIVIDER1: u32 = 4;
pub const TIMER_DIVIDER2: u32 = 0;
pub const TIMER_DIVIDER4: u32 = 1;
pub const TIMER_DIVIDER16: u32 = 2;
pub const TIMER_DIVIDER64: u32 = 3;
pub const TIMER_SPECIALTIMER_BIT0: u32 = 0x1000000;
pub const TIMER_SPECIALTIMER_BIT1: u32 = 0x2000000;

// ---------------------------------------------------------------------------
// Interrupt controller (VIC, PL192)
// ---------------------------------------------------------------------------
pub const VIC_MAX_INTERRUPT: usize = 0x40;
pub const VIC_INTERRUPT_SEPARATOR: u32 = 0x20;
pub const VIC0: u32 = 0x38E0_0000;
pub const VIC1: u32 = 0x38E0_1000;
pub const VICIRQSTATUS: u32 = 0x000;
pub const VICRAWINTR: u32 = 0x8;
pub const VICINTSELECT: u32 = 0xC;
pub const VICINTENABLE: u32 = 0x10;
pub const VICINTENCLEAR: u32 = 0x14;
pub const VICSWPRIORITYMASK: u32 = 0x24;
pub const VICVECTADDRS: u32 = 0x100;
pub const VICADDRESS: u32 = 0xF00;
pub const VICPERIPHID0: u32 = 0xFE0;
pub const VICPERIPHID1: u32 = 0xFE4;
pub const VICPERIPHID2: u32 = 0xFE8;
pub const VICPERIPHID3: u32 = 0xFEC;

// ---------------------------------------------------------------------------
// GPIO / GPIOIC / power
// ---------------------------------------------------------------------------
pub const GPIOIC: u32 = 0x39A0_0000;
pub const GPIO: u32 = 0x3E40_0000;
pub const GPIO_INTLEVEL: u32 = 0x80;
pub const GPIO_INTSTAT: u32 = 0xA0;
pub const GPIO_INTEN: u32 = 0xC0;
pub const GPIO_INTTYPE: u32 = 0xE0;
pub const GPIO_FSEL: u32 = 0x320;
pub const GPIO_NUMINTGROUPS: usize = 7;
pub const GPIO_INTSTAT_RESET: u32 = 0xFFFF_FFFF;
pub const GPIO_INTEN_RESET: u32 = 0;
pub const GPIO_FSEL_MAJSHIFT: u32 = 16;
pub const GPIO_FSEL_MAJMASK: u32 = 0x1F;
pub const GPIO_FSEL_MINSHIFT: u32 = 8;
pub const GPIO_FSEL_MINMASK: u32 = 0x7;
pub const GPIO_FSEL_USHIFT: u32 = 0;
pub const GPIO_FSEL_UMASK: u32 = 0xF;
pub const GPIO_CLOCKGATE: u32 = 0x2C;
pub const POWER: u32 = 0x39A0_0000;
pub const POWER_DEFAULT_DEVICES: u32 = 0xEC;
pub const POWER_LCD: u32 = 0x100;
pub const POWER_USB: u32 = 0x200;
pub const POWER_VROM: u32 = 0x1000;
pub const POWER_CONFIG0: u32 = 0x0;
pub const POWER_CONFIG1: u32 = 0x20;
pub const POWER_CONFIG2: u32 = 0x6C;
pub const POWER_ONCTRL: u32 = 0xC;
pub const POWER_OFFCTRL: u32 = 0x10;
pub const POWER_SETSTATE: u32 = 0x8;
pub const POWER_STATE: u32 = 0x14;
pub const POWER_ID: u32 = 0x44;
pub const POWER_CONFIG0_RESET: u32 = 0x1123009;
pub const POWER_CONFIG1_RESET: u32 = 0x20;
pub const POWER_CONFIG2_RESET: u32 = 0x0;

// ---------------------------------------------------------------------------
// I2C
// ---------------------------------------------------------------------------
pub const I2C0: u32 = 0x3C60_0000;
pub const I2C1: u32 = 0x3C90_0000;
pub const IICCON: u32 = 0x0;
pub const IICSTAT: u32 = 0x4;
pub const IICADD: u32 = 0x8;
pub const IICDS: u32 = 0xC;
pub const IICLC: u32 = 0x10;
pub const IICREG14: u32 = 0x14;
pub const IICREG18: u32 = 0x18;
pub const IICREG1C: u32 = 0x1C;
pub const IICREG20: u32 = 0x20;
pub const IICCON_INIT: u32 = 0x3F00;
pub const IICCON_ACKGEN: u32 = 1 << 7;
pub const IICCON_TXCLKSRC_FPCLK16: u32 = 0 << 6;
pub const IICCON_TXCLKSRC_FPCLK512: u32 = 1 << 6;
pub const IICCON_INTENABLE: u32 = 1 << 5;
pub const IICCON_INTPENDING: u32 = 1 << 4;
pub const IICCON_TXCLKPRESCALEMASK: u32 = 0xF;
pub const IICSTAT_MODE_SLAVERX: u32 = 0;
pub const IICSTAT_MODE_SLAVETX: u32 = 1;
pub const IICSTAT_MODE_MASTERRX: u32 = 2;
pub const IICSTAT_MODE_MASTERTX: u32 = 3;
pub const IICSTAT_MODE_SHIFT: u32 = 6;
pub const IICSTAT_MODE_MASK: u32 = 3;
pub const IICSTAT_STARTSTOPGEN_START: u32 = 1;
pub const IICSTAT_STARTSTOPGEN_STOP: u32 = 0;
pub const IICSTAT_STARTSTOPGEN_MASK: u32 = 1;
pub const IICSTAT_STARTSTOPGEN_SHIFT: u32 = 5;
pub const IICSTAT_DATAOUTPUT_ENABLE_SHIFT: u32 = 4;
pub const IICSTAT_LASTRECEIVEDBIT: u32 = 1 << 0;
pub const I2C0_SCL_GPIO: u32 = 0xB02;
pub const I2C0_SDA_GPIO: u32 = 0xB03;
pub const I2C1_SCL_GPIO: u32 = 0x801;
pub const I2C1_SDA_GPIO: u32 = 0x802;
pub const I2C0_CLOCKGATE: u32 = 0x24;
pub const I2C1_CLOCKGATE: u32 = 0x26;
pub const TXFREQ: u32 = 25000;
pub const OPERATION_SEND: u32 = 1 << 8;
pub const OPERATION_CONDITIONCHANGE: u32 = 1 << 13;

// ---------------------------------------------------------------------------
// SPI
// ---------------------------------------------------------------------------
pub const SPI0: u32 = 0x3C30_0000;
pub const SPI1: u32 = 0x3CE0_0000;
pub const SPI2: u32 = 0x3D20_0000;
pub const SPI_CONTROL: u32 = 0x0;
pub const SPI_SETUP: u32 = 0x4;
pub const SPI_STATUS: u32 = 0x8;
pub const SPI_PIN: u32 = 0xC;
pub const SPI_TXDATA: u32 = 0x10;
pub const SPI_RXDATA: u32 = 0x20;
pub const SPI_CLKDIVIDER: u32 = 0x30;
pub const SPI_SPCNT: u32 = 0x34;
pub const SPI_SPIDD: u32 = 0x38;
pub const SPI_MAX_TX_BUFFER: u32 = 8;
pub const SPI_CLOCK_SHIFT: u32 = 12;
pub const SPI_MAX_DIVIDER: u32 = 0x3FF;
pub const SPI0_CLOCKGATE: u32 = 0x22;
pub const SPI1_CLOCKGATE: u32 = 0x2B;
pub const SPI2_CLOCKGATE: u32 = 0x2F;
pub const SPI0_IRQ: u32 = 0x9;
pub const SPI1_IRQ: u32 = 0xA;
pub const SPI2_IRQ: u32 = 0xB;
pub const NUM_SPIPORTS: usize = 3;
pub fn gpio_spi0_cs0() -> u32 {
    if device_is_ipod_touch_1g() { 0x700 } else { 0x400 }
}
pub fn gpio_spi0_cs1() -> u32 { 0x705 }
pub fn gpio_spi0_cs2() -> u32 { 0x706 }
pub fn gpio_spi1_cs0() -> u32 { 0x1800 }
pub fn gpio_spi2_cs0() -> u32 {
    if device_is_ipod_touch_1g() {
        0x1804
    } else if device_is_iphone_2g() || device_is_iphone4() || device_is_ipad_1g() {
        0x705
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// DMA (PL080)
// ---------------------------------------------------------------------------
pub const DMAC0: u32 = 0x3820_0000;
pub const DMAC1: u32 = 0x3990_0000;
pub const DMAC_INT_STATUS: u32 = 0;
pub const DMAC_INT_TC_STATUS: u32 = 0x4;
pub const DMAC_INT_TC_CLEAR: u32 = 0x8;
pub const DMAC_CONFIGURATION: u32 = 0x30;
pub const DMAC0_SRC_ADDRESS: u32 = 0x100;
pub const DMAC0_DEST_ADDRESS: u32 = 0x104;
pub const DMAC0_LLI: u32 = 0x108;
pub const DMAC0_CONTROL0: u32 = 0x10C;
pub const DMAC0_CONFIGURATION: u32 = 0x110;
pub const DMAC0_INTERRUPT: u32 = 0x10;
pub const DMAC1_INTERRUPT: u32 = 0x11;
pub const DMAC0_CLOCKGATE: u32 = 0x19;
pub const DMAC1_CLOCKGATE: u32 = 0x1A;
pub const DMA_NUMCHANNELS: usize = 8;
pub const DMA_NUMCONTROLLERS: usize = 2;
pub const DMA_CHANNEL_REG_SIZE: u32 = 32;
pub const DMAC_CONFIGURATION_ENABLE: u32 = 1;
pub const DMAC0_CONTROL0_SWIDTHSHIFT: u32 = 18;
pub const DMAC0_CONTROL0_DWIDTHSHIFT: u32 = 21;
pub const DMAC0_CONTROL0_WIDTHBYTE: u32 = 0;
pub const DMAC0_CONTROL0_WIDTHHALFWORD: u32 = 1;
pub const DMAC0_CONTROL0_WIDTHWORD: u32 = 2;
pub const DMAC0_CONTROL0_SBSIZESHIFT: u32 = 12;
pub const DMAC0_CONTROL0_DBSIZESHIFT: u32 = 15;
pub const DMAC0_CONTROL0_TERMINALCOUNTINTERRUPTENABLE: u32 = 31;
pub const DMAC0_CONTROL0_SOURCEAHBMASTERSELECT: u32 = 24;
pub const DMAC0_CONTROL0_SOURCEINCREMENT: u32 = 26;
pub const DMAC0_CONTROL0_DESTINATIONINCREMENT: u32 = 27;
pub const DMAC0_CONTROL0_SIZEMASK: u32 = 0xFFF;
pub const DMAC0_CONFIGURATION_SRCPERIPHERALSHIFT: u32 = 1;
pub const DMAC0_CONFIGURATION_DESTPERIPHERALSHIFT: u32 = 6;
pub const DMAC0_CONFIGURATION_FLOWCNTRLSHIFT: u32 = 11;
pub const DMAC0_CONFIGURATION_FLOWCNTRLMASK: u32 = 0x7;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_M2M: u32 = 0x0;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_M2P: u32 = 0x1;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_P2M: u32 = 0x2;
pub const DMAC0_CONFIGURATION_FLOWCNTRL_P2P: u32 = 0x3;
pub const DMAC0_CONFIGURATION_CHANNELENABLED: u32 = 1 << 0;
pub const DMAC0_CONFIGURATION_TERMINALCOUNTINTERRUPTMASK: u32 = 1 << 15;

// ---------------------------------------------------------------------------
// LCD
// ---------------------------------------------------------------------------
pub const LCD: u32 = 0x3890_0000;
pub const LCD_0: u32 = 0x0;
pub const LCD_CON: u32 = 0x4;
pub const LCD_CON2: u32 = 0x8;
pub const WND_CON: u32 = 0x20;
pub const VIDCON0: u32 = 0x200;
pub const VIDCON1: u32 = 0x204;
pub const VIDTCON0: u32 = 0x20C;
pub const VIDTCON1: u32 = 0x210;
pub const VIDTCON2: u32 = 0x214;
pub const VIDTCON3: u32 = 0x218;
pub const VIDCON0_INTERNALCLOCK: u32 = 0;
pub const VIDCON0_DISPLAYCLOCK: u32 = 1;
pub const VIDCON0_BUSCLOCK: u32 = 2;
pub const VIDCON0_CLOCKMASK: u32 = 0x3;
pub const VIDCON0_CLOCKSHIFT: u32 = 6;
pub const VIDCON0_OPTION4MASK: u32 = 0x3;
pub const VIDCON0_OPTION4SHIFT: u32 = 4;
pub const VIDCON0_OTFCLOCKDIVISORMASK: u32 = 0xF;
pub const VIDCON0_OTFCLOCKDIVISORSHIFT: u32 = 8;
pub const VIDCON0_ENVID_F: u32 = 1;
pub const VIDCON1_IVCLKSHIFT: u32 = 3;
pub const VIDCON1_IHSYNCSHIFT: u32 = 2;
pub const VIDCON1_IVSYNCSHIFT: u32 = 1;
pub const VIDCON1_IVDENSHIFT: u32 = 0;
pub const VIDTCON_BACKPORCHSHIFT: u32 = 16;
pub const VIDTCON_BACKPORCHMASK: u32 = 0xFF;
pub const VIDTCON_FRONTPORCHSHIFT: u32 = 8;
pub const VIDTCON_FRONTPORCHMASK: u32 = 0xFF;
pub const VIDTCON_SYNCPULSEWIDTHSHIFT: u32 = 0;
pub const VIDTCON_SYNCPULSEWIDTHMASK: u32 = 0xFF;
pub const VIDTCON2_LINEVALMASK: u32 = 0x3FF;
pub const VIDTCON2_LINEVALSHIFT: u32 = 0;
pub const VIDTCON2_HOZVALMASK: u32 = 0x3FF;
pub const VIDTCON2_HOZVALSHIFT: u32 = 16;
pub const LCD_CLOCKGATE1: u32 = 0x7;
pub const LCD_CLOCKGATE2: u32 = 0x1D;
pub const LCD_GPIO_MPL_RX_ENABLE_IPHONE_2G: u32 = 0x1804;
pub const LCD_GPIO_MPL_RX_ENABLE_IPOD: u32 = 0x607;
pub const LCD_GPIO_MPL_RX_ENABLE_IPHONE_3G: u32 = 0x0;
pub const LCD_GPIO_MPL_RX_ENABLE_IPHONE_4G: u32 = 0x0;
pub fn lcd_gpio_mpl_rx_enable() -> u32 {
    if device_is_ipod_touch_1g() {
        LCD_GPIO_MPL_RX_ENABLE_IPOD
    } else if device_is_iphone_2g() {
        LCD_GPIO_MPL_RX_ENABLE_IPHONE_2G
    } else if device_is_iphone_3g() {
        LCD_GPIO_MPL_RX_ENABLE_IPHONE_3G
    } else {
        LCD_GPIO_MPL_RX_ENABLE_IPHONE_4G
    }
}
pub const LCD_GPIO_RESET: u32 = 0x1;
pub const LCD_GPIO_POWER_ENABLE: u32 = 0x2;
pub const LCD_GPIO_PIXEL_CLOCK_ENABLE: u32 = 0x3;
pub const LCD_GPIO_CONTROL_ENABLE: u32 = 0x304;
pub const LCD_GPIO_CONFIG1: u32 = 0xE04;
pub const LCD_GPIO_CONFIG2: u32 = 0xE05;
pub const LCD_GPIO_CONFIG3: u32 = 0xE06;
pub const LCD_GPIO_IPHONE_3G_ENABLE: u32 = 0xE01;
pub fn lcd_panel_spi() -> i32 {
    if device_is_iphone_3g() { 0 } else { 1 }
}
pub fn lcd_panel_cs() -> u32 {
    if device_is_iphone_3g() { gpio_spi0_cs1() } else { gpio_spi1_cs0() }
}
pub fn lcd_spi() -> i32 { 0 }
pub fn lcd_cs() -> u32 {
    if device_is_iphone_3g() { gpio_spi0_cs2() } else { gpio_spi0_cs0() }
}
pub const LCD_I2C_COMMAND: u32 = 0x31;
pub const LCD_I2C_COMMANDMODE_ON: u32 = 0x35;
pub const LCD_I2C_COMMANDMODE_OFF: u32 = 0x15;
pub const NUM_WINDOWS: usize = 3;
pub const LCD_MAX_BACKLIGHT: i32 = 45;
pub const LCD_BACKLIGHT_REG: u32 = 0x28;
pub const LCD_BACKLIGHT_REGMASK: u32 = 0x3F;

// ---------------------------------------------------------------------------
// NAND
// ---------------------------------------------------------------------------
pub const NAND: u32 = 0x38A0_0000;
pub const NANDECC: u32 = 0x38F0_0000;
pub const NAND_CLOCK_GATE1: u32 = 0x8;
pub const NAND_CLOCK_GATE2: u32 = 0xC;
pub const NANDECC_INT: u32 = 0x2B;
pub const NAND_INT: u32 = 0x14;
pub const FMCTRL0: u32 = 0x0;
pub const FMCTRL1: u32 = 0x4;
pub const NAND_CMD: u32 = 0x8;
pub const FMADDR0: u32 = 0xC;
pub const FMANUM: u32 = 0x2C;
pub const FMADDR1: u32 = 0x10;
pub const FMDNUM: u32 = 0x30;
pub const NAND_REG_44: u32 = 0x44;
pub const FMCSTAT: u32 = 0x48;
pub const FMFIFO: u32 = 0x80;
pub const RSCTRL: u32 = 0x100;
pub const NANDECC_DATA: u32 = 0x4;
pub const NANDECC_ECC: u32 = 0x8;
pub const NANDECC_START: u32 = 0xC;
pub const NANDECC_STATUS: u32 = 0x10;
pub const NANDECC_SETUP: u32 = 0x14;
pub const NANDECC_CLEARINT: u32 = 0x40;
pub const FMCTRL_TWH_SHIFT: u32 = 12;
pub const FMCTRL_TWP_SHIFT: u32 = 16;
pub const FMCTRL_TWH_MASK: u32 = 0x7;
pub const FMCTRL_TWP_MASK: u32 = 0x7;
pub const FMCTRL0_DMASETTINGSHIFT: u32 = 10;
pub const FMCTRL0_ON: u32 = 1;
pub const FMCTRL0_WPB: u32 = 0x800;
pub const NAND_CMD_RESET: u8 = 0xFF;
pub const NAND_CMD_ID: u8 = 0x90;
pub const NAND_CMD_READSTATUS: u8 = 0x70;
pub const NAND_CMD_READ: u8 = 0x30;
pub const FMANUM_TRANSFERSETTING: u32 = 4;
pub const FMCTRL1_DOTRANSADDR: u32 = 1 << 0;
pub const FMCTRL1_FLUSHTXFIFO: u32 = 0x40;
pub const FMCTRL1_FLUSHRXFIFO: u32 = 0x80;
pub const FMCTRL1_FLUSHFIFOS: u32 = FMCTRL1_FLUSHTXFIFO | FMCTRL1_FLUSHRXFIFO;
pub const FMCTRL1_CLEARALL: u32 = FMCTRL1_FLUSHFIFOS | 0x720;
pub const FMCTRL1_DOREADDATA: u32 = 1 << 1;
pub const FMCSTAT_READY: u32 = 0x1;
pub const NAND_NUM_BANKS: usize = 8;

// ---------------------------------------------------------------------------
// SDIO
// ---------------------------------------------------------------------------
pub const SDIO: u32 = 0x38D0_0000;
pub const SDIO_CLOCKGATE: u32 = 0xB;
pub const SDIO_CTRL: u32 = 0x0;
pub const SDIO_DCTRL: u32 = 0x4;
pub const SDIO_CMD: u32 = 0x8;
pub const SDIO_ARGU: u32 = 0xC;
pub const SDIO_STATE: u32 = 0x10;
pub const SDIO_STAC: u32 = 0x14;
pub const SDIO_DSTA: u32 = 0x18;
pub const SDIO_FSTA: u32 = 0x1C;
pub const SDIO_RESP0: u32 = 0x20;
pub const SDIO_RESP1: u32 = 0x24;
pub const SDIO_RESP2: u32 = 0x28;
pub const SDIO_RESP3: u32 = 0x2C;
pub const SDIO_CLKDIV: u32 = 0x30;
pub const SDIO_CSR: u32 = 0x34;
pub const SDIO_IRQ: u32 = 0x38;
pub const SDIO_IRQMASK: u32 = 0x3C;
pub const SDIO_BADDR: u32 = 0x44;
pub const SDIO_BLKLEN: u32 = 0x48;
pub const SDIO_NUMBLK: u32 = 0x4C;
pub const SDIO_REMBLK: u32 = 0x50;
pub fn sdio_gpio_power() -> u32 { 0x1701 }
pub fn sdio_gpio_device_reset() -> u32 { 0x607 }

// ---------------------------------------------------------------------------
// AES
// ---------------------------------------------------------------------------
pub const AES: u32 = 0x38C0_0000;
pub const AES_CONTROL: u32 = 0x0;
pub const AES_GO: u32 = 0x4;
pub const AES_UNKREG0: u32 = 0x8;
pub const AES_STATUS: u32 = 0xC;
pub const AES_UNKREG1: u32 = 0x10;
pub const AES_KEYLEN: u32 = 0x14;
pub const AES_INSIZE: u32 = 0x18;
pub const AES_INADDR: u32 = 0x20;
pub const AES_OUTSIZE: u32 = 0x24;
pub const AES_OUTADDR: u32 = 0x28;
pub const AES_AUXSIZE: u32 = 0x2C;
pub const AES_AUXADDR: u32 = 0x30;
pub const AES_SIZE3: u32 = 0x34;
pub const AES_KEY: u32 = 0x4C;
pub const AES_TYPE: u32 = 0x6C;
pub const AES_IV: u32 = 0x74;
pub const AES_KEYSIZE: u32 = 0x20;
pub const AES_IVSIZE: u32 = 0x10;
pub const AES_ENCRYPT: u32 = 1;
pub const AES_DECRYPT: u32 = 0;
pub const AES_CLOCKGATE: u32 = 0xA;
pub const AES_128_CBC_BLOCK_SIZE: usize = 16;

// ---------------------------------------------------------------------------
// USB PHY
// ---------------------------------------------------------------------------
pub const USB_PHY: u32 = 0x3C40_0000;
pub const OPHYPWR: u32 = 0;
pub const OPHYCLK: u32 = 0x4;
pub const ORSTCON: u32 = 0x8;
pub const OPHYPWR_FORCESUSPEND: u32 = 0x1;
pub const OPHYPWR_PLLPOWERDOWN: u32 = 0x2;
pub const OPHYPWR_XOPOWERDOWN: u32 = 0x4;
pub const OPHYPWR_ANALOGPOWERDOWN: u32 = 0x8;
pub const OPHYPWR_UNKNOWNPOWERDOWN: u32 = 0x10;
pub const OPHYPWR_POWERON: u32 = 0x0;
pub const OPHYCLK_CLKSEL_MASK: u32 = 0x3;
pub const OPHYCLK_SPEED_48MHZ: u32 = 48_000_000;
pub const OPHYCLK_SPEED_12MHZ: u32 = 12_000_000;
pub const OPHYCLK_SPEED_24MHZ: u32 = 24_000_000;
pub const OPHYCLK_CLKSEL_12MHZ: u32 = 0x0;
pub const OPHYCLK_CLKSEL_24MHZ: u32 = 0x1;
pub const OPHYCLK_CLKSEL_48MHZ: u32 = 0x2;
pub const OPHYCLK_CLKSEL_OTHER: u32 = 0x3;
pub const ORSTCON_PHYSWRESET: u32 = 0x1;
pub const ORSTCON_LINKSWRESET: u32 = 0x2;
pub const ORSTCON_PHYLINKSWRESET: u32 = 0x4;
pub const USB_PHYPWRPOWERON_DELAYUS: u64 = 10;
pub const USB_RESET2_DELAYUS: u64 = 20;
pub const USB_RESET_DELAYUS: u64 = 1000;

// ---------------------------------------------------------------------------
// Chip ID / buttons / accel / PMU / ALS / camera / multitouch
// ---------------------------------------------------------------------------
pub const CHIPID: u32 = 0x3E50_0000;
pub const CHIPID_SPICLOCKTYPE: u32 = 0x4;
pub const BUTTONS_HOLD: u32 = 0x1605;
pub fn buttons_home() -> u32 {
    if device_is_ipod_touch_1g() { 0x1606 } else { 0x1600 }
}
pub fn buttons_home_irq() -> u32 {
    if device_is_ipod_touch_1g() { 0x2E } else { 0x28 }
}
pub fn buttons_volup() -> u32 { 0x1601 }
pub fn buttons_voldown() -> u32 { 0x1602 }
pub fn buttons_ringerab() -> u32 { 0x1603 }
pub const BUTTONS_IIC_STATE: u32 = 0x4B;
pub const BUTTONS_HOLD_IRQ: u32 = 0x2D;
pub const BUTTONS_VOLUP_IRQ: u32 = 0x29;
pub const BUTTONS_VOLDOWN_IRQ: u32 = 0x2A;
pub const BUTTONS_RINGERAB_IRQ: u32 = 0x2B;

pub const ACCEL_I2C_BUS: u32 = 0;
pub const ACCEL_SETADDR: u32 = 0x3A;
pub const ACCEL_GETADDR: u32 = 0x3B;
pub const ACCEL_WHOAMI: u8 = 0x0F;
pub const ACCEL_CTRL_REG1: u8 = 0x20;
pub const ACCEL_CTRL_REG2: u8 = 0x21;
pub const ACCEL_STATUS: u8 = 0x27;
pub const ACCEL_OUTX: u8 = 0x29;
pub const ACCEL_OUTY: u8 = 0x2B;
pub const ACCEL_OUTZ: u8 = 0x2D;
pub const ACCEL_WHOAMI_VALUE: u8 = 0x3B;
pub const ACCEL_CTRL_REG1_DR: u8 = 1 << 7;
pub const ACCEL_CTRL_REG1_PD: u8 = 1 << 6;
pub const ACCEL_CTRL_REG1_FS: u8 = 1 << 5;
pub const ACCEL_CTRL_REG1_STP: u8 = 1 << 4;
pub const ACCEL_CTRL_REG1_STM: u8 = 1 << 3;
pub const ACCEL_CTRL_REG1_ZEN: u8 = 1 << 2;
pub const ACCEL_CTRL_REG1_YEN: u8 = 1 << 1;
pub const ACCEL_CTRL_REG1_XEN: u8 = 1 << 0;
pub const ACCEL_CTRL_REG2_SIM: u8 = 1 << 7;
pub const ACCEL_CTRL_REG2_BOOT: u8 = 1 << 6;
pub const ACCEL_CTRL_REG2_FDS: u8 = 1 << 4;
pub const ACCEL_CTRL_REG2_HPEN2: u8 = 1 << 3;
pub const ACCEL_CTRL_REG2_HPEN1: u8 = 1 << 2;
pub const ACCEL_CTRL_REG2_HP2: u8 = 1 << 1;
pub const ACCEL_CTRL_REG2_HP1: u8 = 1 << 0;

pub fn pmu_i2c_bus() -> i32 {
    if device_is_ipod_touch_1g() { 1 } else { 0 }
}
pub const PMU_SETADDR: u32 = 0xE6;
pub const PMU_GETADDR: u32 = 0xE7;
pub const PMU_MAXREG: u8 = 0xF;
pub const PMU_OOCSHDWN: u8 = 0xC;
pub const PMU_GPIOCTL: u8 = 0x13;
pub const PMU_GPIO1CFG: u8 = 0x14;
pub const PMU_ADCC3: u8 = 0x52;
pub const PMU_ADCC2: u8 = 0x53;
pub const PMU_ADCC1: u8 = 0x54;
pub const PMU_ADCS3: u8 = 0x57;
pub const PMU_ADCS1: u8 = 0x55;
pub const PMU_MBCS1: u8 = 0x4B;
pub const PMU_RTCSC: u8 = 0x59;
pub const PMU_RTCMN: u8 = 0x5A;
pub const PMU_RTCHR: u8 = 0x5B;
pub const PMU_RTCWD: u8 = 0x5C;
pub const PMU_RTCDT: u8 = 0x5D;
pub const PMU_RTCMT: u8 = 0x5E;
pub const PMU_RTCYR: u8 = 0x5F;
pub const PMU_RTCSC_MASK: u8 = 0x7F;
pub const PMU_RTCMN_MASK: u8 = 0x7F;
pub const PMU_RTCHR_MASK: u8 = 0x3F;
pub const PMU_RTCWD_MASK: u8 = 0x07;
pub const PMU_RTCDT_MASK: u8 = 0x3F;
pub const PMU_RTCMT_MASK: u8 = 0x1F;
pub const PMU_RTCYR_MASK: u8 = 0xFF;
pub const PMU_OOCSHDWN_GOSTBY: u8 = 1 << 0;
pub const PMU_MBCS1_ADAPTPRES: u8 = 1 << 2;
pub const PMU_MBCS1_USBOK: u8 = 1 << 0;
pub const PMU_ADCC1_ADCINMUX_SHIFT: u8 = 4;
pub const PMU_ADCC1_ADCINMUX_MASK: u8 = 0xF;
pub const PMU_ADCC1_ADC_AV_SHIFT: u8 = 2;
pub const PMU_ADCC1_ADCSTART: u8 = 0x1;
pub const PMU_ADCC1_ADCRES: u8 = 0x2;
pub const PMU_ADCC1_ADC_AV_1: u8 = 0x0;
pub const PMU_ADCC1_ADC_AV_4: u8 = 0x1;
pub const PMU_ADCC1_ADC_AV_8: u8 = 0x2;
pub const PMU_ADCC1_ADC_AV_16: u8 = 0x3;
pub const PMU_ADCC1_ADCINMUX_BATSNS_DIV: u8 = 0x0;
pub const PMU_ADCC1_ADCINMUX_BATSNS_SUB: u8 = 0x1;
pub const PMU_ADCC1_ADCINMUX_ADCIN2_DIV: u8 = 0x2;
pub const PMU_ADCC1_ADCINMUX_ADCIN2_SUB: u8 = 0x3;
pub const PMU_ADCC1_ADCINMUX_BATTEMP: u8 = 0x6;
pub const PMU_ADCC1_ADCINMUX_ADCIN1: u8 = 0x7;
pub const PMU_IBOOTSTATE: u8 = 0xF;
pub const PMU_IBOOTDEBUG: u8 = 0x0;
pub const PMU_IBOOTSTAGE: u8 = 0x1;
pub const PMU_IBOOTERRORCOUNT: u8 = 0x2;
pub const PMU_IBOOTERRORSTAGE: u8 = 0x3;

pub const ALS_I2C: u32 = 0;
pub fn als_addr() -> i32 {
    if device_is_iphone_3g() { 0x88 } else { 0x92 }
}
pub const ALS_INT: u32 = 0x49;
pub const CAMERA_I2C: u32 = 1;
pub const CAMERA_GPIO_POWER_ON: u32 = 0x605;
pub const CAMERA_GPIO_STANDBY: u32 = 0xA01;
pub const CAMERA_GPIO_RESET: u32 = 0xA02;
pub const CAMERA_GPIO_CLOCK_ENABLE: u32 = 0xA00;
pub const CAMERA_ADDR: u32 = 0x78;
pub fn mt_gpio_power() -> u32 {
    if device_is_iphone_2g() { 0x804 } else { 0x701 }
}
pub fn mt_atn_interrupt() -> u32 {
    if device_is_iphone_2g() { 0xA3 } else { 0x9B }
}
pub fn mt_spi() -> i32 {
    if device_is_iphone_3g() { 1 } else { 2 }
}
pub fn mt_spi_cs() -> u32 {
    if device_is_iphone_3g() { gpio_spi1_cs0() } else { gpio_spi2_cs0() }
}
pub const MT_INFO_FAMILYID: u8 = 0xD1;
pub const MT_INFO_SENSORINFO: u8 = 0xD3;
pub const MT_INFO_SENSORREGIONDESC: u8 = 0xD0;
pub const MT_INFO_SENSORREGIONPARAM: u8 = 0xA1;
pub const MT_INFO_SENSORDIM: u8 = 0xD9;

// I2S / audio codecs
pub const I2S0: u32 = 0x3CA0_0000;
pub const I2S1: u32 = 0x3CD0_0000;
pub const I2S0_CLOCK: u32 = 0x27;
pub const I2S1_CLOCK: u32 = 0x2A;
pub const I2S_CLKCON: u32 = 0;
pub const I2S_TXCON: u32 = 4;
pub const I2S_TXCOM: u32 = 8;
pub const I2S_RXCON: u32 = 0x30;
pub const I2S_RXCOM: u32 = 0x34;
pub const I2S_STATUS: u32 = 0x3C;
pub fn wm_i2s() -> u32 {
    if device_is_ipod_touch_1g() { I2S1 } else { I2S0 }
}
pub fn dma_wm_i2s_tx() -> i32 {
    if device_is_ipod_touch_1g() {
        crate::platforms::types::DMA_I2S1_TX as i32
    } else {
        crate::platforms::types::DMA_I2S0_TX as i32
    }
}
pub fn dma_wm_i2s_rx() -> i32 {
    if device_is_ipod_touch_1g() {
        crate::platforms::types::DMA_I2S1_RX as i32
    } else {
        crate::platforms::types::DMA_I2S0_RX as i32
    }
}
pub fn bb_i2s() -> u32 { I2S1 }
pub fn dma_bb_i2s_tx() -> i32 { crate::platforms::types::DMA_I2S1_TX as i32 }
pub fn dma_bb_i2s_rx() -> i32 { crate::platforms::types::DMA_I2S1_RX as i32 }
pub fn wmcodec_i2c() -> i32 {
    if device_is_ipod_touch_1g() { 1 } else { 0 }
}
pub fn wmcodec_i2c_slave_addr() -> i32 {
    if device_is_iphone_3g() { 0x36 } else { 0x34 }
}
pub fn audio_i2c_bus() -> u32 { 0 }
pub fn audio_i2c_slave_addr() -> u32 { 0x34 }
pub const WMCODEC_INT: u32 = 0x2C;
pub const WMCODEC_INT_GPIO: u32 = 0x1604;

// Radio
pub fn radio_uart() -> i32 {
    if device_is_iphone_3g() { 4 } else { 1 }
}
pub fn radio_gpio_bb_on() -> u32 {
    if device_is_iphone_3g() { 0x3 } else { 0x1807 }
}
pub fn radio_gpio_radio_on() -> u32 { 0x1507 }
pub fn radio_gpio_bb_reset() -> u32 { 0x700 }
pub fn radio_gpio_bb_detect() -> u32 { 0x701 }
pub fn radio_gpio_bb_mux_sel() -> u32 { 0x606 }
pub fn radio_bb_pulldown() -> u32 {
    if device_is_iphone_3g() { 0xC03 } else { 0x1703 }
}
pub fn radio_gpio_bb_usart0_rxd_ctrl() -> u32 { 0x1706 }
pub fn radio_gpio_reset_detect() -> u32 { 0x1203 }
pub fn radio_gpio_umts_rxd_ctrl() -> u32 { 0x1704 }
pub fn radio_gpio_dock_uart_ctrl() -> u32 { 0x1 }

// Additional constants/helpers transcribed from headers that are referenced
// by name in the C sources.
pub const EDGEIC: u32 = 0x38E0_2000;
pub const EDGEICCONFIG0: u32 = 0x0;
pub const EDGEICCONFIG1: u32 = 0x4;
pub const EDGEICLOWSTATUS: u32 = 0x8;
pub const EDGEICHIGHSTATUS: u32 = 0xC;
pub const EDGEIC_CONFIG0RESET: u32 = 0;
pub const EDGEIC_CONFIG1RESET: u32 = 0;
pub const CLOCK1_Separator: u32 = 0x20;
pub const TIMER_Separator: usize = 4;
pub const uSecPerSec: u64 = 1_000_000;

#[inline] pub const fn clock1_clock_pll(x: u32) -> u32 { super::super::mmio::get_bits(x, 12, 2) }
#[inline] pub const fn clock1_clock_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 0, 4) + 1 }
#[inline] pub const fn clock1_clock_has_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 8, 1) }
#[inline] pub const fn clock1_memory_pll(x: u32) -> u32 { super::super::mmio::get_bits(x, 12, 2) }
#[inline] pub const fn clock1_memory_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 16, 4) + 1 }
#[inline] pub const fn clock1_memory_has_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 24, 1) }
#[inline] pub const fn clock1_bus_pll(x: u32) -> u32 { super::super::mmio::get_bits(x, 12, 2) }
#[inline] pub const fn clock1_bus_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 16, 4) + 1 }
#[inline] pub const fn clock1_bus_has_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 24, 1) }
#[inline] pub const fn clock1_unknown_pll(x: u32) -> u32 { super::super::mmio::get_bits(x, 12, 2) }
#[inline] pub const fn clock1_unknown_divider1(x: u32) -> u32 { super::super::mmio::get_bits(x, 0, 4) + 1 }
#[inline] pub const fn clock1_unknown_divider2(x: u32) -> u32 { super::super::mmio::get_bits(x, 4, 4) + 1 }
#[inline] pub const fn clock1_unknown_divider(x: u32) -> u32 { clock1_unknown_divider1(x) * clock1_unknown_divider2(x) }
#[inline] pub const fn clock1_unknown_has_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 8, 1) }
#[inline] pub const fn clock1_peripheral_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 20, 2) }
#[inline] pub const fn clock1_display_pll(x: u32) -> u32 { super::super::mmio::get_bits(x, 28, 2) }
#[inline] pub const fn clock1_display_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 16, 4) }
#[inline] pub const fn clock1_display_has_divider(x: u32) -> u32 { super::super::mmio::get_bits(x, 24, 1) }
#[inline] pub const fn clock1_pllmode_onoff(x: u32, y: u32) -> bool { ((x >> y) & 1) != 0 }
#[inline] pub const fn clock1_pllmode_divider_mode(x: u32, y: u32) -> u32 { ((x >> (y + 4)) & 1) as u32 }
#[inline] pub const fn clock1_mdiv(x: u32) -> u32 { (x >> 8) & 0x3FF }
#[inline] pub const fn clock1_pdiv(x: u32) -> u32 { (x >> 24) & 0x3F }
#[inline] pub const fn clock1_sdiv(x: u32) -> u32 { x & 0x3 }
pub const CLOCK1_PLLMODE_DIVIDE: u32 = 1;
pub const CLOCK1_PLLMODE_MULTIPLY: u32 = 0;
#[inline] pub const fn get_spiclocktype(x: u32) -> u32 { super::super::mmio::get_bits(x, 24, 4) }
#[inline] pub const fn chipid_power_epoch(x: u32) -> u32 { let _ = x; 0 }
#[inline] pub const fn power_id_epoch(x: u32) -> u32 { x >> 24 }

pub const PMU_GPIO_CHARGER_IDENTIFY_DN_IPHONE: u32 = 0x1404;
pub const PMU_GPIO_CHARGER_IDENTIFY_DP_IPHONE_2G: u32 = 0x1405;
pub const PMU_GPIO_CHARGER_IDENTIFY_DN_IPOD: u32 = 0x1603;
pub const PMU_GPIO_CHARGER_IDENTIFY_DP_IPOD: u32 = 0x1604;
pub fn pmu_gpio_charger_identify_dn() -> u32 {
    if device_is_ipod_touch_1g() {
        PMU_GPIO_CHARGER_IDENTIFY_DN_IPOD
    } else {
        PMU_GPIO_CHARGER_IDENTIFY_DN_IPHONE
    }
}
pub fn pmu_gpio_charger_identify_dp() -> u32 {
    // hardware/pmu.h aliases DP to DN_IPOD/DN_IPHONE respectively.
    pmu_gpio_charger_identify_dn()
}
pub const PMU_GPIO_CHARGER_USB_SUSPEND: u32 = 0x1704;
pub const PMU_GPIO_CHARGER_SUSPEND: u32 = 0x1706;
pub const PMU_GPIO_CHARGER_SHUTDOWN: u32 = 0x1707;
pub const PMU_GPIO_CHARGER_USB_500_1000: u32 = 0x1705;
pub const PMU_GPIO_CHARGER_USB_1000: u32 = 0x704;
