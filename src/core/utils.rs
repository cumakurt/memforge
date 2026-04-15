use nix::unistd::Uid;

/// Returns true if the effective UID is root (needed for raw memory and some `/proc` paths).
#[inline]
pub fn is_effective_root() -> bool {
    Uid::effective().is_root()
}
