# MemForge KAC — kernel acquisition component

GPL-2.0-only out-of-tree LKM for **authorized** physical RAM acquisition on Linux 5.x+.

## Components

| Piece | Role |
|--------|------|
| `memforge_kac.c` | LKM: walks PFNs, maps pages (linear / `kmap_local_page` / `kmap` for HIGHMEM), writes chunked output, streaming SHA256 over uncompressed payload, optional LZ4-framed chunks (`MFK2` magic) |
| `mf_dump_cli.c` | User helper: `trigger` writes to `/proc/memforge_kac/control`; `stream` sends a file over TCP (buffered I/O) |
| `Makefile` | `make` builds `memforge_kac.ko`; `make user` builds `mf_dump_cli` |

### Design notes

- **Snapshot**: Sequential physical read while the OS runs — **not** a hardware-frozen image. Pair with external orchestration if you need stronger consistency guarantees.
- **NUMA**: Progress logs include `pfn_to_nid()` changes across nodes.
- **Strict devmem**: This path does **not** use `/dev/mem`; it maps RAM pages from inside the kernel.
- **Stability**: One dump at a time (`/proc` + mutex), `cond_resched()` in the walk, optional skip of `PageReserved` PFNs.
- **Network**: Kernel does not open sockets; use `mf_dump_cli stream host port` after the artifact exists, or pipe the output file.
- **Compression / hash**: SHA256 is over the **same byte sequence** as would be written uncompressed (plaintext before LZ4). The on-disk file may be `MFK2` framed if `lz4=1` and `CONFIG_LZ4_COMPRESS=y`.

## Build

```bash
# Debian/Ubuntu: install headers matching **running** kernel
sudo apt install linux-headers-$(uname -r) build-essential

cd memforge-kac
make -j$(nproc)
make user
```

## Load / unload

**Dependencies:** On kernels with `CONFIG_LZ4_COMPRESS=m`, the built `memforge_kac.ko` links **`lz4_compress`**. Run **`modprobe lz4_compress`** (and usually **`modprobe sha256_generic`** for the Crypto API) **before** `insmod`, or use MemForge’s automatic load which runs these for you.

```bash
sudo modprobe -q lz4_compress
sudo modprobe -q sha256_generic

sudo insmod ./memforge_kac.ko \
  out_path=/tmp/memforge_phys.raw \
  hash_path=/tmp/memforge_phys.raw.sha256 \
  dump_on_load=0 \
  lz4=1 \
  chunk_kb=1024 \
  skip_reserved=1

# Optional: auto-dump 1 second after load (use only on lab systems)
# sudo insmod ./memforge_kac.ko dump_on_load=1

# Trigger dump manually
echo start | sudo tee /proc/memforge_kac/control

### MemForge CLI (`memforge dump`)

If `out_path` matches your `--output` absolute path, you can use the user-space tool instead of `tee`:

```bash
sudo memforge dump --type physical -o /same/as/out_path.raw --physical-backend kac
```

(`--physical-backend auto`, the default, picks this path when the module is loaded and paths match.)

# Watch progress
sudo dmesg -w

# Unload when finished
sudo rmmod memforge_kac
```

### User-space trigger + TCP stream (example)

```bash
sudo ./mf_dump_cli trigger
# After dump completes:
./mf_dump_cli stream 192.0.2.10 4444 /tmp/memforge_phys.raw
```

Verify hash:

```bash
sha256sum /tmp/memforge_phys.raw
cmp <(sha256sum /tmp/memforge_phys.raw | awk '{print $1}') <(head -c64 /tmp/memforge_phys.raw.sha256 | tr -d '\n'); echo $?
```

(Adjust if you strip newline from hash file.)

## Kernel config dependencies

- `CONFIG_CRYPTO_SHA256` and Crypto API (module loads `crypto/sha256`).
- Optional: `CONFIG_LZ4_COMPRESS` for LZ4 chunk compression.

## Format

- **MFK1** (`lz4=0`): 8-byte header `MFK1` + version, then raw concatenated page data in PFN order (variable real size; padding only at chunk boundaries inside buffer — effectively raw stream of copied pages).
- **MFK2** (`lz4=1`): header `MFK2`, then repeated `[le32 raw_len][le32 comp_len][compressed]`.

## Legal

Use only where you have explicit authorization. This tool can expose secrets and PII.
