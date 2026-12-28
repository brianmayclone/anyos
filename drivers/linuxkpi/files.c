/* SPDX-License-Identifier: MIT
 * Programs use the drivers here: device files, descriptors for buffers and
 * fences, and memory mapped page by page. Numbers of requests and errors are
 * Linux' outside and FreeBSD's inside. */
#include "glue.h"
#include <sys/conf.h>
#include <sys/fcntl.h>
#include <sys/file.h>
#include <sys/filedesc.h>
#include <sys/poll.h>
#include <sys/rwlock.h>
#include <sys/selinfo.h>
#include <sys/sx.h>
#include <sys/unistd.h>
#include <sys/vnode.h>
#include <vm/vm.h>
#include <vm/vm_object.h>
#include <linux/cdev.h>
#include <linux/dma-buf.h>
#include <linux/file.h>
#include <linux/fs.h>
#include <linux/mm.h>
#include <linux/poll.h>
#undef file
#undef cdev
#ifndef DTYPE_DMABUF
#define DTYPE_DMABUF 100 /* as in dma-buf.c */
#endif
#undef fget
#undef poll_wait

static long linux_error(long result)
{
	static const unsigned char other[] = {
		[EDEADLK] = 35, [EAGAIN] = 11, [EINPROGRESS] = 115, [EALREADY] = 114,
		[ENOTSOCK] = 88, [EOPNOTSUPP] = 95, [ENOBUFS] = 105,
		[ETIMEDOUT] = 62, /* ETIME, what graphics drivers mean by it */
		[ELOOP] = 40, [ENAMETOOLONG] = 36, [EHOSTDOWN] = 112, [ENOTEMPTY] = 39,
		[EDQUOT] = 122, [ESTALE] = 116, [EREMOTE] = 66, [ENOSYS] = 38, [EFTYPE] = 22,
		[EOVERFLOW] = 75, [ECANCELED] = 125, [EILSEQ] = 84, [EBADMSG] = 74, [EPROTO] = 71,
	};
	if (result >= 0 || result < -4095)
		return result;
	if (-result >= ERESTARTSYS && -result <= ERESTART_RESTARTBLOCK)
		return -EINTR;
	if (-result < (long)nitems(other) && other[-result] != 0)
		return -(long)other[-result];
	return result;
}

/* ---- FreeBSD's descriptors ---- */

static const struct fileops unused_ops;
static const struct ak_file_ops program_ops;

/* Files of the drivers' nodes that programs have open */
static volatile int nodes_open, nodes_used;
bool programs_done(bool unused_too) { return (unused_too || nodes_used != 0) && nodes_open == 0; }

static struct file *new_file(void)
{
	struct file *fp = malloc(sizeof(*fp), M_TEMP, M_WAITOK | M_ZERO);
	fp->f_count = 1;
	fp->f_ops = &unused_ops;
	fp->f_flag = FREAD | FWRITE;
	fp->f_cred = curthread->td_ucred;
	return fp;
}
int _fdrop(struct file *fp, struct thread *td)
{
	int error = fp->f_ops == &unused_ops ? 0 : fo_close(fp, td);
	if (fp->f_vnode != NULL)
		__sync_fetch_and_sub(&nodes_open, 1);
	free(fp, M_TEMP);
	return error;
}
void finit(struct file *fp, u_int flags, short type, void *data, const struct fileops *ops)
{
	fp->f_data = data;
	fp->f_flag = flags;
	fp->f_type = type;
	atomic_store_rel_ptr((volatile uintptr_t *)&fp->f_ops, (uintptr_t)ops);
}
int finstall(struct thread *td, struct file *fp, int *fd, int flags, struct filecaps *caps)
{
	refcount_acquire(&fp->f_count);
	/* Flags of programs come through unchanged, 0x80000 is Linux' number. */
	int new = ak_fd_new(&program_ops, fp, (flags & (O_CLOEXEC | 0x80000)) != 0);
	if (new < 0)
		return EMFILE;
	*fd = new;
	return 0;
}
int falloc_caps(struct thread *td, struct file **result, int *fd, int flags, struct filecaps *caps)
{
	struct file *fp = new_file();
	int error = finstall(td, fp, fd, flags, caps);
	if (error != 0)
		fdrop(fp, td);
	else
		*result = fp;
	return error;
}
int _falloc_noinstall(struct thread *td, struct file **result, u_int n)
{
	*result = new_file();
	(*result)->f_count = n;
	return 0;
}
int fget_unlocked(struct thread *td, int fd, const cap_rights_t *rights, struct file **result)
{
	*result = ak_fd_file(&program_ops, fd);
	return *result != NULL ? 0 : EBADF;
}
int fget(struct thread *td, int fd, const cap_rights_t *rights, struct file **result)
{
	return fget_unlocked(td, fd, rights, result);
}
void fdclose(struct thread *td, struct file *fp, int fd) { ak_fd_close(fd); }

/* Device nodes stay, and the kernel polls instead of being woken. */
void vref(struct vnode *vp) {}
void vrele(struct vnode *vp) {}
void selrecord(struct thread *td, struct selinfo *info) {}
void selwakeup(struct selinfo *info) {}
void seldrain(struct selinfo *info) {}
void knlist_init(struct knlist *list, void *lock, void (*take)(void *), void (*give)(void *),
    void (*held)(void *, int)) {}
void knlist_add(struct knlist *list, struct knote *kn, int locked) {}
void knlist_remove(struct knlist *list, struct knote *kn, int locked) {}
void knote(struct knlist *list, long hint, int flags) {}
void funsetown(struct sigio **owner) {}

/* ---- calls of programs ---- */

static bool is_linux(const struct file *fp) { return fp->f_ops == &linuxfileops; }
static struct linux_file *linux_part(struct file *fp, int nonblock)
{
	struct linux_file *filp = fp->f_data;
	filp->f_flags = (fp->f_flag & ~O_NONBLOCK) | (nonblock ? O_NONBLOCK : 0);
	return filp;
}

static void do_hold(void *p) { refcount_acquire(&((struct file *)p)->f_count); }
static void do_close(void *p)
{
	struct thread *own = program_enter();
	fdrop((struct file *)p, curthread);
	program_leave(own);
}

/* FreeBSD's numbers have the two direction bits the other way round. */
static u_long request_number(uint32_t request)
{
	uint32_t direction = request >> 30;
	return (request & 0x3fffffff) | (direction & 1 ? IOC_IN : 0) | (direction & 2 ? IOC_OUT : 0) |
	    (direction == 0 ? IOC_VOID : 0);
}
/* Shared buffers are FreeBSD files, their requests work on a copy. */
static long copied_request(struct file *fp, u_long number, uint64_t argument)
{
	size_t bytes = IOCPARM_LEN(number);
	void *data = malloc(bytes + 1, M_TEMP, M_WAITOK | M_ZERO);
	int error = number & IOC_IN ? copyin((void *)argument, data, bytes) : 0;
	if (error == 0)
		error = fo_ioctl(fp, number, data, curthread->td_ucred, curthread);
	if (error == 0 && number & IOC_OUT)
		error = copyout(data, (void *)argument, bytes);
	free(data, M_TEMP);
	return -error;
}
static int64_t do_ioctl(void *p, uint32_t request, uint64_t argument, int nonblock)
{
	struct file *fp = p;
	long result = -ENOTTY;
	if (request & IOC_VOID) /* 8 KiB and more, no driver has such a request */
		return result;
	struct thread *own = program_enter();
	if (is_linux(fp)) {
		struct linux_file *filp = linux_part(fp, nonblock);
		/* As in Linux: without a translation only requests that need none. */
		if (ak_program_32bit() && filp->f_op->compat_ioctl != NULL)
			result = filp->f_op->compat_ioctl(filp, request_number(request), argument);
		else if (!ak_program_32bit() && filp->f_op->unlocked_ioctl != NULL)
			result = filp->f_op->unlocked_ioctl(filp, request_number(request), argument);
	} else if (fp->f_ops != &unused_ops)
		result = copied_request(fp, request_number(request), argument);
	program_leave(own);
	return linux_error(result);
}
static int64_t do_read(void *p, uint64_t user, size_t bytes, int nonblock)
{
	struct file *fp = p;
	long result = -EINVAL;
	struct thread *own = program_enter();
	if (is_linux(fp)) {
		struct linux_file *filp = linux_part(fp, nonblock);
		loff_t position = 0;
		if (filp->f_op->read != NULL)
			result = filp->f_op->read(filp, (char *)user, bytes, &position);
	}
	program_leave(own);
	return linux_error(result);
}
static int64_t do_seek(void *p, int64_t offset, int whence)
{
	struct file *fp = p;
	long result = -ESPIPE;
	struct thread *own = program_enter();
	if (is_linux(fp)) {
		struct linux_file *filp = linux_part(fp, 0);
		if (filp->f_op->llseek != NULL)
			result = filp->f_op->llseek(filp, offset, whence);
	} else if (fp->f_ops != &unused_ops) {
		int error = fo_seek(fp, offset, whence, curthread);
		result = error != 0 ? -error : curthread->td_retval[0];
	}
	program_leave(own);
	return linux_error(result);
}
/* POLLIN, POLLOUT, POLLERR and POLLHUP have the same values. */
static unsigned do_poll(void *p)
{
	struct file *fp = p;
	unsigned events = POLLIN | POLLOUT; /* shared buffers do not tell their fences yet */
	if (is_linux(fp)) {
		struct thread *own = program_enter();
		struct linux_file *filp = linux_part(fp, 1);
		if (filp->f_op->poll != NULL)
			events = filp->f_op->poll(filp, (poll_table *)1 /* no wait queue */);
		program_leave(own);
	}
	return events;
}

/* ---- mappings ---- */

struct map {
	struct vm_area_struct vma;
	struct vm_object object; /* only its lock is used */
	struct ak_area *area;
	struct file *buffer; /* a shared one, stays as long as the mapping */
	LIST_ENTRY(map) next;
};
static struct { struct map *lh_first; } maps; /* LIST_HEAD is Linux' here */
static struct sx maps_lock;
SX_SYSINIT(maps_lock, &maps_lock, "program mappings");

static void free_map(struct map *m)
{
	fput(m->vma.vm_file);
	mmput(m->vma.vm_mm);
	rw_destroy(&m->object.lock);
	if (m->buffer != NULL)
		fdrop(m->buffer, curthread);
	free(m, M_TEMP);
}
static int64_t do_mmap(void *p, struct ak_area *area, uint64_t offset, uint64_t bytes,
    unsigned access, void **context)
{
	struct file *fp = p;
	struct dma_buf *shared = fp->f_type == DTYPE_DMABUF ? fp->f_data : NULL;
	if (shared != NULL ? shared->ops->mmap == NULL : !is_linux(fp))
		return -ENODEV;
	/* The drivers map shared buffers from their start only. */
	if (shared != NULL && (offset != 0 || bytes > roundup2(shared->size, PAGE_SIZE)))
		return -EINVAL;
	struct thread *own = program_enter();
	struct linux_file *filp = shared != NULL ? linux_file_alloc() : linux_part(fp, 0);
	long result = -ENODEV;
	if (shared != NULL || filp->f_op->mmap != NULL) {
		struct map *m = malloc(sizeof(*m), M_TEMP, M_WAITOK | M_ZERO);
		struct vm_area_struct *vma = &m->vma;
		m->area = area;
		rw_init(&m->object.lock, "mapping");
		vma->vm_end = bytes;
		vma->vm_pgoff = offset / PAGE_SIZE;
		vma->vm_flags = (access & (VM_READ | VM_WRITE)) | VM_SHARED;
		vma->vm_page_prot = access & (VM_READ | VM_WRITE);
		if (shared != NULL) {
			refcount_acquire(&fp->f_count);
			m->buffer = fp;
			vma->vm_file = filp;
		} else
			vma->vm_file = get_file(filp);
		vma->vm_mm = get_task_mm(current);
		vma->vm_obj = &m->object;
		vma->vm_pfn_pcount = &vma->vm_pfn_count;
		result = shared != NULL ? shared->ops->mmap(shared, vma) : filp->f_op->mmap(filp, vma);
		bool pages = vma->vm_ops != NULL && vma->vm_ops->fault != NULL;
		if (result == 0 && !pages && vma->vm_len == 0) {
			if (vma->vm_ops != NULL && vma->vm_ops->close != NULL)
				vma->vm_ops->close(vma);
			result = -ENODEV;
		}
		if (result == 0) {
			sx_xlock(&maps_lock);
			LIST_INSERT_HEAD(&maps, m, next);
			sx_xunlock(&maps_lock);
			*context = m;
		} else
			free_map(m);
	}
	program_leave(own);
	return linux_error(result);
}
static void do_unmap(void *context)
{
	struct map *m = context;
	struct thread *own = program_enter();
	sx_xlock(&maps_lock);
	LIST_REMOVE(m, next);
	sx_xunlock(&maps_lock);
	if (m->vma.vm_ops != NULL && m->vma.vm_ops->close != NULL)
		m->vma.vm_ops->close(&m->vma);
	free_map(m);
	program_leave(own);
}

static int place_page(struct map *m, uint64_t offset, unsigned long pfn, pgprot_t prot)
{
	int mode = pgprot2cachemode(prot);
	int caching = mode == VM_MEMATTR_WRITE_BACK ? AK_CACHED :
	    mode == VM_MEMATTR_WRITE_COMBINING ? AK_COMBINED : AK_UNCACHED;
	return ak_area_page(m->area, offset, (uint64_t)pfn << PAGE_SHIFT, caching);
}
/* Addresses in a vm_area_struct count from the start of the mapping. */
vm_fault_t lkpi_vmf_insert_pfn_prot_locked(struct vm_area_struct *vma, unsigned long address,
    unsigned long pfn, pgprot_t prot)
{
	if (!place_page(container_of(vma, struct map, vma), address, pfn, prot))
		return VM_FAULT_SIGBUS;
	++*vma->vm_pfn_pcount;
	return VM_FAULT_NOPAGE;
}
static int do_fault(void *context, uint64_t offset)
{
	struct map *m = context;
	struct vm_area_struct *vma = &m->vma;
	if (vma->vm_ops == NULL || vma->vm_ops->fault == NULL)
		return offset < vma->vm_len &&
		    place_page(m, offset, vma->vm_pfn + (offset >> PAGE_SHIFT), vma->vm_page_prot) ? 0 : -EFAULT;
	struct thread *own = program_enter();
	uint64_t start = ak_time_ns();
	vm_fault_t result;
	int pages; /* threads that fault at once may reset it, then we ask again */
	for (;;) {
		struct vm_fault fault = {
			.virtual_address = (void *)offset, .vma = vma,
			.flags = vma->vm_flags & VM_WRITE ? FAULT_FLAG_WRITE : 0,
		};
		vma->vm_pfn_count = 0;
		result = vma->vm_ops->fault(&fault);
		pages = vma->vm_pfn_count;
		if (result != VM_FAULT_NOPAGE || pages != 0)
			break;
		/* The driver wants to be asked again. */
		if (ak_interrupted() == AK_KILLED || ak_time_ns() - start > 10000000000ull) {
			result = VM_FAULT_SIGBUS;
			break;
		}
		ak_sleep_us(1000);
	}
	program_leave(own);
	return result == VM_FAULT_NOPAGE ? 0 : -EFAULT;
}
/* The drivers name the object behind a mapping. Without a range they mean
 * everything, for example when the card is gone. */
void lkpi_unmap_mapping_range(void *object, loff_t const start, loff_t const bytes, int cow)
{
	struct map *m;
	sx_slock(&maps_lock);
	LIST_FOREACH(m, &maps, next) {
		if (m->vma.vm_private_data == object || (start == 0 && bytes == 0))
			ak_area_revoke(m->area);
	}
	sx_sunlock(&maps_lock);
}

static const struct ak_file_ops program_ops = {
	do_hold, do_close, do_ioctl, do_read, do_seek, do_poll, do_mmap, do_fault, do_unmap, NULL,
};

/* ---- device files ----
 * The drivers' nodes are numbers only. A name makes one visible. */

static int64_t do_open(void *context, int flags, void **result)
{
	struct vnode *vp = context;
	struct cdev *dev = vp->v_rdev;
	struct thread *own = program_enter();
	struct file *fp = new_file();
	fp->f_vnode = vp;
	int error = dev->si_devsw->d_fdopen(dev, fp->f_flag, curthread, fp);
	if (fp->f_ops == &unused_ops) {
		free(fp, M_TEMP);
		error = error != 0 ? error : ENXIO;
	} else {
		*result = fp;
		error = 0;
		__sync_fetch_and_add(&nodes_open, 1);
		nodes_used = 1;
	}
	program_leave(own);
	return linux_error(-error);
}
int make_dev_alias_p(int flags, struct cdev **out, struct cdev *of, const char *format, ...)
{
	char path[SPECNAMELEN + 6] = "/dev/";
	struct cdev *alias = malloc(sizeof(*alias), M_TEMP, M_WAITOK | M_ZERO);
	va_list list;
	va_start(list, format);
	vsnprintf(alias->si_name, sizeof(alias->si_name), format, list);
	va_end(list);
	strlcat(path, alias->si_name, sizeof(path));
	/* Open files keep the node, so it is never freed. */
	struct vnode *vp = malloc(sizeof(*vp), M_TEMP, M_WAITOK | M_ZERO);
	vp->v_rdev = of;
	/* Everybody may calculate, but only root changes the picture. */
	unsigned mode = strstr(path, "/renderD") != NULL ? 0666 : 0660;
	dev_t number = ((struct linux_cdev *)of->si_drv1)->dev;
	uintptr_t id = ak_device_new(path, major(number), minor(number), mode,
	    pci_function(of->si_drv2), do_open, vp, &program_ops);
	if (id == 0) {
		free(vp, M_TEMP);
		free(alias, M_TEMP);
		return ENOMEM;
	}
	alias->si_drv2 = (void *)id;
	*out = alias;
	return 0;
}
