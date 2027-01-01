use std::env;

fn harden_cuda(build: &mut cc::Build) {
    for flag in [
        "-Wformat=2",
        "-Werror=format-security",
        "-Werror=implicit-function-declaration",
        "-Werror=incompatible-pointer-types",
        "-Werror=int-conversion",
        "-fstack-protector-strong",
        "-fstack-clash-protection",
        "-fstrict-flex-arrays=3",
    ] {
        build.flag_if_supported(flag);
    }
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if arch == "x86_64" {
        build.flag_if_supported("-fcf-protection=full");
    } else if arch == "aarch64" {
        build.flag_if_supported("-mbranch-protection=standard");
    }
    if env::var("OPT_LEVEL").as_deref() != Ok("0") {
        for flag in [
            "-fno-delete-null-pointer-checks",
            "-fno-strict-overflow",
            "-fno-strict-aliasing",
            "-ftrivial-auto-var-init=zero",
        ] {
            build.flag_if_supported(flag);
        }
        if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            build.flag("-U_FORTIFY_SOURCE").flag("-D_FORTIFY_SOURCE=3");
        }
        // Clang 15 会接受该选项却生成错误代码。此处仅在 GCC 上探测。
        if matches!(arch.as_str(), "x86_64" | "aarch64")
            && build.try_get_compiler().is_ok_and(|cc| cc.is_like_gnu())
        {
            build.flag_if_supported("-fzero-call-used-regs=used-gpr");
        }
    }
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(cuda_gl)");
    println!("cargo:rerun-if-changed=src/playback/cuda.c");
    println!("cargo:rerun-if-env-changed=VP_DISABLE_CUDA_GL");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux")
        || env::var_os("VP_DISABLE_CUDA_GL").is_some()
    {
        return;
    }
    let mut build = cc::Build::new();
    let mut libraries = vec!["ffnvcodec"];
    if let Some(prefix) = env::var_os("FFMPEG_DIR") {
        build.include(std::path::PathBuf::from(prefix).join("include"));
    } else {
        libraries.push("libavutil");
    }
    for name in libraries {
        let Ok(lib) = pkg_config::Config::new().cargo_metadata(false).probe(name) else {
            return;
        };
        build.includes(lib.include_paths);
    }
    harden_cuda(&mut build);
    if let Err(error) = build.file("src/playback/cuda.c").try_compile("vp_cuda") {
        println!("cargo:warning=CUDA 互操作模块编译失败，改用主存上传：{error}");
        return;
    }
    println!("cargo:rustc-link-lib=dl");
    println!("cargo:rustc-cfg=cuda_gl");
}
