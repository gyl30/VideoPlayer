fn main() {
    println!("cargo:rustc-check-cfg=cfg(cuda_gl)");
    println!("cargo:rerun-if-changed=src/playback/cuda.c");
    println!("cargo:rerun-if-env-changed=VP_DISABLE_CUDA_GL");
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux")
        || std::env::var_os("VP_DISABLE_CUDA_GL").is_some()
    {
        return;
    }
    let mut build = cc::Build::new();
    let mut libraries = vec!["ffnvcodec"];
    if let Some(prefix) = std::env::var_os("FFMPEG_DIR") {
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
    if build
        .file("src/playback/cuda.c")
        .try_compile("vp_cuda")
        .is_ok()
    {
        println!("cargo:rustc-link-lib=dl");
        println!("cargo:rustc-cfg=cuda_gl");
    }
}
