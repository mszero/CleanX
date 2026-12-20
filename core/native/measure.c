#include "metadata.h"

// In split mode, return NUL-separated child names to the bounded Rayon
// scheduler. Otherwise consume the entire subtree on this worker.
static int measure(int fd, unsigned depth, uint64_t *total, char *names, size_t capacity) {
    size_t used = 0;
    unsigned folders = 0;
    if (!depth) return -1;
    CXBatch *batch = cx_alloc();
    if (!batch) return -1;
    int status;
    while ((status = cx_read(fd, batch, 0, 1, 0)) > 0) {
        *total += batch->bytes;
        for (unsigned i = 0; i < batch->count; ++i) {
            const CXEntry *dir = cx_entry(batch, i);
            if (names) {
                size_t len = (size_t)dir->length + 1;
                if (++folders > 256 || len > capacity - used) { status = -1; goto done; }
                memcpy(names + used, dir->name, len);
                used += len;
                continue;
            }
            int child = openat(fd, dir->name, O_DIRECTORY | O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
            if (child < 0) { status = -1; goto done; }
            struct stat st;
            int failed = fstat(child, &st) || st.st_ino != dir->inode ||
                         measure(child, depth - 1, total, NULL, 0);
            close(child);
            if (failed) { status = -1; goto done; }
        }
    }
done:
    free(batch);
    return status < 0 ? -1 : (int)used;
}

int cx_measure_tree(const char *path, uint64_t *total, char *names, size_t capacity) {
    int fd = open(path, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return -1;
    *total = 0;
    int status = measure(fd, 128, total, names, capacity);
    close(fd);
    return status;
}
