/*
 * memforge_kac.c — Physical RAM acquisition (LKM), Linux 5.4+.
 *
 * SPDX-License-Identifier: GPL-2.0-only
 *
 * Authorized forensic use only. Sequential physical page read while the system
 * runs — not a hypervisor-frozen snapshot.
 *
 * Needs: CONFIG_CRYPTO_SHA256, optional CONFIG_LZ4_COMPRESS for chunk compression.
 */

#include <linux/module.h>
#include <linux/kernel.h>
#include <linux/init.h>
#include <linux/fs.h>
#include <linux/slab.h>
#include <linux/mm.h>
#include <linux/mmzone.h>
#include <linux/highmem.h>
#include <linux/mutex.h>
#include <linux/proc_fs.h>
#include <linux/sched.h>
#include <linux/version.h>
#include <linux/vmalloc.h>
#include <linux/workqueue.h>
#include <linux/uaccess.h>
#include <linux/nodemask.h>
#include <crypto/hash.h>

#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
#include <linux/lz4.h>
#endif

MODULE_LICENSE("GPL");
MODULE_AUTHOR("MemForge KAC");
MODULE_DESCRIPTION("Physical RAM acquisition (forensic) — chunked, SHA256, optional LZ4");
MODULE_VERSION("0.1.0");
MODULE_SOFTDEP("pre: crypto_api_sha256");

#define MF_SHA256_DSZ 32

/*
 * RAM vs MMIO: some trees expose pfn_is_map_memory() only to core mm code.
 * We rely on pfn_valid + skip PageReserved; forensically review gaps on exotic HW.
 */
static inline bool mf_pfn_ram(unsigned long pfn)
{
#if IS_ENABLED(CONFIG_ZONE_DEVICE)
	/* ZONE_DEVICE pages represent persistent memory, GPU memory, or MMIO;
	 * reading these during RAM acquisition can cause machine check exceptions
	 * or include non-volatile data that is not system RAM. */
	struct page *pg = pfn_to_page(pfn);
	if (page_zonenum(pg) == ZONE_DEVICE)
		return false;
#else
	(void)pfn;
#endif
	return true;
}

static unsigned long pfn_end_param;

static char out_path[256] = "/tmp/memforge_phys.raw";
static char hash_path[256] = "/tmp/memforge_phys.raw.sha256";
static unsigned int chunk_kb = 1024;
static bool dump_on_load;
static bool use_lz4 = true;
static bool skip_reserved = true;
static unsigned int progress_pages = 4096;
/*
 * Upper bound for PFN index scan (module param overrides). Default uses
 * exported totalram_pages — no reliance on unexported mm symbols.
 */
module_param_named(pfn_end, pfn_end_param, ulong, 0644);
MODULE_PARM_DESC(pfn_end, "Exclusive last PFN to probe (0 = heuristic from totalram_pages)");

module_param_string(out_path, out_path, sizeof(out_path), 0644);
MODULE_PARM_DESC(out_path, "Output file path (init mount namespace)");
module_param_string(hash_path, hash_path, sizeof(hash_path), 0644);
MODULE_PARM_DESC(hash_path, "SHA256 hex digest file");
module_param_named(chunk_kb, chunk_kb, uint, 0644);
MODULE_PARM_DESC(chunk_kb, "Accumulate KiB before write (1-4096)");
module_param_named(dump_on_load, dump_on_load, bool, 0444);
MODULE_PARM_DESC(dump_on_load, "Schedule dump 1s after load");
module_param_named(lz4, use_lz4, bool, 0644);
MODULE_PARM_DESC(lz4, "Compress chunks (need CONFIG_LZ4_COMPRESS)");
module_param_named(skip_reserved, skip_reserved, bool, 0644);
MODULE_PARM_DESC(skip_reserved, "Skip PageReserved PFNs");
module_param_named(progress_pages, progress_pages, uint, 0644);
MODULE_PARM_DESC(progress_pages, "printk every N read pages");

static unsigned long mf_pfn_scan_limit(void)
{
	unsigned long t;

	if (pfn_end_param)
		return pfn_end_param;

	t = totalram_pages();
	t *= 48;
	if (t < (1UL << 22))
		t = 1UL << 22;
	if (t > (1UL << 30))
		t = (1UL << 30);
	return t;
}

static DEFINE_MUTEX(dump_lock);
static atomic_t dump_busy;
static u64 g_pages_read;
static u64 g_bytes_written;

/* ---- Map one page (highmem via kmap / kmap_local) ---------------------- */

static int copy_page_to_buf(struct page *page, void *buf)
{
	void *vaddr;

	if (!PageHighMem(page)) {
		vaddr = page_address(page);
		if (!vaddr)
			return -EFAULT;
		memcpy(buf, vaddr, PAGE_SIZE);
		return 0;
	}
#if LINUX_VERSION_CODE >= KERNEL_VERSION(5, 11, 0)
	vaddr = kmap_local_page(page);
	if (!vaddr)
		return -EFAULT;
	memcpy(buf, vaddr, PAGE_SIZE);
	kunmap_local(vaddr);
#else
	vaddr = kmap(page);
	if (!vaddr)
		return -EFAULT;
	memcpy(buf, vaddr, PAGE_SIZE);
	kunmap(page);
#endif
	return 0;
}

/* ---- SHA256 streaming -------------------------------------------------- */

struct mf_sha {
	struct crypto_shash *tfm;
	struct shash_desc *desc;
};

static void mf_sha_free(struct mf_sha *s)
{
	if (!s->tfm)
		return;
	kfree_sensitive(s->desc);
	s->desc = NULL;
	crypto_free_shash(s->tfm);
	s->tfm = NULL;
}

static int mf_sha_open(struct mf_sha *s)
{
	size_t sz;

	memset(s, 0, sizeof(*s));
	s->tfm = crypto_alloc_shash("sha256", 0, 0);
	if (IS_ERR(s->tfm))
		return PTR_ERR(s->tfm);

	sz = sizeof(struct shash_desc) + crypto_shash_descsize(s->tfm);
	s->desc = kzalloc(sz, GFP_KERNEL);
	if (!s->desc) {
		crypto_free_shash(s->tfm);
		s->tfm = NULL;
		return -ENOMEM;
	}
	s->desc->tfm = s->tfm;

	return crypto_shash_init(s->desc);
}

static int mf_sha_update(struct mf_sha *s, const void *d, unsigned int len)
{
	return crypto_shash_update(s->desc, d, len);
}

static int mf_sha_final_hexfile(struct mf_sha *s)
{
	u8 dg[MF_SHA256_DSZ];
	char line[MF_SHA256_DSZ * 2 + 4];
	struct file *hf;
	loff_t hp = 0;
	int i, err;

	err = crypto_shash_final(s->desc, dg);
	if (err)
		return err;

	for (i = 0; i < MF_SHA256_DSZ; i++)
		scnprintf(line + i * 2, 3, "%02x", dg[i]);
	line[MF_SHA256_DSZ * 2] = '\n';
	line[MF_SHA256_DSZ * 2 + 1] = '\0';

	hf = filp_open(hash_path, O_WRONLY | O_CREAT | O_TRUNC, 0600);
	if (IS_ERR(hf))
		return PTR_ERR(hf);
	if (kernel_write(hf, line, strlen(line), &hp) < 0) {
		filp_close(hf, NULL);
		return -EIO;
	}
	filp_close(hf, NULL);
	return 0;
}

/* ---- Output file + LZ4 chunk framing ---------------------------------- */

struct mf_out {
	struct file *f;
	loff_t pos;
	u8 *buf;
	size_t buf_len;
	size_t filled;
#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
	u8 *lzbuf;
	size_t lzcap;
	void *lz_wrk;
#endif
};

static void mf_out_free(struct mf_out *o)
{
#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
	kfree(o->lzbuf);
	kfree(o->lz_wrk);
	o->lzbuf = NULL;
	o->lz_wrk = NULL;
#endif
	kvfree(o->buf);
	o->buf = NULL;
	if (o->f) {
		filp_close(o->f, NULL);
		o->f = NULL;
	}
}

static int mf_out_open(struct mf_out *o, size_t chunk_bytes)
{
	const u8 hdr_raw[] = { 'M', 'F', 'K', '1', 0, 0, 0, 1 };
#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
	const u8 hdr_lz[] = { 'M', 'F', 'K', '2', 0, 0, 0, 1 };
#endif

	memset(o, 0, sizeof(*o));
	o->buf = kvmalloc(chunk_bytes, GFP_KERNEL);
	if (!o->buf)
		return -ENOMEM;
	o->buf_len = chunk_bytes;

#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
	if (use_lz4) {
		o->lzcap = LZ4_compressBound(chunk_bytes);
		o->lzbuf = kmalloc(o->lzcap, GFP_KERNEL);
		o->lz_wrk = kmalloc(LZ4_MEM_COMPRESS, GFP_KERNEL);
		if (!o->lzbuf || !o->lz_wrk) {
			mf_out_free(o);
			return -ENOMEM;
		}
	}
#endif

	o->f = filp_open(out_path, O_WRONLY | O_CREAT | O_TRUNC | O_LARGEFILE, 0600);
	if (IS_ERR(o->f)) {
		int e = PTR_ERR(o->f);

		pr_err("memforge_kac: open %s err %d\n", out_path, e);
		o->f = NULL;
		mf_out_free(o);
		return e;
	}
	o->pos = 0;

	{
		ssize_t wr;
#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
		if (use_lz4)
			wr = kernel_write(o->f, hdr_lz, sizeof(hdr_lz), &o->pos);
		else
#endif
			wr = kernel_write(o->f, hdr_raw, sizeof(hdr_raw), &o->pos);
		if (wr < 0) {
			mf_out_free(o);
			return (int)wr;
		}
	}

	return 0;
}

static int mf_flush(struct mf_out *o, struct mf_sha *sha, bool want_lz4)
{
	size_t raw = o->filled;
	int err;

	if (!raw)
		return 0;
	err = mf_sha_update(sha, o->buf, raw);
	if (err)
		return err;

#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
	if (want_lz4 && o->lzbuf) {
		int comp = LZ4_compress_default(o->buf, o->lzbuf, (int)raw, (int)o->lzcap,
						o->lz_wrk);

		if (comp <= 0)
			return -EIO;
		{
			__le32 rl = cpu_to_le32(raw);
			__le32 cl = cpu_to_le32(comp);
			ssize_t w1, w2, w3;

			w1 = kernel_write(o->f, &rl, sizeof(rl), &o->pos);
			if (w1 < 0)
				return (int)w1;
			w2 = kernel_write(o->f, &cl, sizeof(cl), &o->pos);
			if (w2 < 0)
				return (int)w2;
			w3 = kernel_write(o->f, o->lzbuf, comp, &o->pos);
			if (w3 < 0)
				return (int)w3;
		}
		g_bytes_written += 8u + (u64)comp;
	} else
#endif
	{
		ssize_t wr = kernel_write(o->f, o->buf, raw, &o->pos);
		if (wr < 0)
			return (int)wr;
		g_bytes_written += raw;
	}
	o->filled = 0;
	return 0;
}

/* ---- Main walk --------------------------------------------------------- */

static int run_physical_dump(void)
{
	struct mf_sha sha;
	struct mf_out out;
	unsigned long pfn;
	unsigned long pfn_max;
	size_t chunk_bytes;
	u32 chunk_pages;
	u64 pages_done = 0;
	int err;
	int last_nid = NUMA_NO_NODE;
#if IS_ENABLED(CONFIG_LZ4_COMPRESS)
	bool do_lz4 = use_lz4;
#else
	bool do_lz4 = false;
#endif

	g_pages_read = 0;
	g_bytes_written = 0;

	if (chunk_kb < 1 || chunk_kb > 4096)
		return -EINVAL;
	chunk_pages = (chunk_kb * 1024u) / PAGE_SIZE;
	if (chunk_pages == 0)
		chunk_pages = 1;
	chunk_bytes = (size_t)chunk_pages * PAGE_SIZE;

	err = mf_sha_open(&sha);
	if (err)
		return err;

	err = mf_out_open(&out, chunk_bytes);
	if (err)
		goto sha_free;

	pfn_max = mf_pfn_scan_limit();

	pr_info("memforge_kac: start -> %s pfn<0x%lx chunk_bytes=%zu lz4=%d\n",
		out_path, pfn_max, chunk_bytes, do_lz4 ? 1 : 0);

	for (pfn = 0; pfn < pfn_max; pfn++) {
		struct page *pg;
		int pe;

		if (!pfn_valid(pfn))
			continue;
		if (!mf_pfn_ram(pfn))
			continue;

		pg = pfn_to_page(pfn);
		if (skip_reserved && PageReserved(pg))
			continue;

		if (out.filled + PAGE_SIZE > out.buf_len) {
			err = mf_flush(&out, &sha, do_lz4);
			if (err)
				goto out_cl;
		}

		pe = copy_page_to_buf(pg, out.buf + out.filled);
		if (pe) {
			pr_debug("memforge_kac: skip pfn=%lx (%d)\n", pfn, pe);
			continue;
		}

		out.filled += PAGE_SIZE;
		g_pages_read++;
		pages_done++;

		if ((pages_done % progress_pages) == 0) {
			int nid = pfn_to_nid(pfn);

			if (nid != last_nid) {
				last_nid = nid;
				pr_info("memforge_kac: NUMA node %d pfn=0x%lx pages=%llu\n",
					nid, pfn, g_pages_read);
			} else {
				pr_info("memforge_kac: pfn=0x%lx pages=%llu\n", pfn,
					g_pages_read);
			}
		}
		cond_resched();
	}

	err = mf_flush(&out, &sha, do_lz4);
	if (err)
		goto out_cl;

	err = mf_sha_final_hexfile(&sha);
	if (err)
		pr_warn("memforge_kac: hash file err %d\n", err);

	pr_info("memforge_kac: done pages=%llu bytes~%llu\n", g_pages_read, g_bytes_written);

out_cl:
	mf_out_free(&out);
sha_free:
	mf_sha_free(&sha);
	return err;
}

/* ---- /proc/memforge_kac/control ---------------------------------------- */

static ssize_t ctl_write(struct file *filp, const char __user *ubuf, size_t len, loff_t *off)
{
	char buf[16];
	int err;

	(void)filp;
	(void)off;

	if (!len)
		return 0;
	if (len >= sizeof(buf))
		return -EINVAL;
	if (copy_from_user(buf, ubuf, len))
		return -EFAULT;
	buf[len] = '\0';

	if (strncmp(buf, "start", 5) != 0)
		return -EINVAL;
	if (atomic_xchg(&dump_busy, 1))
		return -EBUSY;

	mutex_lock(&dump_lock);
	err = run_physical_dump();
	mutex_unlock(&dump_lock);
	atomic_set(&dump_busy, 0);

	return err < 0 ? err : (ssize_t)len;
}

#if LINUX_VERSION_CODE >= KERNEL_VERSION(5, 6, 0)
static const struct proc_ops ctl_po = {
	.proc_write = ctl_write,
};
#else
static const struct file_operations ctl_fo = {
	.owner = THIS_MODULE,
	.write = ctl_write,
};
#endif

static struct proc_dir_entry *proc_de;

static int mf_proc_init(void)
{
	proc_de = proc_mkdir("memforge_kac", NULL);
	if (!proc_de)
		return -ENOMEM;
#if LINUX_VERSION_CODE >= KERNEL_VERSION(5, 6, 0)
	if (!proc_create("control", 0200, proc_de, &ctl_po))
#else
	if (!proc_create("control", 0200, proc_de, &ctl_fo))
#endif
	{
		remove_proc_entry("memforge_kac", NULL);
		return -ENOMEM;
	}
	return 0;
}

static void mf_proc_exit(void)
{
	remove_proc_entry("control", proc_de);
	remove_proc_entry("memforge_kac", NULL);
}

/* ---- module init / delayed dump --------------------------------------- */

static struct workqueue_struct *mf_wq;

static void mf_run_delayed(struct work_struct *ws);

static DECLARE_DELAYED_WORK(mf_delayed_dump, mf_run_delayed);

static void mf_run_delayed(struct work_struct *ws)
{
	int err;

	(void)ws;
	mutex_lock(&dump_lock);
	err = run_physical_dump();
	mutex_unlock(&dump_lock);
	if (err)
		pr_err("memforge_kac: auto dump failed %d\n", err);
}

static int __init mf_init(void)
{
	atomic_set(&dump_busy, 0);
	mutex_init(&dump_lock);

	if (mf_proc_init()) {
		pr_err("memforge_kac: proc failed\n");
		return -ENOMEM;
	}

	mf_wq = alloc_workqueue("mf_kac", WQ_MEM_RECLAIM, 1);
	if (!mf_wq) {
		mf_proc_exit();
		return -ENOMEM;
	}

	if (dump_on_load) {
		pr_warn("memforge_kac: dump_on_load scheduling in 1s\n");
		queue_delayed_work(mf_wq, &mf_delayed_dump, HZ);
	}

	pr_info("memforge_kac: loaded out=%s (echo start > /proc/memforge_kac/control)\n",
		out_path);
	return 0;
}

static void __exit mf_exit(void)
{
	cancel_delayed_work_sync(&mf_delayed_dump);
	destroy_workqueue(mf_wq);
	mf_proc_exit();
	pr_info("memforge_kac: unloaded\n");
}

module_init(mf_init);
module_exit(mf_exit);
