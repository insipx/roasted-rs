
_default:
    @just --list

flash:
    nix develop .#xtensa -c cargo build -p roasted-zippy --profile firmware --target xtensa-esp32s3-none-elf --features debug
    espflash flash \
    --chip esp32s3 \
    --port /dev/ttyACM1 \
    --partition-table crates/zippy/partitions.csv \
    --target-app-partition ota_0 \
    --monitor \
    ./target/xtensa-esp32s3-none-elf/firmware/roasted-zippy
build:
    cargo build --release -p roasted-daemon

check:
    nix develop .#xtensa -c cargo check -p roasted-zippy --profile firmware --target xtensa-esp32s3-none-elf

# Report static RAM usage for the Zippy firmware ELF.
zippy-memory elf="":
    ./dev/zippy-memory.sh {{ quote(elf) }}

# Launch the Gaggimate mock server.
mock:
    cargo run -p gm-mock

slides:
    nix develop .#slidev -c npm --prefix slides ci
    nix develop .#slidev -c npm --prefix slides run dev
