use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let webos_enabled = env::var("CARGO_FEATURE_WEBOS").is_ok();

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let compat_c = manifest_dir.join("../../packaging/webos/glibc_compat.c");
    println!("cargo:rerun-if-changed={}", compat_c.display());

    if target_arch == "arm" && target_os == "linux" && webos_enabled {
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let obj = out_dir.join("glibc_compat.o");
        let dynsym = out_dir.join("webos_dynsym.list");
        std::fs::write(&dynsym, "{\n    getrandom;\n};\n").expect("write webos_dynsym.list");

        let cc = env::var("CC_armv7_unknown_linux_gnueabi")
            .unwrap_or_else(|_| "arm-webos-linux-gnueabi-gcc".to_owned());
        let status = Command::new(&cc)
            .args([
                "-c",
                "-O2",
                "-fPIC",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-DWEBOS_WRAP_SYSCALL",
                "-march=armv7-a",
                "-mtune=cortex-a9",
                "-mfpu=neon-vfpv3",
                "-mfloat-abi=softfp",
            ])
            .arg(&compat_c)
            .arg("-o")
            .arg(&obj)
            .status()
            .expect("failed to invoke cross-compiler for glibc_compat.c");
        assert!(status.success(), "glibc_compat.c compilation failed");

        println!("cargo:rustc-link-arg={}", obj.display());
        println!(
            "cargo:rustc-link-arg=-Wl,--dynamic-list={}",
            dynsym.display()
        );
        println!("cargo:rustc-link-arg=-Wl,--wrap=syscall");
    }
}
