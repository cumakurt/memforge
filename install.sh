#!/usr/bin/env bash
# MemForge installer: installs the release binary under /usr/local and optional profile.d env.
# Requires: Linux, root or sudo, and a supported package manager (apt, dnf, yum, pacman, zypper).
#
# By default this script **must** build the bundled memforge-kac kernel module (memforge_kac.ko).
# Full physical RAM acquisition on typical kernels depends on that module. Set INSTALL_MEMFORGE_KAC=0
# only to skip KAC module build (no guaranteed KAC artifact for physical dumps).

set -euo pipefail

MEMFORGE_VERSION="0.1.0"
PREFIX="${PREFIX:-/usr/local}"
PROFILE_D="/etc/profile.d/memforge.sh"
RUSTUP_HOME_INSTALL="${RUSTUP_HOME:-/usr/local/lib/memforge/rustup}"
CARGO_HOME_INSTALL="${CARGO_HOME:-/usr/local/lib/memforge/cargo}"

log() { printf '[memforge install] %s\n' "$*"; }
warn() { printf '[memforge install] warning: %s\n' "$*" >&2; }
die() { printf '[memforge install] error: %s\n' "$*" >&2; exit 1; }

repo_refreshed=0

need_build_deps_install() {
  # Fast-path check: if these core build tools already exist, skip distro package install.
  # (Header/devel packages for KAC are handled separately in install_kernel_headers_for_kac.)
  local missing=0
  for cmd in curl git cmake pkg-config gcc make; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
      missing=1
      break
    fi
  done
  [[ "${missing}" -eq 1 ]]
}

require_linux() {
  case "$(uname -s)" in
    Linux) ;;
    *) die "MemForge only supports Linux hosts." ;;
  esac
}

require_root_or_sudo() {
  if [[ "${EUID:-}" -eq 0 ]]; then
    return 0
  fi
  if command -v sudo >/dev/null 2>&1; then
    log "Re-running with sudo (root privileges required)."
    exec sudo --preserve-env=PREFIX,MEMFORGE_CONFIG_DIR,RUSTUP_HOME,CARGO_HOME,INSTALL_MEMFORGE_KAC bash "$0" "$@"
  fi
  die "Run this script as root or ensure 'sudo' is available."
}

detect_os() {
  if [[ -r /etc/os-release ]]; then
    # shellcheck source=/dev/null
    . /etc/os-release
    DISTRO_ID="${ID:-}"
    DISTRO_LIKE="${ID_LIKE:-}"
    log "Detected OS: ${PRETTY_NAME:-unknown} (ID=${DISTRO_ID})"
  else
    DISTRO_ID="unknown"
    DISTRO_LIKE=""
    warn "/etc/os-release not found; skipping package installation."
  fi
}

install_packages_apt() {
  if ! need_build_deps_install; then
    log "Core build tools already present; skipping base distro package install."
    return 0
  fi
  export DEBIAN_FRONTEND=noninteractive
  if [[ "${repo_refreshed}" -eq 0 ]]; then
    log "Missing packages detected; refreshing apt repositories..."
    apt-get update -y
    repo_refreshed=1
  fi
  apt-get install -y \
    ca-certificates \
    curl \
    build-essential \
    pkg-config \
    libssl-dev \
    cmake \
    git
}

install_packages_dnf() {
  if ! need_build_deps_install; then
    log "Core build tools already present; skipping base distro package install."
    return 0
  fi
  if [[ "${repo_refreshed}" -eq 0 ]]; then
    log "Missing packages detected; refreshing dnf metadata..."
    dnf makecache -y
    repo_refreshed=1
  fi
  dnf install -y \
    ca-certificates \
    curl \
    gcc \
    gcc-c++ \
    make \
    cmake \
    openssl-devel \
    pkgconf-pkg-config \
    git
}

install_packages_yum() {
  if ! need_build_deps_install; then
    log "Core build tools already present; skipping base distro package install."
    return 0
  fi
  if [[ "${repo_refreshed}" -eq 0 ]]; then
    log "Missing packages detected; refreshing yum metadata..."
    yum makecache -y
    repo_refreshed=1
  fi
  yum install -y \
    ca-certificates \
    curl \
    gcc \
    gcc-c++ \
    make \
    cmake \
    openssl-devel \
    pkgconfig \
    git
}

install_packages_pacman() {
  if ! need_build_deps_install; then
    log "Core build tools already present; skipping base distro package install."
    return 0
  fi
  if [[ "${repo_refreshed}" -eq 0 ]]; then
    log "Missing packages detected; refreshing pacman databases..."
    pacman -Sy --noconfirm
    repo_refreshed=1
  fi
  pacman -S --needed --noconfirm \
    base-devel \
    cmake \
    pkgconf \
    openssl \
    curl \
    git
}

install_packages_zypper() {
  if ! need_build_deps_install; then
    log "Core build tools already present; skipping base distro package install."
    return 0
  fi
  if [[ "${repo_refreshed}" -eq 0 ]]; then
    log "Missing packages detected; refreshing zypper repositories..."
    zypper --non-interactive refresh
    repo_refreshed=1
  fi
  zypper --non-interactive install -y \
    ca-certificates \
    curl \
    gcc \
    gcc-c++ \
    cmake \
    libopenssl-devel \
    pkg-config \
    git
}

install_packages_apk() {
  if ! need_build_deps_install; then
    log "Core build tools already present; skipping base distro package install."
    return 0
  fi
  if [[ "${repo_refreshed}" -eq 0 ]]; then
    log "Missing packages detected; refreshing apk indexes..."
    apk update
    repo_refreshed=1
  fi
  apk add --no-cache \
    build-base \
    cmake \
    pkgconf \
    openssl-dev \
    curl \
    ca-certificates \
    git
}

install_distro_packages() {
  case "${DISTRO_ID}" in
    debian|ubuntu|kali|linuxmint|pop|elementary|raspbian)
      install_packages_apt
      ;;
    fedora)
      install_packages_dnf
      ;;
    rhel|centos|rocky|almalinux)
      if command -v dnf >/dev/null 2>&1; then
        install_packages_dnf
      else
        install_packages_yum
      fi
      ;;
    arch|manjaro|endeavouros)
      install_packages_pacman
      ;;
    opensuse*|sles|opensuse-leap|opensuse-tumbleweed)
      install_packages_zypper
      ;;
    alpine)
      install_packages_apk
      ;;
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
      warn "Unknown distribution ID '${DISTRO_ID}'; install build deps manually: gcc, make, cmake, openssl dev, pkg-config, curl, git."
      ;;
  esac
}

ensure_rust_toolchain() {
  export RUSTUP_HOME="${RUSTUP_HOME_INSTALL}"
  export CARGO_HOME="${CARGO_HOME_INSTALL}"
  export PATH="${CARGO_HOME}/bin:${PATH}"

  if command -v cargo >/dev/null 2>&1 && cargo --version >/dev/null 2>&1; then
    log "Using existing cargo: $(command -v cargo)"
    return 0
  fi

  log "Installing Rust toolchain via rustup (minimal profile) under ${RUSTUP_HOME}."
  install -d -m 0755 "$(dirname "${RUSTUP_HOME}")" "${RUSTUP_HOME}" "${CARGO_HOME}"

  local rustup_init
  rustup_init="$(mktemp)"
  curl --proto '=https' --tlsv1.2 -sSf -o "${rustup_init}" https://sh.rustup.rs
  sh "${rustup_init}" -y --no-modify-path --profile minimal --default-toolchain stable
  rm -f "${rustup_init}"

  export PATH="${CARGO_HOME}/bin:${PATH}"
  # shellcheck source=/dev/null
  [[ -f "${CARGO_HOME}/env" ]] && source "${CARGO_HOME}/env"
  command -v cargo >/dev/null 2>&1 || die "cargo not available after rustup install."
}

# Install kernel headers / devel packages for the running kernel (required for memforge-kac build).
install_kernel_headers_for_kac() {
  local kr
  kr="$(uname -r)"
  case "${DISTRO_ID}" in
    debian|ubuntu|kali|linuxmint|pop|elementary|raspbian)
      export DEBIAN_FRONTEND=noninteractive
      log "Installing kernel headers for ${kr} (linux-headers-${kr})..."
      apt-get install -y "linux-headers-${kr}" \
        || die "Failed to install linux-headers-${kr}. Full physical RAM via memforge-kac requires matching headers."
      ;;
    fedora)
      log "Installing kernel-devel for out-of-tree module build..."
      dnf install -y kernel-devel kernel-headers \
        || die "kernel-devel/kernel-headers install failed; memforge-kac cannot be built."
      ;;
    rhel|centos|rocky|almalinux)
      log "Installing kernel-devel for out-of-tree module build..."
      if command -v dnf >/dev/null 2>&1; then
        dnf install -y kernel-devel kernel-headers \
          || die "kernel-devel install failed; memforge-kac cannot be built."
      else
        yum install -y kernel-devel kernel-headers \
          || die "kernel-devel install failed; memforge-kac cannot be built."
      fi
      ;;
    arch|manjaro|endeavouros)
      log "Installing linux-headers (Arch)..."
      pacman -Sy --needed --noconfirm linux-headers \
        || die "linux-headers install failed; memforge-kac cannot be built."
      ;;
    opensuse*|sles|opensuse-leap|opensuse-tumbleweed)
      log "Installing kernel-devel (openSUSE)..."
      zypper --non-interactive install -y kernel-default-devel kernel-devel \
        || zypper --non-interactive install -y kernel-devel \
        || die "kernel-devel install failed; memforge-kac cannot be built."
      ;;
    alpine)
      log "Installing linux-headers (Alpine)..."
      apk add --no-cache linux-headers \
        || die "linux-headers install failed; memforge-kac cannot be built."
      ;;
    *)
      if [[ "${DISTRO_LIKE}" == *debian* ]] || [[ "${DISTRO_LIKE}" == *ubuntu* ]]; then
        export DEBIAN_FRONTEND=noninteractive
        log "Installing kernel headers for ${kr} (Debian-like)..."
        apt-get install -y "linux-headers-${kr}" \
          || die "linux-headers-${kr} install failed."
        return 0
      fi
      if [[ "${DISTRO_LIKE}" == *rhel* ]] || [[ "${DISTRO_LIKE}" == *fedora* ]]; then
        if command -v dnf >/dev/null 2>&1; then
          dnf install -y kernel-devel kernel-headers || die "kernel-devel install failed."
        else
          yum install -y kernel-devel kernel-headers || die "kernel-devel install failed."
        fi
        return 0
      fi
      if [[ "${DISTRO_LIKE}" == *arch* ]]; then
        pacman -Sy --needed --noconfirm linux-headers || die "linux-headers install failed."
        return 0
      fi
      die "Unknown distribution '${DISTRO_ID}': install kernel headers for '${kr}' (e.g. linux-headers matching the running kernel), then re-run, or use INSTALL_MEMFORGE_KAC=0 to skip the module (no KAC physical dump path)."
      ;;
  esac
}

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

build_and_install_binary() {
  local root
  root="$(script_dir)"
  [[ -f "${root}/Cargo.toml" ]] || die "Cargo.toml not found in ${root}"

  log "Building release binary..."
  (cd "${root}" && cargo build --release)

  local bin
  bin="${root}/target/release/memforge"
  [[ -x "${bin}" ]] || die "Build failed: ${bin} missing."

  install -d -m 0755 "${PREFIX}/bin"
  install -m 0755 "${bin}" "${PREFIX}/bin/memforge"
  log "Installed ${PREFIX}/bin/memforge (${MEMFORGE_VERSION})"
}

maybe_build_memforge_kac() {
  # Default: memforge-kac **must** build successfully (required for full physical RAM via KAC). Skip only with INSTALL_MEMFORGE_KAC=0.
  if [[ "${INSTALL_MEMFORGE_KAC:-1}" == "0" ]]; then
    log "Skipping memforge-kac (INSTALL_MEMFORGE_KAC=0). Install will not verify the KAC module; physical RAM via memforge-kac is unavailable until you build it manually."
    return 0
  fi
  local root
  root="$(script_dir)"
  local kdir="${root}/memforge-kac"
  [[ -f "${kdir}/Makefile" ]] || die "memforge-kac sources missing at ${kdir}; clone the full repository."

  log "Building required memforge-kac kernel module (physical RAM acquisition)..."
  install_kernel_headers_for_kac

  local hdr kr
  kr="$(uname -r)"
  hdr="/lib/modules/${kr}/build"
  if [[ ! -d "${hdr}" ]] && [[ ! -d "/usr/src/linux-headers-${kr}" ]]; then
    die "Kernel build tree for ${kr} not found (expected ${hdr}). Install headers for this kernel and re-run."
  fi

  log "Compiling memforge-kac in ${kdir}..."
  (cd "${kdir}" && make -j"$(nproc 2>/dev/null || echo 1)") \
    || die "memforge-kac build failed. Fix errors above; full physical dump via KAC requires a successful build."

  [[ -f "${kdir}/memforge_kac.ko" ]] || die "memforge_kac.ko not produced in ${kdir} after build."

  install -d -m 0755 "${PREFIX}/lib/memforge"
  install -m 0644 "${kdir}/memforge_kac.ko" "${PREFIX}/lib/memforge/memforge_kac.ko"
  log "memforge-kac OK: ${PREFIX}/lib/memforge/memforge_kac.ko (memforge can insmod when authorized)."
}

write_profile_snippet() {
  install -d -m 0755 "$(dirname "${PROFILE_D}")"
  {
    echo "# MemForge ${MEMFORGE_VERSION} — https://github.com/cumakurt/memforge"
    echo "export MEMFORGE_PREFIX=\"${PREFIX}\""
    echo 'if [[ -d "${MEMFORGE_PREFIX}/bin" ]] && [[ ":${PATH}:" != *":${MEMFORGE_PREFIX}/bin:"* ]]; then'
    echo '  export PATH="${MEMFORGE_PREFIX}/bin:${PATH}"'
    echo 'fi'
    echo 'export MEMFORGE_CONFIG_DIR="${MEMFORGE_CONFIG_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/memforge}"'
    echo '# Optional:'
    echo '# export RUST_LOG=memforge=info'
    echo '# export MEMFORGE_AUTOLOAD_KAC=0   # disable automatic insmod of memforge_kac on physical dump'
  } >"${PROFILE_D}"
  chmod 0644 "${PROFILE_D}"
  log "Wrote environment snippet: ${PROFILE_D}"
}

main() {
  require_linux
  require_root_or_sudo "$@"
  detect_os
  install_distro_packages
  ensure_rust_toolchain
  build_and_install_binary
  maybe_build_memforge_kac
  write_profile_snippet

  log "Done."
  log "Run: memforge --help"
  log "Open a new shell or run: source ${PROFILE_D}"
}

main "$@"
