# OpeniBoot

OpeniBoot is a bootloader for selected early Apple ARM devices. This tree
contains the Rust port of OpeniBoot: a pure-Rust Cargo project with no
external crate dependencies.

The Rust implementation preserves the original C port's functional layout and
device behavior while replacing its C, header, assembly, SCons, and Makefile
sources.

## Repository layout

```text
assets/
  installer/              Installer artwork embedded by the Rust build
  mk8900image/            Image templates and certificate used by mk8900image
src/
  lib.rs                  Crate entry point and version metadata
  bin/                    Command-line binaries
  drivers/                Protocol and peripheral drivers
  platforms/              S5L8720, S5L8900, S5L8920, and A4 SoC ports
  arch_arm/               ARM startup, exception, assembly, and host task support
  hfs/                    HFS+ filesystem implementation
  tools/                  Rust implementations of the original host tools
tests/                    Integration and layout tests
targets/                  Bare-metal ARM target specs and linker script
.cargo/config.toml        Linker flags for the bare-metal targets
rust-boot                 Builds flashable images, replacing `scons <Device>`
Cargo.toml                Cargo package, features, and binaries
LICENSE.txt               GPL-3.0-or-later license text
```

## Building

The host simulator, tests, and tools are built with stable Cargo and do not
require SCons, Make, libssl, libpng, libcurl, libusb, libreadline, or pthread:

```sh
cargo build
cargo build --release
cargo test --all-targets
cargo check --all-targets --all-features
```

## Building firmware images

Flashable device images are produced by the `rust-boot` script, which
replaces the original `scons <Device>` workflow:

```sh
./rust-boot iPhone2G            # one device
./rust-boot all                 # every device and installer variant
```

Requirements:

* a nightly Rust toolchain with `rust-src`
  (`rustup toolchain install nightly --component rust-src`) — needed for
  `build-std` on the bare ARM targets
* the GNU ARM embedded toolchain (`arm-none-eabi-gcc`)

Device names match the original SCons targets: `iPhone2G`,
`iPhone2G-Installer`, `iPhone3G`, `iPhone3G-Installer`, `iPodTouch1G`,
`iPodTouch1G-Installer`, `iPodTouch2G`, `iPhone3GS`, `iPhone4`, `iPad1G`,
`aTV2G`, and `iPodTouch4G`. Each build leaves its artifacts in `out/`:

```text
out/iphone_2g_openiboot.elf    linked ELF image
out/iphone_2g_openiboot.bin    mk8900image container (the old `.bin`)
out/iphone_2g_openiboot.img3   img3 image for recovery mode (S5L8900/8720)
```

The manual equivalent of `./rust-boot iPhone2G` is:

```sh
cargo build --release --bin mk8900image
cargo +nightly build -Zbuild-std=core,alloc,panic_abort -Zjson-target-spec \
    --release --target targets/armv6-none-openiboot.json \
    --bin openiboot-device --features iphone2g,bare-metal
target/release/mk8900image \
    target/armv6-none-openiboot/release/openiboot-device \
    out/iphone_2g_openiboot.img3 assets/mk8900image/template.img3
```

`targets/armv6-none-openiboot.json` covers the ARM11 devices (S5L8900 and
S5L8720) and `targets/armv7a-none-openiboot.json` the Cortex-A8 devices
(S5L8920 and A4); `targets/openiboot.ld` places the image at `0x0` exactly
like the original `-Ttext=0x0` link.

## Binaries

```sh
cargo run --bin openiboot -- --help
cargo run --bin mk8900image -- infile outfile assets/mk8900image/template.img3 assets/mk8900image/iphonelinux.der
cargo run --bin pcf -- input.pcf output.oif
cargo run --bin oif -- font.oif A
cargo run --bin bin2c -- -cz input.bin output.c
```

The `openiboot` binary is a host simulator and interactive command console.
The other binaries replace the original host utilities:

* `mk8900image`: create OpeniBoot-compatible img2/img3 files
* `pcf`: convert X11 PCF fonts to OpeniBoot `.oif` fonts
* `oif`: render a character from an `.oif` font
* `bin2c`: embed a binary file as a C byte array

## Device selection

Cargo features select the active device or SoC:

* `iphone2g`
* `iphone3g`
* `ipod_touch_1g`
* `ipod_touch_2g`
* `iphone3gs`
* `iphone4`
* `ipad_1g`
* `atv2g`
* `ipod_touch_4g`
* `a4`

S5L8900 boot targets:

* `menu` — the default MenuEnv target
* `installer` — the InstallerEnv target

Architecture support:

* `bare-metal` — compile for the bare-metal ARM targets; required together
  with a device feature whenever `rust-boot` builds a firmware image

Device features infer their SoC platform automatically. `OPENIBOOT_PLATFORM`
may also be set at compile time to select `s5l8900`, `s5l8720`, `s5l8920`, or
`a4` explicitly:

```sh
OPENIBOOT_PLATFORM=a4 cargo check --all-targets --all-features
```

Device behavior is selected through runtime-compatible `active_device()` and
`active_platform()` helpers, so multiple device features can coexist in one
library build.

## Image creation

To run OpeniBoot from recovery mode, create an img3 image:

```sh
cargo run --release --bin mk8900image -- \
  openiboot.bin openiboot.img3 \
  assets/mk8900image/template.img3 \
  assets/mk8900image/iphonelinux.der
```

To run OpeniBoot from DFU mode, create a raw binary image and use the
appropriate device-specific recovery procedure.

## Boot menu

OpeniBoot 0.3 reads `/boot/menu.lst` when the menu target is used:

```text
title iOS
auto

title Android
kernel "(hd0,1)/idroid/zImage" "console=tty root=/dev/ram0 init=/init rw"
initrd "(hd0,1)/idroid/android.img.gz"

title iX
kernel "(hd0,1)/iX/zImage" "console=tty root=/dev/ram0 init=/init rw"
initrd "(hd0,1)/iX/initrd.img.gz"
```

## Hardware warning

NAND write functions in the A4 port remain historically dangerous. Unless the
device-specific NAND behavior and recovery procedure are fully understood,
avoid NAND writes on A4 devices; they can require a restore, may permanently
damage NAND blocks, and can leave the device in an unrecoverable state.

## License

OpeniBoot is distributed under the GNU General Public License, version 3 or
later. See `LICENSE.txt`.

Apple and iPhone are trademarks of Apple Inc. Android is a trademark of Google
LLC. Product names are used for identification only and do not imply
association or endorsement.
