find_package(Qt6 REQUIRED COMPONENTS Test)

get_target_property(player_sources VideoPlayer SOURCES)
list(REMOVE_ITEM player_sources main.cpp)
list(TRANSFORM player_sources PREPEND "${PROJECT_SOURCE_DIR}/")

# 播放器源码只编译一次，供各测试程序共用。
add_library(player_core OBJECT ${player_sources})
# QtTest 提供入口，避免 SDL 将 main 改写为 SDL_main。
target_compile_definitions(player_core PUBLIC SDL_MAIN_HANDLED)
target_include_directories(player_core PUBLIC "${PROJECT_SOURCE_DIR}")
target_link_libraries(player_core PUBLIC Qt6::Test)

function(copy_player_properties target)
    foreach(property COMPILE_OPTIONS INCLUDE_DIRECTORIES LINK_DIRECTORIES LINK_LIBRARIES LINK_OPTIONS COMPILE_DEFINITIONS)
        get_target_property(value VideoPlayer ${property})
        if(value)
            set_property(TARGET ${target} APPEND PROPERTY ${property} "${value}")
        endif()
    endforeach()
endfunction()

copy_player_properties(player_core)

set(PLAYER_TEST_QPA_PLATFORM "offscreen" CACHE STRING "Qt platform plugin for player tests")

function(add_player_test name)
    add_executable(${name} ${name}.cpp)
    copy_player_properties(${name})
    target_link_libraries(${name} PRIVATE player_core)
    add_test(NAME ${name} COMMAND ${name})
    set_tests_properties(${name} PROPERTIES
        ENVIRONMENT "QT_QPA_PLATFORM=${PLAYER_TEST_QPA_PLATFORM};SDL_AUDIODRIVER=dummy;DBUS_SESSION_BUS_ADDRESS=disabled:"
        TIMEOUT 60
    )
endfunction()

add_player_test(player_tests)
add_player_test(audio_clock_tests)
add_player_test(audio_track_tests)
add_player_test(seek_tests)
add_player_test(render_tests)
add_player_test(navigation_tests)
add_player_test(play_order_tests)
add_player_test(preview_tests)
add_player_test(playlist_ui_tests)
add_player_test(appearance_tests)
add_player_test(interaction_tests)
add_player_test(subtitle_tests)
add_player_test(launch_tests)
set_tests_properties(player_tests audio_track_tests PROPERTIES TIMEOUT 120)
add_dependencies(launch_tests VideoPlayer)
target_compile_definitions(launch_tests PRIVATE VIDEO_PLAYER_EXECUTABLE="$<TARGET_FILE:VideoPlayer>")

if(UNIX AND NOT APPLE)
    add_player_test(desktop_tests)
endif()

if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    target_compile_definitions(player_tests PRIVATE TEST_FFMPEG_FAILURES)
    target_link_options(player_tests PRIVATE
        -Wl,--wrap=avformat_find_stream_info
        -Wl,--wrap=avformat_close_input
        -Wl,--wrap=avcodec_open2
        -Wl,--wrap=avformat_seek_file
        -Wl,--wrap=av_read_frame
        -Wl,--wrap=SDL_OpenAudioDevice
    )
endif()

if(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_SYSTEM_PROCESSOR MATCHES "x86_64|AMD64")
    find_package(Threads REQUIRED)
    add_executable(queue_abort_test queue_abort_test.cpp)
    if(ENABLE_TSAN)
        target_compile_definitions(queue_abort_test PRIVATE VP_QUEUE_TSAN)
    endif()
    target_include_directories(queue_abort_test PRIVATE "${PROJECT_SOURCE_DIR}")
    target_compile_options(queue_abort_test PRIVATE ${SANITIZER_COMPILE_FLAGS})
    target_link_options(queue_abort_test PRIVATE ${SANITIZER_LINK_FLAGS})
    target_link_libraries(queue_abort_test PRIVATE player_hardening Threads::Threads ${CMAKE_DL_LIBS})
    add_test(NAME queue_abort_test COMMAND queue_abort_test)
    set_tests_properties(queue_abort_test PROPERTIES SKIP_RETURN_CODE 77 TIMEOUT 5)
endif()
