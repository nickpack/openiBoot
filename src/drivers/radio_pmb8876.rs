//! Infineon PMB8876 (X-Gold 208) baseband radio driver.
//!
//! Port of `radio-pmb8876/radio.c`.  Baseband UART, GPIO, PMU and audio codec
//! access is routed through the [`hal`] adapter so the protocol and NVRAM
//! handling can be built and tested on a host without platform drivers.


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::{EINVAL, SUCCESS};
use crate::util;

// ---------------------------------------------------------------------------
// Hardware adapter
// ---------------------------------------------------------------------------

pub mod hal {
    #[cfg(all(feature = "bare-metal", target_os = "none"))]
    #[allow(unused_imports)]
    use crate::bare_prelude::*;
    use crate::alloc::sync::{Mutex, OnceLock};

    pub trait RadioHal: Send {
        fn udelay(&mut self, _us: u64) {}
        fn timer_get_system_microtime(&mut self) -> u64 {
            0
        }
        fn has_elapsed(&mut self, start: u64, elapsed: u64) -> bool {
            let now = self.timer_get_system_microtime();
            now.wrapping_sub(start) >= elapsed
        }
        fn uart_write(&mut self, _uart: u32, data: &[u8]) -> i32 {
            data.len() as i32
        }
        fn uart_read(&mut self, _uart: u32, _buf: &mut [u8], _timeout_us: u64) -> i32 {
            0
        }
        fn uart_set_baud_rate(&mut self, _uart: u32, _baud: u32) {}
        fn gpio_pin_output(&mut self, _pin: u32, _value: u32) {}
        fn gpio_pulldown_configure(&mut self, _pin: u32, _setting: u32) {}
        fn gpio_pin_use_as_input(&mut self, _pin: u32) {}
        fn gpio_pin_state(&mut self, _pin: u32) -> i32 {
            0
        }
        fn pmu_gpio(&mut self, _pin: u32, _is_output: bool, _value: i32) {}
        fn gpio_custom_io(&mut self, _pin: u32, _config: u32) {}
        fn pmu_setup_gpio(&mut self, _idx: u32, _dir: u32, _pol: u32) -> i32 {
            0
        }
        fn audiohw_switch_normal_call(&mut self, in_call: bool) {
            crate::audiohw::audiohw_switch_normal_call(in_call as i32);
        }
    }

    pub struct NullRadioHal;

    impl RadioHal for NullRadioHal {
        fn has_elapsed(&mut self, _start: u64, _elapsed: u64) -> bool {
            // Make retry loops terminate deterministically on the host.
            true
        }
    }

    fn slot() -> &'static Mutex<Box<dyn RadioHal>> {
        static SLOT: OnceLock<Mutex<Box<dyn RadioHal>>> = OnceLock::new();
        SLOT.get_or_init(|| Mutex::new(Box::new(NullRadioHal)))
    }

    pub fn set_hal(hal: Box<dyn RadioHal>) {
        *slot().lock().unwrap() = hal;
    }

    pub fn reset_hal() {
        *slot().lock().unwrap() = Box::new(NullRadioHal);
    }

    pub(super) fn with<R>(f: impl FnOnce(&mut dyn RadioHal) -> R) -> R {
        let mut h = slot().lock().unwrap();
        f(h.as_mut())
    }
}

// ---------------------------------------------------------------------------
// Radio driver
// ---------------------------------------------------------------------------

pub mod radio {
    #[cfg(all(feature = "bare-metal", target_os = "none"))]
    #[allow(unused_imports)]
    use crate::bare_prelude::*;
    use super::hal;
    use super::*;
    use crate::alloc::sync::{Mutex, MutexGuard, OnceLock};

    pub const RADIO_UART: u32 = 1;
    pub const RESPONSE_BUF_SIZE: usize = 0x1000;

    pub const RADIO_GPIO_BB_MUX_SEL: u32 = 0x606;
    pub const RADIO_BB_PULLDOWN: u32 = 0x1703;
    pub const RADIO_GPIO_BB_ON: u32 = 0x1807;
    pub const RADIO_GPIO_RADIO_ON: u32 = 0x1507;
    pub const RADIO_GPIO_BB_RESET: u32 = 0x700;
    pub const RADIO_GPIO_BB_DETECT: u32 = 0x701;
    pub const GPIOPD_DOWN: u32 = 2;

    struct RadioState {
        response_buf: Vec<u8>,
        nvram: Option<Vec<u8>>,
        nvram_len: usize,
        available: bool,
    }

    impl Default for RadioState {
        fn default() -> Self {
            RadioState {
                response_buf: Vec::new(),
                nvram: None,
                nvram_len: 0,
                available: false,
            }
        }
    }

    static STATE: OnceLock<Mutex<RadioState>> = OnceLock::new();

    fn state() -> &'static Mutex<RadioState> {
        STATE.get_or_init(|| Mutex::new(RadioState::default()))
    }

    fn lock_state() -> MutexGuard<'static, RadioState> {
        state().lock().unwrap()
    }

    fn ensure_response_buf() -> bool {
        let mut st = lock_state();
        if st.response_buf.is_empty() {
            if st.response_buf.try_reserve_exact(RESPONSE_BUF_SIZE).is_err() {
                return false;
            }
            st.response_buf.resize(RESPONSE_BUF_SIZE, 0);
        }
        true
    }

    /// Reset driver state (primarily useful for host tests).
    pub fn reset() {
        let mut st = lock_state();
        st.response_buf.clear();
        st.nvram = None;
        st.nvram_len = 0;
        st.available = false;
    }

    fn contains_sub(haystack: &[u8], needle: &[u8]) -> bool {
        if needle.is_empty() {
            return true;
        }
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    fn hex_digit(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }

    pub fn radio_power() -> i32 {
        radio_setup()
    }

    pub fn radio_setup() -> i32 {
        let _ = ensure_response_buf();

        hal::with(|h| h.gpio_pin_output(RADIO_GPIO_BB_MUX_SEL, 0));
        hal::with(|h| h.gpio_pulldown_configure(RADIO_BB_PULLDOWN, GPIOPD_DOWN));

        hal::with(|h| h.gpio_pin_output(RADIO_GPIO_BB_ON, 0));
        hal::with(|h| h.udelay(100_000));
        hal::with(|h| h.gpio_pin_output(RADIO_GPIO_RADIO_ON, 1));
        hal::with(|h| h.udelay(100_000));
        hal::with(|h| h.gpio_pin_output(RADIO_GPIO_BB_RESET, 1));
        hal::with(|h| h.udelay(100_000));
        hal::with(|h| h.gpio_pin_output(RADIO_GPIO_BB_RESET, 0));
        hal::with(|h| h.udelay(100_000));

        hal::with(|h| h.gpio_pin_use_as_input(RADIO_GPIO_BB_DETECT));
        let detect = hal::with(|h| h.gpio_pin_state(RADIO_GPIO_BB_DETECT));
        if detect != 0 {
            util::buffer_printf(
                "radio: comm board not present, powered on, or at+xdrv=10,2 had been issued.\r\n",
            );
            return -1;
        }

        util::buffer_printf("radio: comm board detected.\r\n");

        if !radio_wait_for_ok(10) {
            util::buffer_printf("radio: no response from baseband!\r\n");
            return -1;
        }

        util::buffer_printf("radio: setting speed to 750000 baud.\r\n");

        radio_write("at+ipr=750000\r\n");

        // Wait a millisecond for the command to clear the UART.
        hal::with(|h| h.udelay(1000));
        hal::with(|h| h.uart_set_baud_rate(RADIO_UART, 750_000));

        if !radio_wait_for_ok(10) {
            util::buffer_printf("radio: no response from baseband!\r\n");
            return -1;
        }

        lock_state().available = true;

        util::buffer_printf("radio: ready.\r\n");

        speaker_setup();

        0
    }

    pub fn radio_init() {
        radio_setup();
    }

    pub fn radio_write(s: &str) -> i32 {
        let bytes = s.as_bytes();
        hal::with(|h| h.uart_write(RADIO_UART, bytes))
    }

    pub fn radio_read(buf: &mut [u8], len: i32) -> i32 {
        let l = len.min(buf.len() as i32);
        if l <= 1 {
            return 0;
        }
        let l = l as usize;
        let mut i = 0usize;
        let mut cur_line = 0usize;

        while i < l - 1 {
            let mut n = 0i32;
            let start_time = hal::with(|h| h.timer_get_system_microtime());
            while n == 0 {
                let avail = l - 1 - i;
                n = hal::with(|h| h.uart_read(RADIO_UART, &mut buf[i..i + avail], 10_000));
                if n > avail as i32 {
                    n = avail as i32;
                }
                if n == 0 && hal::with(|h| h.has_elapsed(start_time, 500_000)) {
                    return i as i32;
                }
                if n < 0 {
                    n = 0;
                }
            }

            i += n as usize;
            if i >= l {
                i = l - 1;
            }
            buf[i] = 0;

            let line_slice = &buf[cur_line..i];
            if contains_sub(line_slice, b"OK\r") {
                break;
            } else if contains_sub(line_slice, b"ERROR\r") {
                break;
            } else {
                if let Some(x) = line_slice.iter().position(|&b| b == b'\r') {
                    cur_line += x;
                }
                let next_slice = &buf[cur_line..i];
                if let Some(x) = next_slice.iter().position(|&b| b == b'\n') {
                    cur_line += x;
                }
            }
        }

        i as i32
    }

    pub fn radio_wait_for_ok(tries: i32) -> bool {
        radio_cmd("at\r\n", tries)
    }

    pub fn radio_cmd(cmd: &str, tries: i32) -> bool {
        if !ensure_response_buf() {
            return false;
        }
        let mut st = lock_state();
        for _ in 0..tries {
            radio_write(cmd);
            let len = RESPONSE_BUF_SIZE as i32 - 1;
            let n = radio_read(&mut st.response_buf, len);
            if n == 0 {
                continue;
            }
            let end = n as usize;
            let resp = &st.response_buf[..end];
            if contains_sub(resp, b"\nOK\r") || contains_sub(resp, b"\rOK\r") {
                return true;
            }
        }
        false
    }

    fn radio_nvram_read_idx(idx: i32) -> Option<Vec<u8>> {
        let cmd = format!("at+xdrv=9,1,{}\r\n", idx);
        radio_write(&cmd);

        let mut cur_buf_size = 100usize;
        let mut cur_buf = vec![0u8; cur_buf_size];
        let cur_pos = radio_read(&mut cur_buf, cur_buf_size as i32);
        let mut cur_pos = if cur_pos < 0 { 0 } else { cur_pos as usize };
        while cur_pos == cur_buf_size - 1 {
            cur_buf_size += 100;
            cur_buf.resize(cur_buf_size, 0);
            let rem = cur_buf_size - cur_pos;
            let c = radio_read(&mut cur_buf[cur_pos..cur_buf_size], rem as i32);
            if c <= 0 {
                break;
            }
            cur_pos += c as usize;
        }

        let marker = format!("+XDRV: 9,1,0,{},", idx);
        let marker = marker.as_bytes();
        if cur_pos < marker.len() {
            return None;
        }
        let mut found = None;
        for pos in 0..=(cur_pos - marker.len()) {
            if &cur_buf[pos..pos + marker.len()] == marker {
                found = Some(pos);
                break;
            }
        }
        let found = found?;
        let mut pos = found + marker.len();

        if cur_pos >= pos + 4 && &cur_buf[pos..pos + 4] == b"NULL" {
            return None;
        }
        // The C code's memcmp includes the terminating NUL; also handle the
        // ordinary "NULL\r" form.
        if cur_pos >= pos + 5 && &cur_buf[pos..pos + 5] == b"NULL\0" {
            return None;
        }

        let mut out = Vec::new();
        while pos < cur_pos {
            let b = cur_buf[pos];
            if b == b'\r' || b == b'\n' || b == 0 {
                break;
            }
            if pos + 1 >= cur_pos {
                break;
            }
            let hi = hex_digit(cur_buf[pos]);
            let lo = hex_digit(cur_buf[pos + 1]);
            let (hi, lo) = match (hi, lo) {
                (Some(h), Some(l)) => (h, l),
                _ => break,
            };
            out.push((hi << 4) | lo);
            pos += 2;
        }
        Some(out)
    }

    fn radio_nvram_read_all() -> Vec<u8> {
        let mut res = Vec::new();
        let mut idx = 0i32;
        loop {
            match radio_nvram_read_idx(idx) {
                Some(line) if !line.is_empty() => {
                    res.extend_from_slice(&line);
                    idx += 1;
                }
                _ => return res,
            }
        }
    }

    fn ensure_nvram(require_available: bool) -> Option<Vec<u8>> {
        {
            let st = lock_state();
            if require_available && !st.available {
                return None;
            }
            if let Some(v) = &st.nvram {
                return Some(v.clone());
            }
        }
        util::buffer_printf("radio: reading baseband nvram... ");
        let data = radio_nvram_read_all();
        util::buffer_printf("done\r\n");
        let mut st = lock_state();
        if require_available && !st.available {
            return None;
        }
        st.nvram_len = data.len();
        st.nvram = Some(data.clone());
        Some(data)
    }

    pub fn nvram_get(type_in: i32) -> Option<Vec<u8>> {
        let nvram = ensure_nvram(true)?;
        let mut cursor = 0usize;
        while cursor < nvram.len() {
            if cursor + 4 > nvram.len() {
                break;
            }
            let ty = ((nvram[cursor] as i32) << 8) | nvram[cursor + 1] as i32;
            let size = (((nvram[cursor + 2] as usize) << 8) | nvram[cursor + 3] as usize) * 2;
            if size < 4 {
                break;
            }
            if cursor + size > nvram.len() {
                break;
            }
            let data = &nvram[cursor + 4..cursor + size];
            if ty == type_in {
                return Some(data.to_vec());
            }
            cursor += size;
        }
        None
    }

    pub fn radio_nvram_get(type_in: i32) -> Option<Vec<u8>> {
        nvram_get(type_in)
    }

    pub fn radio_nvram_list() {
        let nvram = match ensure_nvram(false) {
            Some(v) => v,
            None => return,
        };
        let mut cursor = 0usize;
        while cursor < nvram.len() {
            if cursor + 4 > nvram.len() {
                break;
            }
            let ty = ((nvram[cursor] as i32) << 8) | nvram[cursor + 1] as i32;
            let size = (((nvram[cursor + 2] as usize) << 8) | nvram[cursor + 3] as usize) * 2;
            if size < 4 {
                break;
            }
            if cursor + size > nvram.len() {
                break;
            }
            let data = &nvram[cursor + 4..cursor + size];
            match ty {
                1 => {
                    util::buffer_printf(&format!(
                        "Wi-Fi TX Cal Data : <{} bytes, CRC = {:08X}>\r\n",
                        size - 4,
                        util::crc32(Some(0), data)
                    ));
                }
                4 => {
                    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
                    util::buffer_printf(&format!(
                        "Build name        : {}\r\n",
                        String::from_utf8_lossy(&data[..end])
                    ));
                }
                2 | 3 | 5 => {
                    match ty {
                        2 => util::buffer_printf("Wi-Fi MAC         : "),
                        3 => util::buffer_printf("Bluetooth MAC     : "),
                        _ => util::buffer_printf("Ethernet MAC      : "),
                    }
                    let b = |i: usize| data.get(i).copied().unwrap_or(0);
                    util::buffer_printf(&format!(
                        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}\r\n",
                        b(0),
                        b(1),
                        b(2),
                        b(3),
                        b(4),
                        b(5)
                    ));
                }
                7 => {
                    let val = if data.len() >= 4 {
                        u32::from_le_bytes([data[0], data[1], data[2], data[3]])
                    } else {
                        0
                    };
                    util::buffer_printf(&format!("Unknown data      : {:08X}\r\n", val));
                }
                _ => {
                    util::buffer_printf(&format!(
                        "Unknown entry {}  : <{} bytes @ 0x{:x}>\r\n",
                        ty,
                        size - 4,
                        data.as_ptr() as usize
                    ));
                }
            }
            cursor += size;
        }
    }

    pub fn speaker_setup() -> i32 {
        // Something set at the very beginning.
        radio_cmd("at+xdrv=0,41,25\r\n", 10);

        util::buffer_printf("radio: enabling internal speaker\r\n");

        // Mute everything?
        radio_cmd("at+xdrv=0,1,0,0\r\n", 10);
        radio_cmd("at+xdrv=0,1,0,1\r\n", 10);
        radio_cmd("at+xdrv=0,1,0,2\r\n", 10);
        radio_cmd("at+xdrv=0,1,0,6\r\n", 10);

        // I really don't know.
        radio_cmd("at+xdrv=0,24,1,1\r\n", 10);
        radio_cmd("at+xdrv=0,0,2,2\r\n", 10);

        loudspeaker_vol(100);
        speaker_vol(68);

        // Clock.
        radio_cmd("at+xdrv=0,2,2,10\r\n", 10);
        // Channels?
        radio_cmd("at+xdrv=0,9,2\r\n", 10);
        // Enable i2s?
        radio_cmd("at+xdrv=0,20,1\r\n", 10);
        // Unmute?
        radio_cmd("at+xdrv=0,3,0\r\n", 10);

        util::buffer_printf("radio: internal speaker enabled\r\n");
        0
    }

    fn find_cops_name(buf: &[u8]) -> Option<String> {
        let marker = b"+COPS: ";
        let pos = buf.windows(marker.len()).position(|w| w == marker)?;
        if buf.len() < pos + 13 {
            return None;
        }
        if buf[pos + 7] != b'0' || buf[pos + 8] != b',' {
            return None;
        }
        // C expects the operator name inside quotes starting at pos[12].
        // For a typical "+COPS: 0,0,\"Name\"" response pos[11] is the quote and
        // pos[12] is 'N'.
        let start = if pos + 12 < buf.len() && buf[pos + 11] == b'"' {
            pos + 12
        } else {
            pos + 11
        };
        let mut end = start;
        while end < buf.len() && buf[end] != b'"' && buf[end] != 0 {
            end += 1;
        }
        Some(String::from_utf8_lossy(&buf[start..end]).into_owned())
    }

    pub fn radio_register(timeout: i32) -> i32 {
        let _ = ensure_response_buf();
        let mut buf = [0u8; 256];

        // Enable auto registration.
        radio_cmd("at+cops=0\r\n", 10);

        let start_time = hal::with(|h| h.timer_get_system_microtime());
        loop {
            if hal::with(|h| h.has_elapsed(start_time, (timeout as u64) * 1000)) {
                return -1;
            }

            radio_write("at+cops?\r\n");
            let n = { let __n = buf.len() as i32; radio_read(&mut buf, __n) } as usize;
            let end = n.min(buf.len());
            match find_cops_name(&buf[..end]) {
                Some(name) if !name.is_empty() => {
                    util::buffer_printf(&format!("radio: Registered with {}\r\n", name));
                    return 0;
                }
                Some(_) => {
                    // Registration succeeded but no operator name was reported.
                    util::buffer_printf("radio: Registered\r\n");
                    return 0;
                }
                None => {
                    // The C code checks mode/format at pos[7]/pos[8] and retries.
                    let marker = b"+COPS: ";
                    if let Some(pos) = buf[..end].windows(marker.len()).position(|w| w == marker) {
                        if end >= pos + 9 && (buf[pos + 7] != b'0' || buf[pos + 8] != b',') {
                            radio_cmd("at+cops=0\r\n", 10);
                        }
                    }
                    continue;
                }
            }
        }
    }

    fn wait_for_call_answered() {
        let mut buf = [0u8; 256];
        let marker = b"+XCALLSTAT: ";
        loop {
            buf.fill(0);
            let n = { let __n = buf.len() as i32; radio_read(&mut buf, __n) };
            let end = if n < 0 { 0 } else { (n as usize).min(buf.len()) };
            let mut callstat = -1;
            let mut search = 0usize;
            while end >= marker.len() && search <= end.saturating_sub(marker.len()) {
                let found = (search..=end - marker.len())
                    .find(|&p| &buf[p..p + marker.len()] == marker);
                let pos = match found {
                    Some(p) => p,
                    None => break,
                };
                let comma = match buf[pos..end].iter().position(|&b| b == b',') {
                    Some(c) => pos + c,
                    None => break,
                };
                let val = comma + 1;
                if val < end {
                    if buf[val] == b'0' {
                        util::buffer_printf("radio: Call answered\r\n");
                        callstat = 0;
                        break;
                    }
                    search = val + 1;
                } else {
                    break;
                }
            }
            if callstat == 0 {
                break;
            }
        }
    }

    pub fn radio_call(number: &str) {
        util::buffer_printf("radio: Setting up audio\r\n");
        hal::with(|h| h.audiohw_switch_normal_call(true));

        radio_cmd("at+xdrv=0,4\r\n", 10);
        radio_cmd("at+xdrv=0,20,0\r\n", 10);

        // Mute everything?
        radio_cmd("at+xdrv=0,1,0,0\r\n", 10);
        radio_cmd("at+xdrv=0,1,0,1\r\n", 10);
        radio_cmd("at+xdrv=0,1,0,2\r\n", 10);
        radio_cmd("at+xdrv=0,1,0,6\r\n", 10);

        // I really don't know.
        radio_cmd("at+xdrv=0,24,1,1\r\n", 10);
        // Note this is different from before.
        radio_cmd("at+xdrv=0,0,1,1\r\n", 10);
        // Microphone volume?
        radio_cmd("at+xdrv=0,1,100,1\r\n", 10);

        loudspeaker_vol(40);
        speaker_vol(68);

        // Clock.
        radio_cmd("at+xdrv=0,2,2,10\r\n", 10);
        // Channels?
        radio_cmd("at+xdrv=0,9,2\r\n", 10);
        // Enable i2s?
        radio_cmd("at+xdrv=0,20,1\r\n", 10);
        // Unmute?
        radio_cmd("at+xdrv=0,3,0\r\n", 10);

        // Get notifications.
        radio_cmd("at+xcallstat=1\r\n", 10);

        util::buffer_printf("radio: Dialing\r\n");

        let buf = format!("atd{};\r\n", number);
        radio_cmd(&buf, 10);
        radio_cmd("at+cmut=0\r\n", 10);
        radio_cmd("at+xdrv=4,0,0,0,0,0\r\n", 10);
        speaker_vol(68);
        radio_cmd("at+xdrv=4,0,0,0,0,0\r\n", 10);

        wait_for_call_answered();

        radio_cmd("at+xdrv=4,0,0,0,0,0\r\n", 10);
        // Why the same thing again?
        radio_cmd("at+xdrv=0,4\r\n", 10);
        radio_cmd("at+xdrv=0,20,0\r\n", 10);
        radio_cmd("at+xcallstat=0\r\n", 10);
    }

    pub fn radio_hangup() {
        radio_cmd("at+chld=1\r\n", 10);
        radio_cmd("at+xctms=0\r\n", 10);
        hal::with(|h| h.audiohw_switch_normal_call(false));
        speaker_setup();
    }

    pub fn loudspeaker_vol(vol: i32) {
        let buf = format!("at+xdrv=0,1,{},2\r\n", vol);
        radio_cmd(&buf, 10);
    }

    pub fn speaker_vol(vol: i32) {
        let buf = format!("at+xdrv=0,1,{},0\r\n", vol);
        radio_cmd(&buf, 10);
    }

    fn cmd_radio_send(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            util::buffer_printf(&format!("Usage: {} <command>\r\n", argv[0]));
            return EINVAL;
        }

        radio_write(&argv[1]);
        radio_write("\r\n");

        let mut buf = vec![0u8; 0x1000];
        let mut c = radio_read(&mut buf, 0x1000);
        let text = {
            let end = if c < 0 { 0 } else { (c as usize).min(buf.len()) };
            String::from_utf8_lossy(&buf[..end]).into_owned()
        };
        util::buffer_printf(&format!("radio reply: {}", text));

        while c == 0x1000 - 1 {
            buf.fill(0);
            c = radio_read(&mut buf, 0x1000);
            let end = if c < 0 { 0 } else { (c as usize).min(buf.len()) };
            util::buffer_printf(&format!(
                "{}",
                String::from_utf8_lossy(&buf[..end])
            ));
        }

        util::buffer_printf("\n");
        SUCCESS
    }

    fn cmd_radio_nvram_list(_argv: &[String]) -> u32 {
        radio_nvram_list();
        SUCCESS
    }

    fn cmd_radio_register(_argv: &[String]) -> u32 {
        util::buffer_printf("Registering with cellular network...\r\n");
        if radio_register(10 * 1000) != 0 {
            util::buffer_printf("Failed.\r\n");
        }
        SUCCESS
    }

    fn cmd_radio_call(argv: &[String]) -> u32 {
        if argv.len() < 2 {
            util::buffer_printf(&format!("Usage: {} <phone number>\r\n", argv[0]));
            return EINVAL;
        }

        util::buffer_printf(&format!("Calling {}...\r\n", argv[1]));
        radio_call(&argv[1]);
        SUCCESS
    }

    fn cmd_radio_hangup(_argv: &[String]) -> u32 {
        radio_hangup();
        SUCCESS
    }

    pub fn register_commands() {
        crate::commands::register_commands(&[
            crate::commands::OpibCommand {
                name: "radio_send",
                description: "send a command to the baseband",
                routine: cmd_radio_send,
            },
            crate::commands::OpibCommand {
                name: "radio_nvram_list",
                description: "list entries in baseband NVRAM",
                routine: cmd_radio_nvram_list,
            },
            crate::commands::OpibCommand {
                name: "radio_register",
                description: "register with a cellular network",
                routine: cmd_radio_register,
            },
            crate::commands::OpibCommand {
                name: "radio_call",
                description: "make a call",
                routine: cmd_radio_call,
            },
            crate::commands::OpibCommand {
                name: "radio_hangup",
                description: "hang up",
                routine: cmd_radio_hangup,
            },
        ]);
    }
}

pub use radio::*;
