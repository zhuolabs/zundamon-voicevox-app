#!/usr/bin/env bash
set -euo pipefail

output=$(realpath -m -- "$1")
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
ndk=${ANDROID_NDK_HOME:-${sdk:+$sdk/ndk/28.2.13676358}}
if [[ -z "$ndk" ]]; then
    echo 'Set ANDROID_HOME or ANDROID_NDK_HOME to build the Rust libraries.' >&2
    exit 1
fi
toolchain=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
if [[ ! -x "$toolchain/aarch64-linux-android26-clang" ]]; then
    echo 'Android NDK 28.2.13676358 on Linux x64 is required.' >&2
    exit 1
fi

manifest=../crates/voice-clock-android/Cargo.toml
target_dir="$(dirname "$output")/rust-target"
cargo build --locked --manifest-path "$manifest" --target-dir "$target_dir" --features bindgen --lib --bin voice-clock-bindgen
(
    cd "$(dirname "$manifest")"
    "$target_dir/debug/voice-clock-bindgen" generate --library "$target_dir/debug/libvoice_clock_android.so" \
        --language kotlin --no-format --metadata-no-deps --out-dir "$output/kotlin"
)

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$toolchain/aarch64-linux-android26-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$toolchain/x86_64-linux-android26-clang"
for target in aarch64-linux-android x86_64-linux-android; do
    abi=x86_64
    if [[ "$target" == aarch64-linux-android ]]; then abi=arm64-v8a; fi
    cargo build --locked --manifest-path "$manifest" --target-dir "$target_dir" --target "$target" --release --lib
    install -Dm644 "$target_dir/$target/release/libvoice_clock_android.so" "$output/jniLibs/$abi/libvoice_clock_android.so"
done
