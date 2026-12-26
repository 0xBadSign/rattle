// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! Opens a symbolic link with `O_NOFOLLOW`, whose number the program picks by the target's name: by `cfg`, and by
//! `std::env::consts`. If std took another system's flags than those names say, the link would be followed with no error.

use std::env::consts;
use std::os::unix::fs::OpenOptionsExt;

#[cfg(target_os = "macos")]
const BY_CFG: i32 = 0x100;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const BY_CFG: i32 = 0x2_0000;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const BY_CFG: i32 = 0x8000;
#[cfg(target_os = "macos")]
const ELOOP: i32 = 62;
#[cfg(target_os = "linux")]
const ELOOP: i32 = 40;

fn main() -> u8 {
    let by_name = match (consts::OS, consts::ARCH) {
        ("macos", _) => 0x100,
        (_, "aarch64") => 0x8000,
        _ => 0x2_0000,
    };
    let folder = format!("nofollow.{}", std::process::id());
    std::fs::create_dir(&folder).unwrap();
    let (target, link) = (format!("{folder}/target"), format!("{folder}/link"));
    std::fs::write(&target, "x").unwrap();
    std::os::unix::fs::symlink("target", &link).unwrap();
    let open = |flag| std::fs::OpenOptions::new().read(true).custom_flags(flag).open(&link);
    // With no flag the link has to open. Then an error with a flag comes from the flag.
    let followed = open(0).is_ok();
    let error = |flag| open(flag).err()?.raw_os_error();
    let errors = [error(BY_CFG), error(by_name)];
    std::fs::remove_dir_all(&folder).unwrap();
    println!("opened with no flag: {followed}, the error with the flag by cfg: {:?}, by consts: {:?}", errors[0], errors[1]);
    if followed && errors == [Some(ELOOP), Some(ELOOP)] { 0 } else { 1 }
}
