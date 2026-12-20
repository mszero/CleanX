#ifndef CLEANX_METADATA_H
#define CLEANX_METADATA_H

#include <sys/attr.h>
#include <sys/vnode.h>
#include <sys/stat.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>

// getattrlistbulk returns four-byte packed fields, in attribute order.
// Keep the variable-length buffer private to this parser. A rejected batch
// means the caller must discard the partial walk and retry conventionally.
typedef struct __attribute__((packed, aligned(4))) {
    uint32_t length;
    attribute_set_t returned;
    uint32_t error;
    attrreference_t name;
    dev_t device;
    fsobj_type_t type;
    uint32_t flags;
    uint64_t inode;
    off_t size;
    off_t allocated;
} CXRecord;

typedef struct {
    const char *name;
    uint64_t inode;
    uint64_t bytes;
    uint32_t length;
    int directory;
} CXEntry;

typedef struct {
    uint64_t bytes;
    uint32_t files;
    uint32_t hidden;
    uint32_t count;
    CXEntry entries[256];
    uint64_t storage[2048];
} CXBatch;

static inline CXBatch *cx_alloc(void) { return malloc(sizeof(CXBatch)); }
static inline const CXEntry *cx_entry(const CXBatch *batch, uint32_t index) {
    return &batch->entries[index];
}

// Pack short ASCII extensions so the browser does not need to allocate
// a String for every file. Fall back to Swift for Unicode and long suffixes.
static inline uint64_t cx_extension(const CXEntry *item) {
    const unsigned char *name = (const unsigned char *)item->name;
    uint64_t key = 0;
    for (size_t i = item->length; i > 0; --i) {
        unsigned char c = name[i - 1];
        if (c == '.') {
            // Non-ASCII basenames still require Swift UTF-8 validation.
            for (size_t j = 0; j + 1 < i; ++j)
                if (name[j] >= 128) return UINT64_MAX;
            return i == 1 ? 0 : key;
        }
        if (c >= 128 || item->length - i >= 8) return UINT64_MAX;
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        key = (key << 8) | c;
    }
    return 0;
}

// Positive for another batch, zero at EOF, negative to request a fallback.
// Rust sizes zero-block files by logical length. Storage UI uses blocks only.
static inline int cx_read(int fd, CXBatch *batch, int include_files, int logical_fallback, dev_t device) {
    struct attrlist keys = {
        .bitmapcount = ATTR_BIT_MAP_COUNT,
        .commonattr = ATTR_CMN_RETURNED_ATTRS | ATTR_CMN_ERROR | ATTR_CMN_NAME |
                      ATTR_CMN_DEVID | ATTR_CMN_OBJTYPE | ATTR_CMN_FLAGS | ATTR_CMN_FILEID,
        .fileattr = ATTR_FILE_TOTALSIZE | ATTR_FILE_ALLOCSIZE
    };
    int n = getattrlistbulk(fd, &keys, batch->storage, sizeof(batch->storage), FSOPT_PACK_INVAL_ATTRS);
    if (n <= 0) return n;
    if (n > 256) return -1;
    batch->bytes = batch->files = batch->hidden = batch->count = 0;
    const char *cursor = (const char *)batch->storage;
    size_t left = sizeof(batch->storage);
    for (int i = 0; i < n; ++i) {
        // Directories omit file-only fields, even in packed mode.
        const size_t common = offsetof(CXRecord, size);
        if (left < common) return -1;
        const CXRecord *r = (const CXRecord *)cursor;
        if (r->length < common || r->length > left || (r->length & 3) ||
            r->error != 0 || (r->returned.commonattr & keys.commonattr) != keys.commonattr)
            return -1;
        cursor += r->length;
        left -= r->length;
        if (r->type != VREG && r->type != VDIR) continue;
        if (device && r->device != device) continue;
        const size_t fixed = r->type == VREG ? sizeof(*r) : common;
        if (r->name.attr_dataoffset < 0) return -1;
        size_t offset = offsetof(CXRecord, name) + (size_t)r->name.attr_dataoffset;
        size_t len = r->name.attr_length;
        if (offset < fixed || offset > r->length || len < 2 || len > r->length - offset)
            return -1;
        const char *name = (const char *)r + offset;
        if (name[len-1] || memchr(name, 0, len-1) || memchr(name, '/', len-1) ||
            !strcmp(name, ".") || !strcmp(name, "..")) return -1;
        uint64_t bytes = 0;
        if (r->type == VREG) {
            if ((r->returned.fileattr & keys.fileattr) != keys.fileattr ||
                r->allocated < 0 || r->size < 0 || (r->allocated % 512)) return -1;
            bytes = r->allocated;
            if (r->flags & UF_COMPRESSED) {
                struct stat st;
                if (fstatat(fd, name, &st, AT_SYMLINK_NOFOLLOW) ||
                    !S_ISREG(st.st_mode) || st.st_ino != r->inode || st.st_blocks < 0) return -1;
                bytes = (uint64_t)st.st_blocks * 512;
            }
            if (!bytes && logical_fallback) bytes = r->size;
            batch->bytes += bytes;
            batch->files++;
            batch->hidden += name[0] == '.';
            if (!include_files) continue;
        }
        batch->entries[batch->count++] = (CXEntry){name, r->inode, bytes, len-1, r->type == VDIR};
    }
    return n;
}
#endif
