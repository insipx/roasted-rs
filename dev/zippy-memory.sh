#!/usr/bin/env bash
set -euo pipefail

if [[ ${1:-} == -h || ${1:-} == --help ]]; then
    printf 'Usage: %s [FIRMWARE_ELF]\n' "${0##*/}"
    exit 0
fi

if (( $# > 1 )); then
    printf 'Usage: %s [FIRMWARE_ELF]\n' "${0##*/}" >&2
    exit 2
fi

repo_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
elf=${1:-"$repo_dir/target/xtensa-esp32s3-none-elf/firmware/roasted-zippy"}
if [[ ! -f "$elf" ]]; then
    printf 'Firmware ELF not found: %s\n' "$elf" >&2
    exit 1
fi

printf 'Firmware ELF: %s\n\n' "$elf"
{
    size -A -d -- "$elf" &&
        printf '@symbols\n' &&
        nm -S --size-sort --radix=d -C -- "$elf"
} | awk '
    function human_size(bytes,    unit) {
        if (bytes < 1024) {
            return sprintf("%d B", bytes)
        }
        unit = 1
        while (bytes >= 1024 && unit < 4) {
            bytes /= 1024
            unit++
        }
        return sprintf("%.1f %s", bytes, units[unit])
    }

    BEGIN {
        split("B KiB MiB GiB", units)
    }

    $0 == "@symbols" {
        reading_symbols = 1
        next
    }

    !reading_symbols {
        if ($1 ~ /^\.(bss|data(\.wifi)?|noinit|dram2_uninit)$/) {
            data += $2
        } else if ($1 ~ /^\.(rwtext(\.wifi)?|vectors)$/) {
            iram += $2
        } else if ($1 == ".stack") {
            stack = $2
        }
        next
    }

    $3 ~ /^[bBdD]$/ && $1 ~ /^[0-9]+$/ && $2 ~ /^[0-9]+$/ {
        name = $0
        sub(/^[[:space:]]*[0-9]+[[:space:]]+[0-9]+[[:space:]]+[bBdD][[:space:]]+/, "", name)
        rows[++count] = sprintf("%10s  %-4s  0x%08x  %s", human_size($2), $3, $1, name)
    }

    END {
        printf "%-40s  %10s\n", "RAM region", "Size"
        printf "%-40s  %10s\n", "----------------------------------------", "----------"
        printf "%-40s  %10s\n", "Static data (includes reserved heap)", human_size(data)
        printf "%-40s  %10s\n", "Instruction RAM", human_size(iram)
        printf "%-40s  %10s\n", "Stack reservation", human_size(stack)

        printf "\nLargest static data symbols\n"
        printf "%10s  %-4s  %-10s  %s\n", "Size", "Type", "Address", "Symbol"
        printf "%10s  %-4s  %-10s  %s\n", "----------", "----", "----------", "------"
        for (i = count; i > 0 && i > count - 20; i--) {
            print rows[i]
        }
    }
'
