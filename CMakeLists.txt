cmake_minimum_required(VERSION 3.16)

project(VideoPlayer LANGUAGES CXX)

# 未指定时按发布版编译，否则解码后的像素处理没有优化。
get_property(is_multi_config GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
if(NOT is_multi_config AND NOT CMAKE_BUILD_TYPE)
    set(CMAKE_BUILD_TYPE Release CACHE STRING "Build type" FORCE)
endif()

include(GNUInstallDirs)
include(CheckCXXCompilerFlag)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
set(CMAKE_VERBOSE_MAKEFILE ON)

option(ENABLE_ASAN "Enable AddressSanitizer" OFF)
option(ENABLE_TSAN "Enable ThreadSanitizer" OFF)
option(ENABLE_UBSAN "Enable UndefinedBehaviorSanitizer" OFF)
option(VIDEOPLAYER_STATIC_MEDIA "Link the configured FFmpeg and SDL2 static libraries" OFF)

if(ENABLE_ASAN AND ENABLE_TSAN)
    message(FATAL_ERROR "AddressSanitizer (ASan) and ThreadSanitizer (TSan) cannot be enabled at the same time.")
endif()

set(SANITIZER_COMPILE_FLAGS "")
set(SANITIZER_LINK_FLAGS "")

if(ENABLE_ASAN)
    list(APPEND SANITIZER_COMPILE_FLAGS -fsanitize=address -fno-omit-frame-pointer -g)
    list(APPEND SANITIZER_LINK_FLAGS -fsanitize=address)
endif()

if(ENABLE_TSAN)
    list(APPEND SANITIZER_COMPILE_FLAGS -fsanitize=thread -g)
    list(APPEND SANITIZER_LINK_FLAGS -fsanitize=thread)
endif()

if(ENABLE_UBSAN)
    list(APPEND SANITIZER_COMPILE_FLAGS -fsanitize=undefined -fno-omit-frame-pointer -g)
    list(APPEND SANITIZER_LINK_FLAGS -fsanitize=undefined)
endif()

set(HARDENING_FLAGS_COMMON
    -Wall -Wformat -Wformat=2 -Wconversion -Wimplicit-fallthrough
    -Werror=format-security
    -fstack-protector-strong
)

if(UNIX AND NOT APPLE)
    list(APPEND HARDENING_FLAGS_COMMON
        -fstack-clash-protection
        -U_FORTIFY_SOURCE -D_FORTIFY_SOURCE=3
        -fPIE
    )
endif()

list(APPEND HARDENING_FLAGS_COMMON -D_GLIBCXX_ASSERTIONS)

set(HARDENING_LINKER_FLAGS "")

if(UNIX AND NOT APPLE)
    list(APPEND HARDENING_LINKER_FLAGS
        -pie
        -Wl,-z,noexecstack
        -Wl,-z,relro
        -Wl,-z,now
        -Wl,--as-needed
        -Wl,-z,nodlopen
        -Wl,--no-copy-dt-needed-entries
    )
endif()

if(CMAKE_CXX_COMPILER_ID MATCHES "GNU")
    list(APPEND HARDENING_FLAGS_COMMON -Wtrampolines)
    if(CMAKE_CXX_COMPILER_VERSION VERSION_GREATER_EQUAL 12.0)
        list(APPEND HARDENING_FLAGS_COMMON -Wbidi-chars=any)
    endif()
    if(CMAKE_CXX_COMPILER_VERSION VERSION_GREATER_EQUAL 13.0)
        list(APPEND HARDENING_FLAGS_COMMON -fstrict-flex-arrays=3)
    endif()
    if(CMAKE_CXX_COMPILER_VERSION VERSION_GREATER_EQUAL 15.0)
        list(APPEND HARDENING_FLAGS_COMMON -fzero-init-padding-bits=all)
    endif()
endif()

if(CMAKE_SYSTEM_PROCESSOR MATCHES "x86_64|AMD64")
    list(APPEND HARDENING_FLAGS_COMMON -fcf-protection=full)
elseif(CMAKE_SYSTEM_PROCESSOR MATCHES "aarch64")
    list(APPEND HARDENING_FLAGS_COMMON -mbranch-protection=standard)
endif()

set(HARDENING_FLAGS_PRODUCTION
    -fno-delete-null-pointer-checks
    -fno-strict-overflow
    -fno-strict-aliasing
)

check_cxx_compiler_flag("-ftrivial-auto-var-init=zero" HAS_FLAG_TRIVIAL_AUTO_VAR_INIT_ZERO)
if(HAS_FLAG_TRIVIAL_AUTO_VAR_INIT_ZERO)
    list(APPEND HARDENING_FLAGS_PRODUCTION -ftrivial-auto-var-init=zero)
endif()

set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTORCC ON)
set(CMAKE_AUTOUIC ON)

find_package(Qt6 REQUIRED COMPONENTS Widgets OpenGLWidgets OpenGL Svg Network)
find_package(SDL2 REQUIRED)
find_package(PkgConfig REQUIRED)
if(NOT WIN32)
    find_package(Iconv REQUIRED)
endif()
if(UNIX AND NOT APPLE)
    # 桌面媒体控制和阻止息屏都通过会话总线实现。
    find_package(Qt6 REQUIRED COMPONENTS DBus)
endif()

if(VIDEOPLAYER_STATIC_MEDIA)
    if(CMAKE_VERSION VERSION_LESS 3.22)
        message(FATAL_ERROR "Static FFmpeg linking requires CMake 3.22 or newer")
    endif()
    if(NOT TARGET SDL2::SDL2-static)
        message(FATAL_ERROR "SDL2 static target SDL2::SDL2-static is unavailable")
    endif()
    set(PKG_CONFIG_ARGN --static)
endif()

pkg_check_modules(FFMPEG REQUIRED IMPORTED_TARGET
    libavformat 
    libavcodec 
    libavutil 
    libavfilter
    libswscale
)

if(VIDEOPLAYER_STATIC_MEDIA)
    get_target_property(ffmpeg_link_libraries PkgConfig::FFMPEG INTERFACE_LINK_LIBRARIES)
    foreach(component IN ITEMS avfilter avformat avcodec swresample swscale avutil)
        set(static_archive_found FALSE)
        foreach(library_dir IN LISTS FFMPEG_LIBRARY_DIRS)
            set(static_archive "${library_dir}/lib${component}.a")
            list(FIND ffmpeg_link_libraries "${static_archive}" static_archive_index)
            if(NOT static_archive_index EQUAL -1 AND EXISTS "${static_archive}")
                set(static_archive_found TRUE)
                break()
            endif()
        endforeach()
        if(NOT static_archive_found)
            message(FATAL_ERROR "Static media requires ${component} from FFMPEG_LIBRARY_DIRS as a static archive")
        endif()
    endforeach()
endif()

# 没有 libass 时仍可编译，ASS 字幕只显示文字。
find_path(ASS_INCLUDE_DIR ass/ass.h)
find_library(ASS_LIBRARY ass)

add_executable(VideoPlayer
    ass_renderer.cpp
    log.cpp
    main.cpp
    demuxer.cpp
    decoder.cpp
    h264_packet.cpp
    hardware_frame.cpp
    image_buffer_pool.cpp
    nvdec_session.cpp
    cuda_texture.cpp
    ambient_sampler.cpp
    deinterlacer.cpp
    frame_image.cpp
    av_clock.cpp
    video_widget.cpp
    video_scaler.cpp
    playlist_store.cpp
    playlist_name_dialog.cpp
    playlist_management_dialog.cpp
    system_appearance.cpp
    theme.cpp
    style_loader.cpp
    icon_loader.cpp
    message_dialog.cpp
    audio_placeholder.cpp
    empty_state.cpp
    fullscreen_controls.cpp
    hdr_tone_map.cpp
    dialog_title_bar.cpp
    media_files.cpp
    media_open_dialog.cpp
    media_info_overlay.cpp
    picture_subtitle.cpp
    playback_history.cpp
    playback_session.cpp
    play_order.cpp
    seek_slider.cpp
    bounded_dialog.cpp
    shortcuts_help_dialog.cpp
    sleep_inhibitor.cpp
    main_window.cpp
    launch_request.cpp
    single_instance.cpp
    stream_name.cpp
    subtitle_overlay.cpp
    subtitle_track.cpp
    text_encoding.cpp
    thumbnail_reader.cpp
    volumemeter.cpp
    sdl_audio_backend.cpp
    video_sync_thread.cpp
    resources.qrc
)

target_compile_options(VideoPlayer PRIVATE
    ${HARDENING_FLAGS_COMMON}
    $<$<CONFIG:Release,RelWithDebInfo>:${HARDENING_FLAGS_PRODUCTION}>
    -isystem /usr/local/include
)

target_link_options(VideoPlayer PRIVATE
    ${HARDENING_LINKER_FLAGS}
)

if(SANITIZER_COMPILE_FLAGS)
    target_compile_options(VideoPlayer PRIVATE ${SANITIZER_COMPILE_FLAGS})
    target_link_options(VideoPlayer PRIVATE ${SANITIZER_LINK_FLAGS})
endif()

target_include_directories(VideoPlayer SYSTEM PRIVATE
    ${FFMPEG_INCLUDE_DIRS}
    ${SDL2_INCLUDE_DIRS}
    third/spdlog/include
)

if(NOT VIDEOPLAYER_STATIC_MEDIA)
    target_link_directories(VideoPlayer PRIVATE ${FFMPEG_LIBRARY_DIRS})
endif()

target_link_libraries(VideoPlayer PRIVATE
    Qt6::Widgets
    Qt6::OpenGLWidgets
    Qt6::OpenGL
    Qt6::Svg
    Qt6::Network
    PkgConfig::FFMPEG
    ${CMAKE_DL_LIBS}
)
if(VIDEOPLAYER_STATIC_MEDIA)
    target_link_libraries(VideoPlayer PRIVATE SDL2::SDL2-static)
else()
    target_link_libraries(VideoPlayer PRIVATE SDL2::SDL2)
endif()

if(ASS_INCLUDE_DIR AND ASS_LIBRARY)
    target_compile_definitions(VideoPlayer PRIVATE VIDEOPLAYER_ASS)
    target_include_directories(VideoPlayer SYSTEM PRIVATE ${ASS_INCLUDE_DIR})
    target_link_libraries(VideoPlayer PRIVATE ${ASS_LIBRARY})
else()
    message(WARNING "没有找到 libass，ASS 字幕将只显示文字，不显示样式和特效")
endif()

if(WIN32)
    set_target_properties(VideoPlayer PROPERTIES WIN32_EXECUTABLE TRUE)
else()
    target_link_libraries(VideoPlayer PRIVATE Iconv::Iconv)
endif()
if(APPLE)
    set_target_properties(VideoPlayer PROPERTIES MACOSX_BUNDLE TRUE)
    target_link_libraries(VideoPlayer PRIVATE "-framework IOKit" "-framework CoreFoundation")
elseif(UNIX)
    target_sources(VideoPlayer PRIVATE mpris_service.cpp)
    target_compile_definitions(VideoPlayer PRIVATE VIDEOPLAYER_MPRIS)
    target_link_libraries(VideoPlayer PRIVATE Qt6::DBus)
endif()

install(TARGETS VideoPlayer
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
    BUNDLE DESTINATION .
)

install(FILES packaging/INTERNAL-NOTICE.txt packaging/THIRD-PARTY-NOTICES.md
    DESTINATION ${CMAKE_INSTALL_DATADIR}/doc/VideoPlayer
)
install(FILES third/spdlog/LICENSE
    DESTINATION ${CMAKE_INSTALL_DATADIR}/doc/VideoPlayer/licenses
    RENAME spdlog-MIT.txt
)
install(FILES third/spdlog/include/spdlog/fmt/bundled/fmt.license.rst
    DESTINATION ${CMAKE_INSTALL_DATADIR}/doc/VideoPlayer/licenses
    RENAME fmt-MIT.txt
)

if(UNIX AND NOT APPLE)
    install(FILES packaging/VideoPlayer.desktop
        DESTINATION ${CMAKE_INSTALL_DATADIR}/applications
    )
    install(FILES icons/app_icon.svg
        DESTINATION ${CMAKE_INSTALL_DATADIR}/icons/hicolor/scalable/apps
        RENAME VideoPlayer.svg
    )
endif()

set(PACKAGE_VERSION_DEFAULT "0.1.0")
if(DEFINED ENV{PACKAGE_VERSION} AND NOT "$ENV{PACKAGE_VERSION}" STREQUAL "")
    set(PACKAGE_VERSION "$ENV{PACKAGE_VERSION}")
else()
    set(PACKAGE_VERSION "${PACKAGE_VERSION_DEFAULT}")
endif()

set(CPACK_PACKAGE_NAME "VideoPlayer")
set(CPACK_PACKAGE_VENDOR "gyl30")
set(CPACK_PACKAGE_CONTACT "gyl30")
set(CPACK_PACKAGE_VERSION "${PACKAGE_VERSION}")
set(CPACK_PACKAGE_INSTALL_DIRECTORY "VideoPlayer")
set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "A local video player built with Qt, FFmpeg and SDL")
set(CPACK_RESOURCE_FILE_LICENSE "${CMAKE_CURRENT_SOURCE_DIR}/packaging/INTERNAL-NOTICE.txt")

if(UNIX AND NOT APPLE)
    set(CPACK_PACKAGING_INSTALL_PREFIX "/usr")
    if(EXISTS "/etc/debian_version")
        set(CPACK_GENERATOR "DEB")
        set(CPACK_DEBIAN_FILE_NAME DEB-DEFAULT)
        set(CPACK_DEBIAN_PACKAGE_SECTION "video")
        set(CPACK_DEBIAN_PACKAGE_SHLIBDEPS ON)

        # SVG 图标和平台插件由 Qt 动态加载，不会出现在 ELF 的依赖列表中。
        execute_process(
            COMMAND dpkg-query -S "*/qt6/plugins/iconengines/libqsvgicon.so"
            OUTPUT_VARIABLE svg_plugin_owner
            RESULT_VARIABLE svg_plugin_status
            ERROR_QUIET
        )
        if(NOT svg_plugin_status EQUAL 0)
            message(FATAL_ERROR "缺少 Qt SVG 图标插件，请安装发行版提供的插件包")
        endif()
        string(REGEX MATCH "^[^: \n]+" svg_plugin_package "${svg_plugin_owner}")
        set(CPACK_DEBIAN_PACKAGE_DEPENDS "qt6-qpa-plugins, ${svg_plugin_package}, fonts-noto-cjk")
        if(VIDEOPLAYER_STATIC_MEDIA)
            string(APPEND CPACK_DEBIAN_PACKAGE_DEPENDS ", libasound2 (>= 1.2.0), libpulse0")
        endif()

        file(READ "/etc/os-release" package_os_release)
        string(REGEX MATCH "(^|\n)ID=\"?([a-z0-9_-]+)" unused "${package_os_release}")
        set(package_distribution "${CMAKE_MATCH_2}")
        string(REGEX MATCH "(^|\n)VERSION_ID=\"?([0-9.]+)" unused "${package_os_release}")
        string(APPEND package_distribution "${CMAKE_MATCH_2}")
        set(CPACK_DEBIAN_PACKAGE_RELEASE "1~${package_distribution}")
    elseif(EXISTS "/etc/redhat-release")
        set(CPACK_GENERATOR "RPM")
        set(CPACK_RPM_FILE_NAME RPM-DEFAULT)
        set(CPACK_RPM_PACKAGE_LICENSE "NOASSERTION")
        set(CPACK_RPM_PACKAGE_GROUP "Applications/Multimedia")
        set(CPACK_RPM_PACKAGE_RELEASE_DIST ON)
        set(CPACK_RPM_PACKAGE_REQUIRES "qt6-qtsvg, font(notosanscjksc)")
        set(CPACK_RPM_EXCLUDE_FROM_AUTO_FILELIST_ADDITION
            /usr/share/applications
            /usr/share/icons
            /usr/share/icons/hicolor
            /usr/share/icons/hicolor/scalable
            /usr/share/icons/hicolor/scalable/apps
        )
    endif()
endif()

include(CPack)

include(CTest)
if(BUILD_TESTING)
    add_subdirectory(tests)
endif()
