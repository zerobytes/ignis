#!/usr/bin/env bash
# Runs the Ignis benchmark on a Linux machine with an NVIDIA GPU (a rented
# cloud GPU such as RunPod, Vast.ai or Lambda) and leaves the JSON report in
# artifacts/benchmarks/. Headless: Vulkan without a window or surface.
#
# Usage, on the Linux machine:
#   curl -O https://raw.githubusercontent.com/zerobytes/ignis/main/scripts/cloud_benchmark.sh
#   bash cloud_benchmark.sh [--scene examples/house-e02.scene.json] [--ref REF]
#                           [--resolutions 960x540,1920x1080] [--poses 4]
#                           [--frames 24] [--warmup 8] [--ticks 120]
#
# Or from an Ignis checkout: bash scripts/cloud_benchmark.sh ...
# Bring the report back with scp (the last lines print its path), then on the
# Mac:
#   ./target/release/ignis calibrate --report <Mac report> --measured <this report>
#
# Container images often expose only CUDA from the driver. Vulkan needs the
# graphics capability: start the container with
# NVIDIA_DRIVER_CAPABILITIES=all (RunPod: environment variable of the pod).
set -euo pipefail

SCENE="examples/house-e02.scene.json"
REF="main"
RESOLUTIONS="960x540,1920x1080"
POSES=4
FRAMES=24
WARMUP=8
TICKS=120
while [ $# -gt 0 ]; do
  case "$1" in
    --scene) SCENE="$2"; shift 2 ;;
    --ref) REF="$2"; shift 2 ;;
    --resolutions) RESOLUTIONS="$2"; shift 2 ;;
    --poses) POSES="$2"; shift 2 ;;
    --frames) FRAMES="$2"; shift 2 ;;
    --warmup) WARMUP="$2"; shift 2 ;;
    --ticks) TICKS="$2"; shift 2 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

[ "$(uname -s)" = "Linux" ] || { echo "This script is for Linux GPU machines." >&2; exit 1; }
SUDO=""
if [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null; then SUDO="sudo"; fi

echo "== System packages"
if command -v apt-get >/dev/null; then
  $SUDO apt-get update -qq
  DEBIAN_FRONTEND=noninteractive $SUDO apt-get install -y -qq \
    build-essential pkg-config git curl ca-certificates libvulkan1 vulkan-tools >/dev/null
else
  echo "No apt-get: install a C toolchain, git, curl, libvulkan1 and vulkan-tools yourself." >&2
fi

echo "== GPU"
if command -v nvidia-smi >/dev/null; then
  nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader
else
  echo "nvidia-smi not found: is this a GPU machine?" >&2
fi
# The NVIDIA Vulkan driver registers an ICD file; containers sometimes lack it.
if ! ls /usr/share/vulkan/icd.d/nvidia_icd.json /etc/vulkan/icd.d/nvidia_icd.json >/dev/null 2>&1; then
  LIB=$(ldconfig -p | awk '/libGLX_nvidia.so.0/{print $NF; exit}')
  if [ -n "$LIB" ]; then
    echo "Registering the NVIDIA Vulkan ICD ($LIB)"
    $SUDO mkdir -p /etc/vulkan/icd.d
    API=$(nvidia-smi --query-gpu=driver_version --format=csv,noheader | head -1)
    printf '{"file_format_version":"1.0.0","ICD":{"library_path":"%s","api_version":"1.3"}}\n' "$LIB" \
      | $SUDO tee /etc/vulkan/icd.d/nvidia_icd.json >/dev/null
    echo "(driver $API)"
  fi
fi
if command -v vulkaninfo >/dev/null; then
  vulkaninfo --summary 2>/dev/null | grep -E "deviceName|driverName|apiVersion" || true
  if ! vulkaninfo --summary 2>/dev/null | grep -qi nvidia; then
    echo "Vulkan does not see the NVIDIA GPU. Restart the container with NVIDIA_DRIVER_CAPABILITIES=all." >&2
    exit 1
  fi
fi

echo "== Rust"
if ! command -v cargo >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi
cargo --version

echo "== Source"
if [ -f Cargo.toml ] && grep -q 'name = "ignis-engine"' Cargo.toml; then
  ROOT="$PWD"
elif [ -f "$(dirname "$0")/../Cargo.toml" ]; then
  ROOT="$(cd "$(dirname "$0")/.." && pwd)"
else
  ROOT="$HOME/ignis"
  [ -d "$ROOT/.git" ] || git clone --depth 1 --branch "$REF" https://github.com/zerobytes/ignis.git "$ROOT"
fi
cd "$ROOT"
git log -1 --format='%h %s' 2>/dev/null || true

echo "== Build (release, no device audio)"
cargo build --locked --release --no-default-features --bin ignis

echo "== Benchmark"
LOG=$(mktemp)
./target/release/ignis benchmark --scene "$SCENE" --resolutions "$RESOLUTIONS" \
  --poses "$POSES" --frames "$FRAMES" --warmup "$WARMUP" --ticks "$TICKS" | tee "$LOG"
REPORT=$(sed -n 's/^Relatório: //p' "$LOG" | head -1)
rm -f "$LOG"
if grep -q '"gpu_adapter": "llvmpipe' "$REPORT" 2>/dev/null; then
  echo "The benchmark ran on llvmpipe (software), not the GPU; the report is not useful." >&2
  exit 1
fi
echo
echo "Report: $REPORT"
echo "Copy it back, for example: scp <user>@<host>:$REPORT artifacts/benchmarks/"
