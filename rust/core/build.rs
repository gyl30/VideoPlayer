use std::{env, path::PathBuf};

fn main() {
    let mut bindings = bindgen::Builder::default()
        .header_contents("media.h", "#include <SDL_audio.h>\n#include <SDL.h>\n#include <ass/ass.h>")
        .allowlist_function("SDL_(InitSubSystem|OpenAudioDevice|CloseAudioDevice|PauseAudioDevice|QueueAudio|GetQueuedAudioSize|ClearQueuedAudio|GetError)")
        .allowlist_var("SDL_INIT_AUDIO|AUDIO_F32SYS")
        .allowlist_function("ass_(library_init|library_done|renderer_init|renderer_done|set_fonts|set_frame_size|read_memory|free_track|render_frame|process_chunk|process_codec_private|new_track)")
        .layout_tests(false)
        .generate_comments(false);
    for name in ["sdl2", "libass"] {
        let lib = pkg_config::probe_library(name).expect("请安装 SDL2 和 libass 开发包");
        for path in lib.include_paths {
            bindings = bindings.clang_arg(format!("-I{}", path.display()));
        }
    }
    bindings
        .generate()
        .unwrap()
        .write_to_file(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("media.rs"))
        .unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
