#!/usr/bin/env bash
# 使用目标平台的工具检查最终可执行文件，链接器可能忽略部分选项。
set -euo pipefail
export LC_ALL=C
binary=${1:?需要播放器的可执行文件路径}

require() {
    if ! grep -Eq "$1" <<<"$headers"; then
        echo "$binary 缺少 $2" >&2
        exit 1
    fi
}

case $(uname -s) in
    Linux)
        headers=$(readelf -Whld "$binary")
        require 'Type: +DYN ' 'PIE (ET_DYN)'
        require 'FLAGS_1.*[[:space:]]PIE([[:space:]]|$)' 'DF_1_PIE'
        require 'GNU_STACK .* RW +' '不可执行栈'
        require 'GNU_RELRO ' 'RELRO'
        require 'BIND_NOW|FLAGS_1.*[[:space:]]NOW([[:space:]]|$)' '立即绑定'
        ;;
    Darwin)
        headers=$(otool -hv "$binary")
        require 'EXECUTE .*PIE' 'PIE'
        if grep -q ALLOW_STACK_EXECUTION <<<"$headers"; then
            echo "$binary 允许可执行栈" >&2
            exit 1
        fi
        ;;
    MINGW*|MSYS*)
        headers=$(objdump -p "$binary")
        require 'DYNAMIC_BASE' 'ASLR'
        require 'NX_COMPAT' 'DEP'
        if grep -q 'pei-x86-64' <<<"$headers"; then
            require 'HIGH_ENTROPY_VA' '高熵地址随机化'
        fi
        ;;
    *) echo "不支持的检查平台 $(uname -s)" >&2; exit 1 ;;
esac
echo "$binary 加固检查通过"
