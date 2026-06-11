#!/usr/bin/env sh
set -eu

if [ "$#" -eq 0 ]; then
    echo "usage: $0 <elf> [<elf> ...]" >&2
    exit 2
fi

find_readelf() {
    if [ "${ESP_READELF:-}" != "" ]; then
        echo "$ESP_READELF"
        return 0
    fi
    for tool in xtensa-esp32s3-elf-readelf xtensa-esp-elf-readelf llvm-readelf readelf; do
        if command -v "$tool" >/dev/null 2>&1; then
            echo "$tool"
            return 0
        fi
    done
    return 1
}

matches_xtensa() {
    case "$1" in
        *"Machine:"*"Tensilica Xtensa"* | *"Machine:"*"Xtensa"* | *"Tensilica Xtensa"* | *"Xtensa"*)
            return 0
            ;;
        *)
            return 1
            ;;
    esac
}

readelf_tool=""
if readelf_tool="$(find_readelf)"; then
    :
else
    readelf_tool=""
fi

for artifact in "$@"; do
    if [ ! -f "$artifact" ]; then
        echo "missing ESP32-S3 artifact: $artifact" >&2
        exit 1
    fi

    if [ "$readelf_tool" != "" ]; then
        header="$("$readelf_tool" -h "$artifact" 2>&1 || true)"
        if matches_xtensa "$header"; then
            echo "ok: $artifact is Xtensa"
            continue
        fi
        echo "$artifact is not an Xtensa ELF according to $readelf_tool" >&2
        echo "$header" >&2
        exit 1
    fi

    if command -v file >/dev/null 2>&1; then
        description="$(file "$artifact")"
        if matches_xtensa "$description"; then
            echo "ok: $artifact is Xtensa"
            continue
        fi
        echo "$artifact is not an Xtensa ELF according to file(1)" >&2
        echo "$description" >&2
        exit 1
    fi

    echo "no readelf-compatible tool or file(1) available for ESP32-S3 artifact check" >&2
    exit 1
done
