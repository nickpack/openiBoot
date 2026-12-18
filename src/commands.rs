//! Command parser and registry (port of `commands.c` / `commands.h`).


#[cfg(all(feature = "bare-metal", target_os = "none"))]
#[allow(unused_imports)]
use crate::bare_prelude::*;
use crate::error::{EINVAL, ENOENT, SUCCESS};
use crate::util;
use core::sync::atomic::AtomicI32;
use crate::alloc::sync::{Mutex, OnceLock};

pub type CommandRoutine = fn(&[String]) -> u32;

#[derive(Clone)]
pub struct OpibCommand {
    pub name: &'static str,
    pub description: &'static str,
    pub routine: CommandRoutine,
}

/// Makes commands automatically use output from the last command.
pub static RECEIVED_FILE_SIZE: AtomicI32 = AtomicI32::new(0);

fn registry() -> &'static Mutex<Vec<OpibCommand>> {
    static R: OnceLock<Mutex<Vec<OpibCommand>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn register_command(cmd: OpibCommand) {
    let mut r = registry().lock().unwrap();
    if !r.iter().any(|c| c.name == cmd.name) {
        r.push(cmd);
    }
}

pub fn register_commands(cmds: &[OpibCommand]) {
    for c in cmds {
        register_command(c.clone());
    }
}

pub fn command_list() -> Vec<OpibCommand> {
    registry().lock().unwrap().clone()
}

/// Parse a command line the way `command_parse` does: skip leading tabs and
/// spaces, strip `#` comments outside quotes, then tokenize.
pub fn command_parse(str: &str) -> Vec<String> {
    let s = str.trim_start_matches(|c| c == '\t' || c == ' ');
    let bytes = s.as_bytes();
    let mut quote = false;
    let mut end = bytes.len();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'"' => quote = !quote,
            b'#' if !quote => {
                end = i;
                break;
            }
            _ => {}
        }
    }
    util::tokenize(&s[..end])
}

pub fn command_run(argv: &[String]) -> u32 {
    if argv.is_empty() {
        return SUCCESS;
    }
    let cmds = command_list();
    for cmd in cmds {
        if cmd.name == argv[0] {
            return (cmd.routine)(argv);
        }
    }
    ENOENT
}

pub fn run_line(line: &str) -> u32 {
    let argv = command_parse(line);
    command_run(&argv)
}

pub fn cmd_help(_argv: &[String]) -> u32 {
    let mut out = String::new();
    for cmd in command_list() {
        out.push_str(&format!("{:<20}{}\r\n", cmd.name, cmd.description));
    }
    util::buffer_printf(&out);
    SUCCESS
}

pub fn cmd_reboot(_argv: &[String]) -> u32 {
    crate::arch_arm::arm::reboot();
    SUCCESS
}

pub fn cmd_md(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <address> <len>\r\n", argv[0]));
        return EINVAL;
    }
    let address = util::parse_number_u32(&argv[1]);
    let len = util::parse_number_u32(&argv[2]);
    util::buffer_printf(&format!(
        "dumping memory 0x{:x} - 0x{:x}\r\n",
        address,
        address.wrapping_add(len)
    ));
    util::buffer_dump_memory(address, len as i32);
    SUCCESS
}

pub fn cmd_hexdump(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <address> <len>\r\n", argv[0]));
        return EINVAL;
    }
    let address = util::parse_number_u32(&argv[1]) as usize;
    let len = util::parse_number_u32(&argv[2]) as i32;
    util::buffer_printf(&format!(
        "dumping memory 0x{:x} - 0x{:x}\r\n",
        address,
        (address as u32).wrapping_add(len as u32)
    ));
    util::hexdump(address as *const u8, len);
    SUCCESS
}

pub fn cmd_cat(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <address> <len>\r\n", argv[0]));
        return EINVAL;
    }
    let address = util::parse_number_u32(&argv[1]) as usize;
    let len = util::parse_number_u32(&argv[2]) as usize;
    let slice = unsafe { core::slice::from_raw_parts(address as *const u8, len) };
    let text = String::from_utf8_lossy(slice);
    util::buffer_print(&text);
    SUCCESS
}

pub fn cmd_mwb(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <address> <data>\r\n", argv[0]));
        return EINVAL;
    }
    let address = util::parse_number_u32(&argv[1]) as *mut u8;
    let data = util::parse_number_u32(&argv[2]) as u8;
    unsafe {
        *address = data;
    }
    util::buffer_printf(&format!("Written to 0x{:x} to 0x{:x}\r\n", data, address as usize));
    SUCCESS
}

pub fn cmd_mws(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <address> <string>\r\n", argv[0]));
        return EINVAL;
    }
    let address = util::parse_number_u32(&argv[1]) as *mut u8;
    let bytes = argv[2].as_bytes();
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), address, bytes.len());
        *address.add(bytes.len()) = 0;
    }
    util::buffer_printf(&format!("Written {} to 0x{:x}\r\n", argv[2], address as usize));
    SUCCESS
}

pub fn cmd_mw(argv: &[String]) -> u32 {
    if argv.len() < 3 {
        util::buffer_printf(&format!("Usage: {} <address> <data>\r\n", argv[0]));
        return EINVAL;
    }
    let address = util::parse_number_u32(&argv[1]) as *mut u32;
    let data = util::parse_number_u32(&argv[2]);
    unsafe {
        *address = data;
    }
    util::buffer_printf(&format!("Written to 0x{:x} to 0x{:x}\r\n", data, address as usize));
    SUCCESS
}

pub fn cmd_echo(argv: &[String]) -> u32 {
    for a in argv.iter().skip(1) {
        util::buffer_printf(&format!("{} ", a));
    }
    util::buffer_printf("\r\n");
    SUCCESS
}

pub fn cmd_version(_argv: &[String]) -> u32 {
    util::buffer_printf(&format!("{}\r\n", crate::OPENIBOOT_VERSION_STR));
    SUCCESS
}

pub fn register_builtin_commands() {
    register_commands(&[
        OpibCommand { name: "help", description: "list the available commands", routine: cmd_help },
        OpibCommand { name: "reboot", description: "reboot the device", routine: cmd_reboot },
        OpibCommand { name: "md", description: "display a block of memory as 32-bit integers", routine: cmd_md },
        OpibCommand { name: "hexdump", description: "display a block of memory like 'hexdump -C'", routine: cmd_hexdump },
        OpibCommand { name: "cat", description: "dumps a block of memory", routine: cmd_cat },
        OpibCommand { name: "mwb", description: "write a byte into a memory address", routine: cmd_mwb },
        OpibCommand { name: "mws", description: "write a string into a memory address", routine: cmd_mws },
        OpibCommand { name: "mw", description: "write a 32-bit dword into a memory address", routine: cmd_mw },
        OpibCommand { name: "echo", description: "echo back a line", routine: cmd_echo },
        OpibCommand { name: "version", description: "display the version string", routine: cmd_version },
    ]);
}
