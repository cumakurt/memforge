//! `memforge doctor` — diagnose physical acquisition capability.

use std::path::Path;

use crate::core::paths::{DEV_MEM, MEMFORGE_KAC_CONTROL, MEMFORGE_KAC_SYSFS_OUT};
use crate::core::utils::is_effective_root;
use crate::core::MemForgeError;

fn read_trimmed(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().trim_end_matches('\0').to_string())
}

pub fn run_doctor() -> Result<(), MemForgeError> {
    use std::io::Read;

    println!("MemForge doctor");
    println!("===============");
    println!(
        "privilege: {}",
        if is_effective_root() {
            "root"
        } else {
            "non-root"
        }
    );
    println!(
        "devmem: {}",
        if Path::new(DEV_MEM).exists() {
            "present"
        } else {
            "missing"
        }
    );
    println!(
        "kac_control: {}",
        if Path::new(MEMFORGE_KAC_CONTROL).exists() {
            "loaded"
        } else {
            "not loaded"
        }
    );
    if let Some(outp) = read_trimmed(MEMFORGE_KAC_SYSFS_OUT) {
        println!("kac_out_path: {outp}");
    }

    if Path::new(DEV_MEM).exists() && is_effective_root() {
        let mut f = std::fs::File::open(DEV_MEM)?;
        let mut b = [0u8; 1];
        match f.read(&mut b) {
            Ok(0) => println!("devmem_probe: EOF at start (unexpected)"),
            Ok(_) => println!("devmem_probe: low-memory read OK (first byte readable)"),
            Err(e) => println!("devmem_probe: failed ({e})"),
        }
    } else if !is_effective_root() {
        println!("devmem_probe: skipped (root required)");
    } else {
        println!("devmem_probe: skipped (/dev/mem missing)");
    }

    println!();
    println!("assessment:");
    if !is_effective_root() {
        println!("- Not root: full physical dump paths are not available.");
    } else if !Path::new(DEV_MEM).exists() {
        println!("- /dev/mem is unavailable on this host/kernel.");
    } else {
        println!("- /dev/mem exists, but many kernels still enforce STRICT_DEVMEM after low MB.");
    }
    if Path::new(MEMFORGE_KAC_CONTROL).exists() {
        println!("- memforge_kac loaded: fallback path is ready.");
    } else {
        println!("- memforge_kac not loaded: fallback unavailable until module load/build.");
    }
    println!("- Recommended command: memforge dump --type physical --physical-backend auto");
    Ok(())
}
