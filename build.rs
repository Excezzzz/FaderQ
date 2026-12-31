use std::{env, path::PathBuf};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    println!("cargo:rerun-if-changed=src/jack.c");
    println!("cargo:rerun-if-changed=src/filter.c");
    println!("cargo:rerun-if-changed=src/duck.c");
    println!("cargo:rerun-if-changed=src/pin.c");
    println!("cargo:rerun-if-changed=src/dsp.c");
    let pw = pkg_config::Config::new()
        .probe("libpipewire-0.3")
        .expect("Install PipeWire development headers");
    cc::Build::new()
        .file("src/filter.c")
        .file("src/duck.c")
        .file("src/jack.c")
        .file("src/pin.c")
        .includes(pw.include_paths)
        .flag("-std=gnu11")
        .compile("msd_filter");
    println!("cargo:rustc-link-lib=dl");

    // PipeWire loads this private LADSPA module in the client process.
    println!("cargo:rerun-if-env-changed=MSD_RNNOISE_PREFIX");
    let module = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("msd_dsp.so");
    let mut compiler = cc::Build::new().opt_level(3).get_compiler().to_command();
    compiler
        .args(["-std=gnu11", "-fPIC", "-shared", "-Wl,-z,defs", "-o"])
        .arg(module)
        .arg("src/dsp.c");
    if let Some(prefix) = env::var_os("MSD_RNNOISE_PREFIX") {
        let prefix = PathBuf::from(prefix);
        let include = prefix.join("include");
        let archive = prefix.join("lib/librnnoise.a");
        println!(
            "cargo:rerun-if-changed={}",
            include.join("rnnoise.h").display()
        );
        println!("cargo:rerun-if-changed={}", archive.display());
        compiler.arg("-I").arg(include).arg(archive);
    } else {
        let rn = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe("rnnoise")
            .expect("Install RNNoise headers or run scripts/prepare-rnnoise.sh and set MSD_RNNOISE_PREFIX");
        for dir in rn.include_paths {
            compiler.arg("-I").arg(dir);
        }
        for dir in rn.link_paths {
            compiler.arg("-L").arg(dir);
        }
        compiler.arg("-lrnnoise");
    }
    let status = compiler.arg("-lm").status().expect("Build DSP module");
    assert!(status.success(), "DSP module build failed");
}
