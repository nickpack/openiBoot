//! Host simulator / command-line front-end for the Rust OpeniBoot port.
//!
//! On bare-metal ARM targets the library entry points in [`openiboot`] drive
//! the bootloader directly; this binary runs the same command interpreter on
//! a desktop host so scripts and image/command logic can be exercised.

use ::openiboot::{commands, init, openiboot, util, OPENIBOOT_VERSION_STR};
use std::io::{self, BufRead, Write};

fn host_printf_handler(text: &str) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

fn print_banner() {
    println!("OpeniBoot {} (host simulator)", OPENIBOOT_VERSION_STR);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        match args[0].as_str() {
            "--version" | "-v" => {
                println!("{}", OPENIBOOT_VERSION_STR);
                return;
            }
            "--help" | "-h" => {
                print_banner();
                println!("usage: openiboot [command [args...]]");
                println!("Without arguments, starts an interactive command console.");
                return;
            }
            _ => {}
        }
    }

    util::add_printf_handler(Some(host_printf_handler));
    init::init_setup();
    init::init_boot_modules();

    if !args.is_empty() {
        let line = args.join(" ");
        let ret = commands::run_line(&line);
        if ret != 0 {
            eprintln!("{}", util::strerr(ret));
            std::process::exit(1);
        }
        return;
    }

    openiboot::openiboot_console();

    let stdin = io::stdin();
    let mut input = stdin.lock();
    loop {
        print!("openiboot> ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        match input.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if trimmed == "exit" || trimmed == "quit" {
                    break;
                }
                let ret = commands::run_line(trimmed);
                if ret != 0 {
                    println!("{}", util::strerr(ret));
                }
            }
            Err(e) => {
                eprintln!("input error: {}", e);
                break;
            }
        }
    }
}
