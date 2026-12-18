//! Bare-metal firmware image entry.
//!
//! This binary carries no code of its own: the reset vector, exception
//! vectors and boot sequence live in `openiboot::arch_arm::entry`. Build it
//! for one of the `*-none-openiboot` targets with a device feature, e.g.
//!
//! ```sh
//! cargo +nightly build --release --target targets/armv6-none-openiboot.json \
//!     --bin openiboot-device --features iphone2g,bare-metal
//! ```

#![cfg_attr(all(feature = "bare-metal", target_os = "none"), no_std)]
#![cfg_attr(all(feature = "bare-metal", target_os = "none"), no_main)]

#[allow(unused_extern_crates)]
extern crate openiboot;

/// Host stand-in so `cargo build/test --all-targets --all-features` still
/// links on a workstation: the real entry point is `_start` in
/// `openiboot::arch_arm::entry`, which only exists on the bare ARM targets.
#[cfg(not(all(feature = "bare-metal", target_os = "none")))]
fn main() {
    eprintln!(
        "openiboot-device is a bare-metal image; build it for one of the\n\
         *-none-openiboot targets, or use ./rust-boot <Device>"
    );
}
