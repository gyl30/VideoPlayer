fn main() {
    println!("cargo:rerun-if-changed=src/window.h");
    let builder = cxx_qt_build::CxxQtBuilder::new()
        .qt_module("Gui")
        .qt_module("Widgets")
        .file("src/main.rs")
        .cpp_file("src/window.cpp");
    // 只把该包的桥接头文件目录添加到 C++ 搜索路径。
    unsafe {
        builder.cc_builder(|cc| {
            cc.include("src");
        })
    }
    .build();
}
