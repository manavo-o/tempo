#!/bin/sh
set -eu

project=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$project"

usage() {
    echo "Usage: $0 [--target <aarch64-apple-ios|aarch64-apple-ios-sim>] [--release|--debug]" >&2
    exit 2
}

target="${CARGO_BUILD_TARGET:-}"
profile="debug"
cargo_profile_flag=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --target)
            [ "$#" -ge 2 ] || usage
            target="$2"
            shift 2
            ;;
        --release)
            profile="release"
            cargo_profile_flag="--release"
            shift
            ;;
        --debug)
            profile="debug"
            cargo_profile_flag=""
            shift
            ;;
        -h|--help)
            usage
            ;;
        *)
            usage
            ;;
    esac
done

if [ -z "$target" ]; then
    case "${PLATFORM_NAME:-iphonesimulator}" in
        iphoneos)
            target="aarch64-apple-ios"
            ;;
        iphonesimulator)
            target="aarch64-apple-ios-sim"
            ;;
        *)
            echo "Unsupported PLATFORM_NAME: ${PLATFORM_NAME:-}" >&2
            exit 1
            ;;
    esac
fi

case "$target" in
    aarch64-apple-ios)
        sdk_platform="iphoneos"
        ;;
    aarch64-apple-ios-sim)
        sdk_platform="iphonesimulator"
        ;;
    *)
        echo "Unsupported iOS Rust target: $target" >&2
        exit 1
        ;;
esac

export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}"

if [ ! -f "$project/.upstream/generated/anki_descriptors.bin" ]; then
    "$project/script/bootstrap"
fi

# Clear Xcode-injected environment variables that can confuse cc-rs during Cargo builds.
unset SDKROOT ARCHS PLATFORM_NAME EFFECTIVE_PLATFORM_NAME || true

cargo build --locked --target "$target" --no-default-features --features ffi $cargo_profile_flag

src_lib="$project/target/$target/$profile/libtempo_review.a"
dest_dir="$project/ios/Vendor/$sdk_platform"
mkdir -p "$dest_dir"
cp -f "$src_lib" "$dest_dir/libtempo_review.a"
echo "Built $dest_dir/libtempo_review.a ($target, $profile)"
