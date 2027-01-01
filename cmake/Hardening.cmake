include(CheckCXXCompilerFlag)
include(CheckCXXSourceCompiles)

add_library(player_hardening INTERFACE)

function(player_compile_options)
    foreach(flag IN LISTS ARGN)
        string(MAKE_C_IDENTIFIER "VP_CXX_${flag}" probe)
        check_cxx_compiler_flag("${flag}" ${probe})
        if(${probe})
            target_compile_options(player_hardening INTERFACE "${flag}")
        endif()
    endforeach()
endfunction()

# CMake 3.16 还没有 CheckLinkerFlag。部分链接器对未知的 -z 参数只给出警告。
function(player_link_options)
    foreach(flag IN LISTS ARGN)
        string(MAKE_C_IDENTIFIER "VP_LINK_${flag}" probe)
        set(CMAKE_REQUIRED_LINK_OPTIONS "${flag}")
        check_cxx_source_compiles("int main() { return 0; }" ${probe}
            FAIL_REGEX "ignored|unrecognized|unknown (argument|option)|unsupported")
        if(${probe})
            target_link_options(player_hardening INTERFACE "${flag}")
        endif()
    endforeach()
endfunction()

if(MSVC)
    player_compile_options(/W4 /GS /guard:cf)
    player_link_options(/DYNAMICBASE /NXCOMPAT /GUARD:CF)
    return()
endif()

target_compile_options(player_hardening INTERFACE
    -Wall -Wformat=2 -Wconversion -Wimplicit-fallthrough -Werror=format-security
    -fstack-protector-strong
)
target_compile_definitions(player_hardening INTERFACE _GLIBCXX_ASSERTIONS)
if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
    player_compile_options(-Wtrampolines -Wbidi-chars=any -fzero-init-padding-bits=all)
elseif(CMAKE_CXX_COMPILER_ID MATCHES "Clang")
    check_cxx_source_compiles("
        #include <version>
        #ifndef _LIBCPP_HARDENING_MODE_FAST
        #error libc++ fast mode unavailable
        #endif
        int main() { return 0; }" VP_LIBCPP_FAST)
    if(VP_LIBCPP_FAST)
        target_compile_definitions(player_hardening INTERFACE
            _LIBCPP_HARDENING_MODE=_LIBCPP_HARDENING_MODE_FAST)
    endif()
endif()

player_compile_options(-fstrict-flex-arrays=3)
set(production -fno-delete-null-pointer-checks -fno-strict-overflow -fno-strict-aliasing)
check_cxx_compiler_flag("-ftrivial-auto-var-init=zero" VP_AUTO_INIT)
if(VP_AUTO_INIT)
    list(APPEND production -ftrivial-auto-var-init=zero)
endif()

if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|AMD64|amd64)$")
    player_compile_options(-fcf-protection=full)
elseif(CMAKE_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64|ARM64)$")
    player_compile_options(-mbranch-protection=standard)
endif()
# Clang 15 能接受该选项，但生成的寄存器清零代码可能出错。
if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|AMD64|amd64|aarch64|arm64|ARM64)$" AND
   (CMAKE_CXX_COMPILER_ID STREQUAL "GNU" OR CMAKE_CXX_COMPILER_VERSION VERSION_GREATER_EQUAL 16))
    check_cxx_compiler_flag("-fzero-call-used-regs=used-gpr" VP_ZERO_REGS)
    if(VP_ZERO_REGS)
        list(APPEND production -fzero-call-used-regs=used-gpr)
    endif()
endif()

if(UNIX AND NOT APPLE)
    # Qt 的 reduce_relocations 要求编译为 PIC，最终可执行文件仍链接为 PIE。
    player_compile_options(-fPIC -fstack-clash-protection)
    player_link_options(-pie -Wl,-z,noexecstack -Wl,-z,relro -Wl,-z,now
        -Wl,--as-needed -Wl,-z,nodlopen -Wl,--no-copy-dt-needed-entries)
    include(CMakePushCheckState)
    cmake_push_check_state()
    set(CMAKE_REQUIRED_FLAGS "-O2 -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=3")
    check_cxx_source_compiles("
        #include <string.h>
        #if !defined(__USE_FORTIFY_LEVEL) || __USE_FORTIFY_LEVEL < 3
        #error FORTIFY level 3 unavailable
        #endif
        int main() { return 0; }" VP_FORTIFY_3)
    cmake_pop_check_state()
    list(APPEND production -U_FORTIFY_SOURCE "-D_FORTIFY_SOURCE=$<IF:$<BOOL:${VP_FORTIFY_3}>,3,2>")
elseif(MINGW)
    player_link_options(-Wl,--dynamicbase -Wl,--nxcompat)
    if(CMAKE_SIZEOF_VOID_P EQUAL 8)
        player_link_options(-Wl,--high-entropy-va)
    endif()
endif()

target_compile_options(player_hardening INTERFACE
    "$<$<OR:$<CONFIG:Release>,$<CONFIG:RelWithDebInfo>,$<CONFIG:MinSizeRel>>:${production}>")
