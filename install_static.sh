#!/usr/bin/env bash
# Build a standalone static memforge binary in the repository root.
# Output: ./memforge-static (override with OUT_NAME=...)
#
# Usage:
#   chmod +x install_static.sh
#   ./install_static.sh
#
# Optional environment:
#   OUT_NAME=memforge-static
#   TARGET_TRIPLE=x86_64-unknown-linux-musl
#   SKIP_PACKAGE_INSTALL=1
#   INSTALL_MEMFORGE_KAC=0

set -euo pipefail

OUT_NAME="${OUT_NAME:-memforge-static}"
TARGET_TRIPLE="${TARGET_TRIPLE:-x86_64-unknown-linux-musl}"
SKIP_PACKAGE_INSTALL="${SKIP_PACKAGE_INSTALL:-0}"
INSTALL_MEMFORGE_KAC="${INSTALL_MEMFORGE_KAC:-1}"
RUSTUP_HOME_INSTALL="${RUSTUP_HOME:-${HOME}/.rustup}"
CARGO_HOME_INSTALL="${CARGO_HOME:-${HOME}/.cargo}"

log() { printf '[memforge static] %s\n' "$*"; }
warn() { printf '[memforge static] warning: %s\n' "$*" >&2; }
die() { printf '[memforge static] error: %s\n' "$*" >&2; exit 1; }

script_dir() {
  local src
  src="${BASH_SOURCE[0]}"
  while [[ -h "${src}" ]]; do
    local dir
    dir="$(cd -P "$(dirname "${src}")" && pwd)"
    src="$(readlink "${src}")"
    [[ "${src}" != /* ]] && src="${dir}/${src}"
  done
  cd -P "$(dirname "${src}")" && pwd
}

require_linux() {
  case "$(uname -s)" in
    Linux) ;;
    *) die "This script supports Linux only." ;;
  esac
}

as_root() {
  if [[ "${EUID:-}" -eq 0 ]]; then
    "$@"
    return
  fi
  if command -v sudo >/dev/null 2>&1; then
    sudo "$@"
    return
  fi
  die "Root privileges are required for package installation. Install dependencies manually or use SKIP_PACKAGE_INSTALL=1."
}

detect_os() {
  if [[ -r /etc/os-release ]]; then
    # shellcheck source=/dev/null
    . /etc/os-release
    DISTRO_ID="${ID:-unknown}"
    DISTRO_LIKE="${ID_LIKE:-}"
    log "Detected OS: ${PRETTY_NAME:-unknown} (ID=${DISTRO_ID})"
  else
    DISTRO_ID="unknown"
    DISTRO_LIKE=""
    warn "/etc/os-release not found; package installation may be skipped."
  fi
}

install_packages_apt() {
  export DEBIAN_FRONTEND=noninteractive
  as_root apt-get update -y
  as_root apt-get install -y \
    ca-certificates \
    curl \
    build-essential \
    pkg-config \
    musl-tools \
    cmake \
    git
}

install_packages_dnf() {
  as_root dnf makecache -y
  as_root dnf install -y \
    ca-certificates \
    curl \
    gcc \
    gcc-c++ \
    make \
    pkgconf-pkg-config \
    musl-gcc \
    musl-libc-static \
    cmake \
    git
}

install_packages_yum() {
  as_root yum makecache -y
  as_root yum install -y \
    ca-certificates \
    curl \
    gcc \
    gcc-c++ \
    make \
    pkgconfig \
    musl-gcc \
    musl-libc-static \
    cmake \
    git
}

install_packages_pacman() {
  as_root pacman -Sy --noconfirm
  as_root pacman -S --needed --noconfirm \
    base-devel \
    musl \
    pkgconf \
    cmake \
    curl \
    git
}

install_packages_zypper() {
  as_root zypper --non-interactive refresh
  as_root zypper --non-interactive install -y \
    ca-certificates \
    curl \
    gcc \
    gcc-c++ \
    make \
    pkg-config \
    musl-gcc \
    cmake \
    git
}

install_packages_apk() {
  as_root apk update
  as_root apk add --no-cache \
    build-base \
    musl-dev \
    pkgconf \
    cmake \
    curl \
    ca-certificates \
    git
}

install_distro_packages() {
  if [[ "${SKIP_PACKAGE_INSTALL}" == "1" ]]; then
    log "Skipping distro package installation (SKIP_PACKAGE_INSTALL=1)."
    return 0
  fi
  case "${DISTRO_ID}" in
    debian|ubuntu|kali|linuxmint|pop|elementary|raspbian) install_packages_apt ;;
    fedora) install_packages_dnf ;;
    rhel|centos|rocky|almalinux)
      if command -v dnf >/dev/null 2>&1; then install_packages_dnf; else install_packages_yum; fi
      ;;
    arch|manjaro|endeavouros) install_packages_pacman ;;
    opensuse*|sles|opensuse-leap|opensuse-tumbleweed) install_packages_zypper ;;
    alpine) install_packages_apk ;;
    *)
      if [[ "${DISTRO_LIKE}" == *debian* ]] || [[ "${DISTRO_LIKE}" == *ubuntu* ]]; then
        install_packages_apt
        return 0
      fi
      if [[ "${DISTRO_LIKE}" == *rhel* ]] || [[ "${DISTRO_LIKE}" == *fedora* ]]; then
        if command -v dnf >/dev/null 2>&1; then install_packages_dnf; else install_packages_yum; fi
        return 0
      fi
      if [[ "${DISTRO_LIKE}" == *arch* ]]; then
        install_packages_pacman
        return 0
      fi
      warn "Unknown distro: install manually (musl toolchain + build-essential + pkg-config + cmake + git)."
      ;;
  esac
}

# Install kernel headers / devel packages for the running kernel (required for memforge-kac build).
install_kernel_headers_for_kac() {
  if [[ "${INSTALL_MEMFORGE_KAC}" == "0" ]]; then
    return 0
  fi
  if [[ "${SKIP_PACKAGE_INSTALL}" == "1" ]]; then
    warn "Skipping kernel header installation (SKIP_PACKAGE_INSTALL=1)."
    return 0
  fi
  local kr
  kr="$(uname -r)"
  case "${DISTRO_ID}" in
    debian|ubuntu|kali|linuxmint|pop|elementary|raspbian)
      export DEBIAN_FRONTEND=noninteractive
      log "Installing kernel headers for ${kr} (linux-headers-${kr})..."
      as_root apt-get install -y "linux-headers-${kr}" \
        || die "Failed to install linux-headers-${kr}. memforge-kac requires matching headers."
      ;;
    fedora)
      log "Installing kernel-devel for memforge-kac..."
      as_root dnf install -y kernel-devel kernel-headers \
        || die "kernel-devel/kernel-headers install failed; memforge-kac cannot be built."
      ;;
    rhel|centos|rocky|almalinux)
      log "Installing kernel-devel for memforge-kac..."
      if command -v dnf >/dev/null 2>&1; then
        as_root dnf install -y kernel-devel kernel-headers \
          || die "kernel-devel install failed; memforge-kac cannot be built."
      else
        as_root yum install -y kernel-devel kernel-headers \
          || die "kernel-devel install failed; memforge-kac cannot be built."
      fi
      ;;
    arch|manjaro|endeavouros)
      log "Installing linux-headers (Arch)..."
      as_root pacman -Sy --needed --noconfirm linux-headers \
        || die "linux-headers install failed; memforge-kac cannot be built."
      ;;
    opensuse*|sles|opensuse-leap|opensuse-tumbleweed)
      log "Installing kernel-devel (openSUSE)..."
      as_root zypper --non-interactive install -y kernel-default-devel kernel-devel \
        || as_root zypper --non-interactive install -y kernel-devel \
        || die "kernel-devel install failed; memforge-kac cannot be built."
      ;;
    alpine)
      log "Installing linux-headers (Alpine)..."
      as_root apk add --no-cache linux-headers \
        || die "linux-headers install failed; memforge-kac cannot be built."
      ;;
    *)
      if [[ "${DISTRO_LIKE}" == *debian* ]] || [[ "${DISTRO_LIKE}" == *ubuntu* ]]; then
        export DEBIAN_FRONTEND=noninteractive
        as_root apt-get install -y "linux-headers-${kr}" \
          || die "linux-headers-${kr} install failed."
        return 0
      fi
      if [[ "${DISTRO_LIKE}" == *rhel* ]] || [[ "${DISTRO_LIKE}" == *fedora* ]]; then
        if command -v dnf >/dev/null 2>&1; then
          as_root dnf install -y kernel-devel kernel-headers || die "kernel-devel install failed."
        else
          as_root yum install -y kernel-devel kernel-headers || die "kernel-devel install failed."
        fi
        return 0
      fi
      if [[ "${DISTRO_LIKE}" == *arch* ]]; then
        as_root pacman -Sy --needed --noconfirm linux-headers || die "linux-headers install failed."
        return 0
      fi
      die "Unknown distribution '${DISTRO_ID}': install matching kernel headers for '$(uname -r)' or set INSTALL_MEMFORGE_KAC=0."
      ;;
  esac
}

ensure_rust_toolchain() {
  export RUSTUP_HOME="${RUSTUP_HOME_INSTALL}"
  export CARGO_HOME="${CARGO_HOME_INSTALL}"
  export PATH="${CARGO_HOME}/bin:${PATH}"

  if ! command -v cargo >/dev/null 2>&1 || ! cargo --version >/dev/null 2>&1; then
    log "Installing Rust (stable, minimal profile)."
    install -d -m 0755 "$(dirname "${RUSTUP_HOME}")" "${RUSTUP_HOME}" "${CARGO_HOME}"
    local rustup_init
    rustup_init="$(mktemp)"
    curl --proto '=https' --tlsv1.2 -sSf -o "${rustup_init}" https://sh.rustup.rs
    sh "${rustup_init}" -y --no-modify-path --profile minimal --default-toolchain stable
    rm -f "${rustup_init}"
  fi

  export PATH="${CARGO_HOME}/bin:${PATH}"
  # shellcheck source=/dev/null
  [[ -f "${CARGO_HOME}/env" ]] && source "${CARGO_HOME}/env"
  command -v cargo >/dev/null 2>&1 || die "cargo is not available."
}

ensure_target_toolchain() {
  log "Ensuring Rust target: ${TARGET_TRIPLE}"
  rustup target add "${TARGET_TRIPLE}"

  if ! command -v musl-gcc >/dev/null 2>&1 && [[ "${TARGET_TRIPLE}" == *musl ]]; then
    die "musl-gcc not found. Install musl toolchain or set SKIP_PACKAGE_INSTALL=0."
  fi
}

build_static_binary() {
  local root
  local output_path
  root="$(script_dir)"
  output_path="${root}/${OUT_NAME}"
  [[ -f "${root}/Cargo.toml" ]] || die "Cargo.toml not found in ${root}"

  log "Building static binary for ${TARGET_TRIPLE}..."
  (
    cd "${root}" && \
      CARGO_TARGET_DIR="${root}/target" \
      RUSTFLAGS="-C target-feature=+crt-static" \
      cargo build --release --target "${TARGET_TRIPLE}"
  )

  local built
  built="${root}/target/${TARGET_TRIPLE}/release/memforge"
  [[ -x "${built}" ]] || die "Build output not found: ${built}"
  cp -f "${built}" "${output_path}"
  chmod 0755 "${output_path}"
  log "Binary written to: ${output_path}"
}

maybe_build_memforge_kac() {
  if [[ "${INSTALL_MEMFORGE_KAC}" == "0" ]]; then
    log "Skipping memforge-kac build (INSTALL_MEMFORGE_KAC=0)."
    return 0
  fi
  local root
  root="$(script_dir)"
  local kdir="${root}/memforge-kac"
  [[ -f "${kdir}/Makefile" ]] || die "memforge-kac sources missing at ${kdir}."

  install_kernel_headers_for_kac

  local kr hdr
  kr="$(uname -r)"
  hdr="/lib/modules/${kr}/build"
  if [[ ! -d "${hdr}" ]] && [[ ! -d "/usr/src/linux-headers-${kr}" ]]; then
    die "Kernel build tree for ${kr} not found (expected ${hdr}). Install headers and re-run."
  fi

  log "Building memforge-kac kernel module..."
  (cd "${kdir}" && make -j"$(nproc 2>/dev/null || echo 1)") \
    || die "memforge-kac build failed."
  [[ -f "${kdir}/memforge_kac.ko" ]] || die "memforge_kac.ko not produced."
  log "memforge-kac ready: ${kdir}/memforge_kac.ko"
}

verify_static_binary() {
  local root
  local output_path
  root="$(script_dir)"
  output_path="${root}/${OUT_NAME}"

  if ! command -v file >/dev/null 2>&1; then
    warn "'file' command not found; skipping static check."
    return 0
  fi
  log "Binary info: $(file "${output_path}")"

  if command -v ldd >/dev/null 2>&1; then
    local ldd_out
    ldd_out="$(ldd "${output_path}" 2>&1 || true)"
    if [[ "${ldd_out}" == *"not a dynamic executable"* ]] || [[ "${ldd_out}" == *"statically linked"* ]]; then
      log "Static check passed (no runtime shared library dependency)."
    else
      warn "ldd output indicates dynamic linkage:"
      warn "${ldd_out}"
      die "Binary is not fully static."
    fi
  fi
}

main() {
  require_linux
  detect_os
  install_distro_packages
  ensure_rust_toolchain
  ensure_target_toolchain
  maybe_build_memforge_kac
  build_static_binary
  verify_static_binary
  log "Done. Standalone binary is ready at $(script_dir)/${OUT_NAME}"
}

main "$@"
