#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
headers=$(qmake6 -query QT_INSTALL_HEADERS)
"${CXX:-c++}" -std=c++17 -fPIC -I"$headers" -I"$headers/QtCore" -I"$headers/QtGui" -I"$headers/QtSvg" \
    scripts/export-icons.cpp -L"$(qmake6 -query QT_INSTALL_LIBS)" -lQt6Svg -lQt6Gui -lQt6Core -o "$work/export"
"$work/export" >"$work/icons.bin"
output=rust/ui/assets/icons.bin
case "$*" in
    --check) cmp "$work/icons.bin" "$output" ;;
    "") cp "$work/icons.bin" "$output" ;;
    *) echo "用法：$0 [--check]" >&2; exit 2 ;;
esac
