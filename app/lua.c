// Lua 5.4 as luacast links it in. Each extension has a state of its own that only its own thread
// calls, which is why the call in progress can live in a thread-local. Nothing here calls Rust.

#include <CoreFoundation/CoreFoundation.h>
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <libproc.h>
#include <limits.h>
#include <math.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <spawn.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/attr.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#include "lauxlib.h"
#include "lua.h"
#include "lualib.h"

extern char **environ;

enum { LC_OK, LC_ERROR, LC_CANCELLED, LC_TIMED_OUT };

static _Thread_local struct {
    const uint64_t *current; // the launcher's newest search
    uint64_t seq;            // the search this call answers, or 0 when no search makes it stale
    uint64_t deadline;       // on the clock of now(), in nanoseconds
    int stop;                // LC_CANCELLED or LC_TIMED_OUT, once the call has to end
} call;

// The clock of Rust's Instant: time the Mac is asleep does not count against a call.
static uint64_t now(void) {
    return clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
}

static int stop_reason(void) {
    if (!call.stop) {
        if (call.seq && __atomic_load_n(call.current, __ATOMIC_ACQUIRE) != call.seq) {
            call.stop = LC_CANCELLED;
        } else if (now() > call.deadline) {
            call.stop = LC_TIMED_OUT;
        }
    }
    return call.stop;
}

// Lua code cannot be interrupted from outside its thread, so it asks every HOOK_EVERY instructions.
// 20,000 instructions is under 0.1 ms on Apple silicon, avoiding per-microsecond clock syscalls.
#define HOOK_EVERY 20000

static void hook(lua_State *L, lua_Debug *ar);

static int stop_error(lua_State *L) {
    // From here on every instruction asks, so code that catches the error in a pcall is stopped
    // at its next instruction.
    lua_sethook(L, hook, LUA_MASKCOUNT, 1);
    return luaL_error(L, call.stop == LC_CANCELLED ? "cancelled" : "timed out");
}

static void hook(lua_State *L, lua_Debug *ar) {
    (void)ar;
    if (stop_reason()) stop_error(L);
}

// How long a sleep or a running program goes without asking whether its call has to end.
#define POLL_MS 10

// False when the search it slept in went stale, which leaves the code told so HOOK_EVERY
// instructions to wrap up; an error when the call ran out of time.
static int sys_sleep(lua_State *L) {
    lua_Number ms = luaL_checknumber(L, 1);
    int told = call.stop;
    // No call lasts a day, and a larger or a NaN count of nanoseconds does not fit the clock.
    uint64_t until = now() + (uint64_t)((ms < 86400e3 ? ms : 86400e3) * 1e6);
    for (uint64_t at; (at = now()) < until;) {
        if (stop_reason() == LC_TIMED_OUT) return stop_error(L);
        if (stop_reason()) break;
        uint64_t left = until - at;
        struct timespec slice = { 0, (long)(left < POLL_MS * 1000000 ? left : POLL_MS * 1000000) };
        nanosleep(&slice, NULL);
    }
    if (call.stop && !told) lua_sethook(L, hook, LUA_MASKCOUNT, HOOK_EVERY);
    lua_pushboolean(L, !call.stop);
    return 1;
}

// Decodes one UTF-8 codepoint starting at s[*pos], advancing *pos. Invalid bytes decode as 0xFFFD.
static uint32_t utf8_next(const unsigned char *s, size_t len, size_t *pos) {
    size_t i = *pos;
    unsigned char c = s[i++];
    if (c < 0x80) {
        *pos = i;
        return c;
    }
    uint32_t cp;
    size_t extra;
    if ((c & 0xE0) == 0xC0) {
        cp = c & 0x1F;
        extra = 1;
    } else if ((c & 0xF0) == 0xE0) {
        cp = c & 0x0F;
        extra = 2;
    } else if ((c & 0xF8) == 0xF0) {
        cp = c & 0x07;
        extra = 3;
    } else {
        *pos = i;
        return 0xFFFD;
    }
    if (i + extra > len) {
        *pos = i;
        return 0xFFFD;
    }
    for (size_t k = 0; k < extra; k++) {
        unsigned char b = s[i + k];
        if ((b & 0xC0) != 0x80) {
            *pos = i;
            return 0xFFFD;
        }
        cp = (cp << 6) | (b & 0x3F);
    }
    *pos = i + extra;
    return cp;
}

static size_t utf8_encode(uint32_t cp, char *out) {
    if (cp < 0x80) {
        out[0] = (char)cp;
        return 1;
    } else if (cp < 0x800) {
        out[0] = (char)(0xC0 | (cp >> 6));
        out[1] = (char)(0x80 | (cp & 0x3F));
        return 2;
    } else if (cp < 0x10000) {
        out[0] = (char)(0xE0 | (cp >> 12));
        out[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        out[2] = (char)(0x80 | (cp & 0x3F));
        return 3;
    } else {
        out[0] = (char)(0xF0 | (cp >> 18));
        out[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
        out[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
        out[3] = (char)(0x80 | (cp & 0x3F));
        return 4;
    }
}

// Composes Hangul NFD jamo (U+1100..U+11FF, UTF-8 lead byte 0xE1) into NFC syllables.
// Output is never longer than input; returns output length.
static size_t hangul_nfc(const char *src, size_t len, char *dst) {
    if (!memchr(src, 0xE1, len)) {
        memcpy(dst, src, len);
        return len;
    }
    const unsigned char *s = (const unsigned char *)src;
    size_t pos = 0, out = 0;
    uint32_t prev = 0;
    size_t prev_off = 0;
    int has_prev = 0;
    while (pos < len) {
        size_t start = pos;
        uint32_t cp = utf8_next(s, len, &pos);
        if (has_prev && prev >= 0x1100 && prev <= 0x1112 && cp >= 0x1161 && cp <= 0x1175) {
            prev = 0xAC00 + (prev - 0x1100) * 588 + (cp - 0x1161) * 28;
            out = prev_off + utf8_encode(prev, dst + prev_off);
        } else if (has_prev && prev >= 0xAC00 && prev <= 0xD7A3 && (prev - 0xAC00) % 28 == 0
                   && cp >= 0x11A8 && cp <= 0x11C2) {
            prev = prev + (cp - 0x11A7);
            out = prev_off + utf8_encode(prev, dst + prev_off);
        } else {
            size_t blen = pos - start;
            prev_off = out;
            prev = cp;
            has_prev = (cp != 0xFFFD);
            memcpy(dst + out, src + start, blen);
            out += blen;
        }
    }
    return out;
}

struct dir_entry {
    char *name;
    size_t len;
    double modified;
};

static int cmp_entry_name(const void *a, const void *b) {
    const struct dir_entry *ea = a, *eb = b;
    size_t min_len = ea->len < eb->len ? ea->len : eb->len;
    int c = memcmp(ea->name, eb->name, min_len);
    if (c != 0) return c;
    return (ea->len > eb->len) - (ea->len < eb->len);
}

static int cmp_entry_newest(const void *a, const void *b) {
    const struct dir_entry *ea = a, *eb = b;
    if (ea->modified != eb->modified) return ea->modified > eb->modified ? -1 : 1;
    return cmp_entry_name(a, b);
}

static int sys_fs_list(lua_State *L) {
    const char *path = luaL_checkstring(L, 1);
    int newest = lua_toboolean(L, 2);
    DIR *dir = opendir(path);
    if (!dir) {
        lua_newtable(L);
        return 1;
    }
    int dfd = dirfd(dir);
    size_t count = 0, cap = 64;
    struct dir_entry *items = malloc(cap * sizeof(*items));
    if (!items) {
        closedir(dir);
        return luaL_error(L, "out of memory");
    }
    for (struct dirent *ent; (ent = readdir(dir)) != NULL;) {
        const char *dname = ent->d_name;
        if (dname[0] == '.' && (dname[1] == '\0' || (dname[1] == '.' && dname[2] == '\0'))) continue;
        if (count == cap) {
            size_t next = cap * 2;
            struct dir_entry *grown = realloc(items, next * sizeof(*items));
            if (!grown) {
                for (size_t i = 0; i < count; i++) free(items[i].name);
                free(items);
                closedir(dir);
                return luaL_error(L, "out of memory");
            }
            items = grown;
            cap = next;
        }
        size_t nlen = strlen(dname);
        char *buf = malloc(nlen + 1);
        if (!buf) {
            for (size_t i = 0; i < count; i++) free(items[i].name);
            free(items);
            closedir(dir);
            return luaL_error(L, "out of memory");
        }
        size_t clen = hangul_nfc(dname, nlen, buf);
        buf[clen] = '\0';
        double modified = -INFINITY;
        if (newest) {
            struct stat st;
            if (fstatat(dfd, dname, &st, 0) == 0) {
                modified = (double)st.st_mtimespec.tv_sec + (double)st.st_mtimespec.tv_nsec / 1e9;
            }
        }
        items[count++] = (struct dir_entry){ .name = buf, .len = clen, .modified = modified };
    }
    closedir(dir);
    if (count > 1) {
        qsort(items, count, sizeof(*items), newest ? cmp_entry_newest : cmp_entry_name);
    }
    lua_createtable(L, count < INT_MAX ? (int)count : INT_MAX, 0);
    for (size_t i = 0; i < count; i++) {
        lua_pushlstring(L, items[i].name, items[i].len);
        lua_rawseti(L, -2, (lua_Integer)(i + 1));
        free(items[i].name);
    }
    free(items);
    return 1;
}

static int sys_fs_mkdir(lua_State *L) {
    size_t len;
    const char *path = luaL_checklstring(L, 1, &len);
    if (len == 0 || len >= PATH_MAX) return luaL_error(L, "fs.mkdir: invalid path");
    char buf[PATH_MAX];
    memcpy(buf, path, len + 1);
    for (char *p = buf + 1; *p; p++) {
        if (*p == '/') {
            *p = '\0';
            if (mkdir(buf, 0755) != 0 && errno != EEXIST) {
                return luaL_error(L, "fs.mkdir: %s", strerror(errno));
            }
            *p = '/';
        }
    }
    if (mkdir(buf, 0755) != 0 && errno != EEXIST) {
        return luaL_error(L, "fs.mkdir: %s", strerror(errno));
    }
    lua_pushboolean(L, 1);
    return 1;
}

// Whoever opens the path finds the old file or the new one, whole, also when luacast is killed here.
static int sys_fs_write(lua_State *L) {
    size_t len;
    const char *path = luaL_checkstring(L, 1), *text = luaL_checklstring(L, 2, &len);
    const char *staged = lua_pushfstring(L, "%s.tmp", path);
    // One left by a killed write may be readable by other accounts, which O_CREAT would not change.
    unlink(staged);
    int fd = open(staged, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600);
    ssize_t n = fd < 0 ? -1 : 0;
    for (size_t at = 0; n >= 0 && at < len; at += (size_t)n) n = write(fd, text + at, len - at);
    // Without fsync the rename can reach the disk before the text does.
    int failed = n < 0 || fsync(fd) != 0 || rename(staged, path) != 0 ? errno : 0;
    if (fd >= 0) close(fd);
    if (failed) {
        unlink(staged);
        return luaL_error(L, "fs.write: %s: %s", path, strerror(failed));
    }
    return 0;
}

static int sys_fs_mtime(lua_State *L) {
    const char *path = luaL_checkstring(L, 1);
    struct stat st;
    if (stat(path, &st) != 0) {
        lua_pushnil(L);
        lua_pushinteger(L, errno);
        return 2;
    }
    lua_pushnumber(L, (double)st.st_mtimespec.tv_sec + (double)st.st_mtimespec.tv_nsec / 1e9);
    lua_pushinteger(L, (lua_Integer)st.st_size);
    return 2;
}

static int sys_fs_stat(lua_State *L) {
    const char *path = luaL_checkstring(L, 1);
    // Single getattrlist resolves the canonical path and both timestamps in one syscall.
    // Field order must follow macOS attribute bit order: MODTIME < FULLPATH < ADDEDTIME.
    struct attrlist attr;
    memset(&attr, 0, sizeof(attr));
    attr.bitmapcount = ATTR_BIT_MAP_COUNT;
    attr.commonattr = ATTR_CMN_MODTIME | ATTR_CMN_FULLPATH | ATTR_CMN_ADDEDTIME;
    struct __attribute__((packed, aligned(4))) {
        u_int32_t length;
        struct timespec modified;
        attrreference_t fullpath;
        struct timespec added;
        char buf[PATH_MAX];
    } reply;
    if (getattrlist(path, &attr, &reply, sizeof(reply), 0) == 0 && reply.length >= offsetof(typeof(reply), buf)
        && reply.fullpath.attr_length > 0) {
        const char *base = (const char *)&reply.fullpath;
        const char *end = (const char *)&reply + (reply.length < sizeof(reply) ? reply.length : sizeof(reply));
        if (reply.fullpath.attr_dataoffset >= 0 && base + reply.fullpath.attr_dataoffset <= end
            && (size_t)(end - (base + reply.fullpath.attr_dataoffset)) >= reply.fullpath.attr_length) {
            const char *fp = base + reply.fullpath.attr_dataoffset;
            size_t fp_len = reply.fullpath.attr_length;
            if (fp[fp_len - 1] == '\0') fp_len--;
            lua_pushlstring(L, fp, fp_len);
            lua_pushnumber(L, (double)reply.modified.tv_sec + (double)reply.modified.tv_nsec / 1e9);
            lua_pushnumber(L, (double)reply.added.tv_sec + (double)reply.added.tv_nsec / 1e9);
            return 3;
        }
    }
    char real[PATH_MAX];
    if (!realpath(path, real)) return 0;
    attr.commonattr = ATTR_CMN_MODTIME | ATTR_CMN_ADDEDTIME;
    struct __attribute__((packed, aligned(4))) {
        u_int32_t length;
        struct timespec modified;
        struct timespec added;
    } fb;
    memset(&fb, 0, sizeof(fb));
    if (getattrlist(path, &attr, &fb, sizeof(fb), 0) != 0 || fb.length != sizeof(fb)) {
        return 0;
    }
    lua_pushstring(L, real);
    lua_pushnumber(L, (double)fb.modified.tv_sec + (double)fb.modified.tv_nsec / 1e9);
    lua_pushnumber(L, (double)fb.added.tv_sec + (double)fb.added.tv_nsec / 1e9);
    return 3;
}

static inline unsigned char ascii_lower(unsigned char c) {
    return (c >= 'A' && c <= 'Z') ? (unsigned char)(c + 32) : c;
}

static inline int is_alnum_cp(uint32_t cp) {
    return (cp >= 0x30 && cp <= 0x39)
        || (cp >= 0x41 && cp <= 0x5A)
        || (cp >= 0x61 && cp <= 0x7A)
        || (cp >= 0x80 && !(cp >= 0x2000 && cp <= 0x206F) && cp != 0x00A0);
}

static inline int is_ascii_str(const char *s, size_t len) {
    for (size_t i = 0; i < len; i++) {
        if ((unsigned char)s[i] >= 0x80) return 0;
    }
    return 1;
}

static int one_typo_prefix(const char *q, size_t n, const char *t, size_t tlen);

// Fast pure-ASCII path for score_spelling.
static int score_spelling_ascii(const char *needle, size_t nlen, const char *spelling, size_t slen, int loose) {
    char stack_low[256], stack_init[256];
    char *low = slen <= sizeof(stack_low) ? stack_low : malloc(slen);
    if (!low) return 0;
    for (size_t i = 0; i < slen; i++) low[i] = (char)ascii_lower((unsigned char)spelling[i]);

    int score = 0;
    if (slen == nlen && memcmp(low, needle, nlen) == 0) {
        score = 100;
        goto done;
    }
    if (slen >= nlen && memcmp(low, needle, nlen) == 0) {
        score = 80;
        goto done;
    }
    char *init = slen <= sizeof(stack_init) ? stack_init : malloc(slen);
    if (!init) goto done;
    size_t init_len = 0;
    int typo = 0;
    unsigned char prev = ' ';
    for (size_t i = 0; i < slen; i++) {
        unsigned char c = (unsigned char)spelling[i];
        int prev_alnum = (prev >= '0' && prev <= '9') || (prev >= 'A' && prev <= 'Z') || (prev >= 'a' && prev <= 'z');
        int prev_lower = (prev >= 'a' && prev <= 'z');
        int curr_upper = (c >= 'A' && c <= 'Z');
        if ((!prev_alnum && prev != '\'') || (prev_lower && curr_upper)) {
            if (i + nlen <= slen && memcmp(low + i, needle, nlen) == 0) {
                score = 60;
                if (init != stack_init) free(init);
                goto done;
            }
            if (loose && !typo) typo = one_typo_prefix(needle, nlen, low + i, slen - i);
            if ((c >= '0' && c <= '9') || curr_upper || (c >= 'a' && c <= 'z')) {
                init[init_len++] = low[i];
            }
        }
        prev = c;
    }
    if (init_len >= nlen && memcmp(init, needle, nlen) == 0) {
        score = 50;
        if (init != stack_init) free(init);
        goto done;
    }
    if (init != stack_init) free(init);
    if (nlen <= slen && memmem(low, slen, needle, nlen) != NULL) {
        score = 40;
        goto done;
    }
    if (typo) {
        score = 30;
        goto done;
    }
    if (loose && nlen <= slen) {
        size_t k = 0;
        for (size_t i = 0; i < slen; i++) {
            if (low[i] == needle[k]) {
                if (++k == nlen) {
                    score = 20;
                    break;
                }
            }
        }
    }
done:
    if (low != stack_low) free(low);
    return score;
}

static int score_spelling_utf8(const char *needle, size_t nlen, const uint32_t *wanted, size_t wlen,
                               const char *spelling, size_t slen, int loose) {
    char stack_low[256], stack_init[256];
    char *low = slen <= sizeof(stack_low) ? stack_low : malloc(slen);
    if (!low) return 0;
    for (size_t i = 0; i < slen; i++) low[i] = (char)ascii_lower((unsigned char)spelling[i]);

    int score = 0;
    if (slen == nlen && memcmp(low, needle, nlen) == 0) {
        score = 100;
        goto done;
    }
    if (slen >= nlen && memcmp(low, needle, nlen) == 0) {
        score = 80;
        goto done;
    }
    char *init = slen <= sizeof(stack_init) ? stack_init : malloc(slen);
    if (!init) goto done;
    size_t init_len = 0, pos = 0;
    int typo_ok = loose && is_ascii_str(needle, nlen), typo = 0;
    uint32_t prev = 0x20;
    const unsigned char *sp = (const unsigned char *)spelling;
    while (pos < slen) {
        size_t start = pos;
        uint32_t cp = utf8_next(sp, slen, &pos);
        int prev_lower = (prev >= 0x61 && prev <= 0x7A);
        int curr_upper = (cp >= 0x41 && cp <= 0x5A);
        if ((!is_alnum_cp(prev) && prev != 0x27 && prev != 0x2019) || (prev_lower && curr_upper)) {
            if (start + nlen <= slen && memcmp(low + start, needle, nlen) == 0) {
                score = 60;
                if (init != stack_init) free(init);
                goto done;
            }
            if (typo_ok && !typo) typo = one_typo_prefix(needle, nlen, low + start, slen - start);
            if (is_alnum_cp(cp)) {
                size_t clen = pos - start;
                memcpy(init + init_len, low + start, clen);
                init_len += clen;
            }
        }
        prev = cp;
    }
    if (init_len >= nlen && memcmp(init, needle, nlen) == 0) {
        score = 50;
        if (init != stack_init) free(init);
        goto done;
    }
    if (init != stack_init) free(init);
    if (nlen <= slen && memmem(low, slen, needle, nlen) != NULL) {
        score = 40;
        goto done;
    }
    if (typo) {
        score = 30;
        goto done;
    }
    if (loose && wlen > 0) {
        size_t k = 0, lpos = 0;
        const unsigned char *lp = (const unsigned char *)low;
        while (lpos < slen) {
            uint32_t cp = utf8_next(lp, slen, &lpos);
            if (cp == wanted[k]) {
                if (++k == wlen) {
                    score = 20;
                    break;
                }
            }
        }
    }
done:
    if (low != stack_low) free(low);
    return score;
}

// Whether `q` is one typo away from the start of `t`: a dropped, an extra or a wrong letter, or two
// neighbours swapped. Only for a query of 5 letters or more whose first letter is right: at 4, `term`
// would match Teams and `calc` Calendar.
static int one_typo_prefix(const char *q, size_t n, const char *t, size_t tlen) {
    if (n < 5 || q[0] != t[0]) return 0;
    size_t p = 1;
    while (p < n && p < tlen && q[p] == t[p]) p++;
    if (p == n) return 0;
    if (p == tlen) return p + 1 == n;
    return (n <= tlen && memcmp(q + p + 1, t + p + 1, n - p - 1) == 0)
        || (n <= tlen + 1 && memcmp(q + p + 1, t + p, n - p - 1) == 0)
        || (n < tlen && memcmp(q + p, t + p + 1, n - p) == 0)
        || (p + 1 < n && n <= tlen && q[p] == t[p + 1] && q[p + 1] == t[p]
            && memcmp(q + p + 2, t + p + 2, n - p - 2) == 0);
}

static inline int is_c_space(unsigned char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static int phrase_word_match(const char *phrase, size_t plen, const char *needle, size_t nlen) {
    if (nlen == 0) return 1;
    if (nlen > plen) return 0;
    size_t i = 0;
    while (i < plen) {
        while (i < plen && is_c_space((unsigned char)phrase[i])) i++;
        if (i + nlen > plen) break;
        size_t k = 0;
        while (k < nlen && ascii_lower((unsigned char)phrase[i + k]) == (unsigned char)needle[k]) k++;
        if (k == nlen) return 1;
        while (i < plen && !is_c_space((unsigned char)phrase[i])) i++;
    }
    return 0;
}

static const char *const HANGUL_INITIALS[19] = {
    "\xE3\x84\xB1", "\xE3\x84\xB2", "\xE3\x84\xB4", "\xE3\x84\xB7", "\xE3\x84\xB8",
    "\xE3\x84\xB9", "\xE3\x85\x81", "\xE3\x85\x82", "\xE3\x85\x83", "\xE3\x85\x85",
    "\xE3\x85\x86", "\xE3\x85\x87", "\xE3\x85\x88", "\xE3\x85\x89", "\xE3\x85\x8A",
    "\xE3\x85\x8B", "\xE3\x85\x8C", "\xE3\x85\x8D", "\xE3\x85\x8E",
};

// The vowel the 2-set IME shows one keystroke earlier, by vowel index: ㅘㅙㅚ grow from ㅗ, ㅝㅞㅟ from ㅜ, ㅢ from ㅡ.
static const unsigned char HANGUL_VOWEL_BASE[21] = {
    0, 1, 2, 3, 4, 5, 6, 7, 8, 8, 8, 8, 12, 13, 13, 13, 13, 17, 18, 18, 20,
};

// By final index: {the final left behind, the initial index of the consonant that leaves} once the next
// vowel is typed and the 2-set IME moves the final's last consonant to the next syllable.
static const unsigned char HANGUL_FINAL_SPLIT[28][2] = {
    {0, 0}, {0, 0}, {0, 1}, {1, 9}, {0, 2}, {4, 12}, {4, 18}, {0, 3}, {0, 5}, {8, 0},
    {8, 6}, {8, 7}, {8, 9}, {8, 16}, {8, 17}, {8, 18}, {0, 6}, {0, 7}, {17, 9}, {0, 9},
    {0, 10}, {0, 11}, {0, 12}, {0, 14}, {0, 15}, {0, 16}, {0, 17}, {0, 18},
};

// Scores a query whose last syllable the 2-set IME is still composing, one tier below the same
// match typed in full. The text before the last syllable matches literally.
static int score_half_typed(const char *needle, size_t nlen, const char *name, size_t len) {
    if (nlen < 3) return 0;
    size_t plen = nlen - 3, qpos = plen;
    uint32_t last = utf8_next((const unsigned char *)needle, nlen, &qpos);
    int L = -1, V = -1, T = 0;
    if (last >= 0xAC00 && last <= 0xD7A3) {
        L = (int)((last - 0xAC00) / 588);
        V = (int)((last - 0xAC00) / 28 % 21);
        T = (int)((last - 0xAC00) % 28);
    } else if (last >= 0x3131 && last <= 0x314E && plen > 0) {
        for (int k = 0; k < 19; k++) {
            if (memcmp(needle + plen, HANGUL_INITIALS[k], 3) == 0) L = k;
        }
    }
    if (L < 0) return 0;

    const unsigned char *s = (const unsigned char *)name;
    int best = 0;
    uint32_t prev = 0x20;
    size_t pos = 0;
    while (pos < len && best < 80) {
        size_t start = pos;
        uint32_t cp = utf8_next(s, len, &pos);
        int at_word = (!is_alnum_cp(prev) && prev != 0x27 && prev != 0x2019)
                   || (prev >= 0x61 && prev <= 0x7A && cp >= 0x41 && cp <= 0x5A);
        prev = cp;
        if (start + plen + 3 > len) break;
        size_t k = 0;
        while (k < plen && ascii_lower(s[start + k]) == (unsigned char)needle[k]) k++;
        if (k < plen) continue;
        size_t end = start + plen;
        uint32_t got = utf8_next(s, len, &end);
        if (got < 0xAC00 || got > 0xD7A3 || (int)((got - 0xAC00) / 588) != L) continue;
        int gV = (int)((got - 0xAC00) / 28 % 21), gT = (int)((got - 0xAC00) % 28);
        if (V >= 0 && T == 0) {
            if (gV != V && HANGUL_VOWEL_BASE[gV] != V) continue;
        } else if (V >= 0) {
            if (gV != V) continue;
            if (HANGUL_FINAL_SPLIT[gT][0] != T) {
                if (gT != HANGUL_FINAL_SPLIT[T][0] || end >= len) continue;
                uint32_t next = utf8_next(s, len, &end);
                if (next < 0xAC00 || next > 0xD7A3 || (next - 0xAC00) / 588 != HANGUL_FINAL_SPLIT[T][1]) continue;
            }
        }
        int score = start == 0 ? (end == len ? 80 : 60) : at_word ? 55 : 20;
        if (score > best) best = score;
    }
    return best;
}

// Whether every space-separated word of `needle`, two or more, starts a word of `name` in order, with
// other words allowed between: `vol up` in Turn Volume Up. Each query word takes the earliest word start
// after the previous one.
static int words_in_order(const char *needle, size_t nlen, const char *name, size_t len) {
    const unsigned char *s = (const unsigned char *)name;
    size_t q = 0, pos = 0, from = 0;
    int words = 0;
    uint32_t prev = 0x20;
    while (q < nlen) {
        while (q < nlen && needle[q] == ' ') q++;
        if (q == nlen) break;
        const char *end = memchr(needle + q, ' ', nlen - q);
        size_t wlen = end ? (size_t)(end - needle) - q : nlen - q;
        int found = 0;
        while (pos < len && !found) {
            size_t start = pos;
            uint32_t cp = utf8_next(s, len, &pos);
            int at_word = (!is_alnum_cp(prev) && prev != 0x27 && prev != 0x2019)
                       || (prev >= 0x61 && prev <= 0x7A && cp >= 0x41 && cp <= 0x5A);
            prev = cp;
            if (!at_word || start < from || start + wlen > len) continue;
            size_t k = 0;
            while (k < wlen && ascii_lower(s[start + k]) == (unsigned char)needle[q + k]) k++;
            if (k == wlen) {
                found = 1;
                from = start + wlen;
            }
        }
        if (!found) return 0;
        words++;
        q += wlen;
    }
    return words >= 2;
}

static int score_query(lua_State *L, const char *q, size_t qlen, int q_ascii, const char *name, size_t namelen,
                       int name_ascii, int has_phrases, int loose);
static size_t qwerty_to_hangul(const char *q, size_t qlen, char *out);
static size_t hangul_to_qwerty(const char *q, size_t qlen, char *out);

// The last query converted to the other layout. Per thread, because each extension runs its own Lua state
// on its own thread; a qlen of 0 never hits, since only queries of 2 to 40 bytes are converted.
static _Thread_local struct {
    size_t qlen, olen;
    char q[40], other[120];
} layout_cache;

static int sys_match(lua_State *L) {
    size_t qlen, namelen;
    const char *q = luaL_checklstring(L, 1, &qlen);
    const char *name = luaL_checklstring(L, 2, &namelen);
    int has_phrases = lua_istable(L, 3);
    int loose = lua_isboolean(L, 4) && lua_toboolean(L, 4);
    int q_ascii = is_ascii_str(q, qlen);
    int name_ascii = is_ascii_str(name, namelen);

    int best = score_query(L, q, qlen, q_ascii, name, namelen, name_ascii, has_phrases, loose);
    // A query typed in the wrong layout, 2-set Korean for QWERTY or back, scores 39 down to 34, under a
    // substring as typed and above a typo: every 2- or 3-key query is also a syllable or 초성 in the other.
    // 40 bytes: qwerty_to_hangul writes at most 3 bytes a key, and hangul_to_qwerty, through its 40-byte
    // nfc buffer, at most 5 keys a 3-byte syllable, so the converted query fits layout_cache.other and
    // score_query's 128-byte stack buffers.
    if (best < 40 && qlen >= 2 && qlen <= 40 && !(q_ascii && name_ascii)) {
        // A Hangul query converts to keys, holding an ASCII letter, and an ASCII one to jamo, led by byte E1, E3
        // or EA to ED. score_query compares bytes, so without phrases a name holding neither cannot match.
        int reachable = has_phrases;
        for (size_t i = 0; i < namelen && !reachable; i++) {
            unsigned char b = (unsigned char)name[i];
            reachable = q_ascii ? b == 0xE1 || b == 0xE3 || (b >= 0xEA && b <= 0xED)
                                : ascii_lower(b) >= 'a' && ascii_lower(b) <= 'z';
        }
        if (reachable) {
            if (layout_cache.qlen != qlen || memcmp(layout_cache.q, q, qlen) != 0) {
                layout_cache.olen = q_ascii ? qwerty_to_hangul(q, qlen, layout_cache.other)
                                            : hangul_to_qwerty(q, qlen, layout_cache.other);
                memcpy(layout_cache.q, q, qlen);
                layout_cache.qlen = qlen;
            }
            if (layout_cache.olen >= 2) {
                int s = score_query(L, layout_cache.other, layout_cache.olen, !q_ascii, name, namelen, name_ascii,
                                    has_phrases, loose);
                s = s == 100 ? 39 : s == 80 ? 38 : s == 60 ? 37 : s == 55 ? 36 : s == 50 || s == 45 ? 35
                  : s == 40 && loose ? 34 : 0;
                if (s > best) best = s;
            }
        }
    }
    if (best > 20 || (best == 20 && loose)) {
        lua_pushinteger(L, best);
        return 1;
    }
    lua_pushnil(L);
    return 1;
}

static int score_query(lua_State *L, const char *q, size_t qlen, int q_ascii, const char *name, size_t namelen,
                       int name_ascii, int has_phrases, int loose) {
    char stack_needle[128];
    char *needle = qlen <= sizeof(stack_needle) ? stack_needle : malloc(qlen + 1);
    if (!needle) return luaL_error(L, "out of memory");
    size_t nlen;
    if (q_ascii) {
        nlen = qlen;
        for (size_t i = 0; i < qlen; i++) needle[i] = (char)ascii_lower((unsigned char)q[i]);
    } else {
        nlen = hangul_nfc(q, qlen, needle);
        for (size_t i = 0; i < nlen; i++) needle[i] = (char)ascii_lower((unsigned char)needle[i]);
    }

    int best = 0, multi_word = memchr(needle, ' ', nlen) != NULL;
    if (q_ascii && name_ascii) {
        best = score_spelling_ascii(needle, nlen, name, namelen, loose);
        if (multi_word && best < 45 && words_in_order(needle, nlen, name, namelen)) best = 45;
    } else {
        uint32_t stack_wanted[128];
        uint32_t *wanted = NULL;
        size_t wlen = 0;
        if (loose) {
            wanted = nlen <= 128 ? stack_wanted : malloc(nlen * sizeof(uint32_t));
            if (!wanted) {
                if (needle != stack_needle) free(needle);
                return luaL_error(L, "out of memory");
            }
            size_t pos = 0;
            while (pos < nlen) wanted[wlen++] = utf8_next((const unsigned char *)needle, nlen, &pos);
        }
        char stack_comp[256];
        char *comp = namelen <= sizeof(stack_comp) ? stack_comp : malloc(namelen + 1);
        if (!comp) {
            if (wanted && wanted != stack_wanted) free(wanted);
            if (needle != stack_needle) free(needle);
            return luaL_error(L, "out of memory");
        }
        size_t clen = name_ascii ? namelen : hangul_nfc(name, namelen, comp);
        if (name_ascii) memcpy(comp, name, namelen);

        best = score_spelling_utf8(needle, nlen, wanted, wlen, comp, clen, loose);

        if (!name_ascii) {
            int has_hangul = 0;
            for (size_t i = 0; i < clen; i++) {
                unsigned char b = (unsigned char)comp[i];
                if (b >= 234 && b <= 237) {
                    has_hangul = 1;
                    break;
                }
            }
            if (has_hangul) {
                // Each 3-byte Hangul syllable maps to a 3-byte Jamo initial, so length never grows.
                char stack_hi[256];
                char *hi = clen <= sizeof(stack_hi) ? stack_hi : malloc(clen + 1);
                if (hi) {
                    size_t pos = 0, out = 0;
                    int changed = 0;
                    const unsigned char *cp_src = (const unsigned char *)comp;
                    while (pos < clen) {
                        size_t start = pos;
                        uint32_t cp = utf8_next(cp_src, clen, &pos);
                        if (cp >= 0xAC00 && cp <= 0xD7A3) {
                            memcpy(hi + out, HANGUL_INITIALS[(cp - 0xAC00) / 588], 3);
                            out += 3;
                            changed = 1;
                        } else {
                            size_t blen = pos - start;
                            memcpy(hi + out, comp + start, blen);
                            out += blen;
                        }
                    }
                    if (changed) {
                        int s = score_spelling_utf8(needle, nlen, wanted, wlen, hi, out, loose);
                        if (s > best) best = s;
                    }
                    if (hi != stack_hi) free(hi);
                }
                if (!q_ascii && best < 80) {
                    int s = score_half_typed(needle, nlen, comp, clen);
                    if (s > best) best = s;
                }
            }
        }
        if (multi_word && best < 45 && words_in_order(needle, nlen, comp, clen)) best = 45;
        if (comp != stack_comp) free(comp);
        if (wanted && wanted != stack_wanted) free(wanted);
    }

    if (best < 55 && has_phrases) {
        lua_Integer idx = 1;
        while (lua_rawgeti(L, 3, idx++) != LUA_TNIL) {
            size_t plen = 0;
            const char *phrase = lua_tolstring(L, -1, &plen);
            if (phrase && phrase_word_match(phrase, plen, needle, nlen)) {
                lua_pop(L, 1);
                best = 55;
                break;
            }
            lua_pop(L, 1);
        }
        if (best < 55) lua_pop(L, 1);
    }

    if (needle != stack_needle) free(needle);
    return best;
}

// The 2-set (두벌식) jamo on keys a..z, and on the shifted keys that type a different jamo.
static const char QWERTY_JAMO[] = "ㅁㅠㅊㅇㄷㄹㅎㅗㅑㅓㅏㅣㅡㅜㅐㅔㅂㄱㄴㅅㅕㅍㅈㅌㅛㅋ";
static const char SHIFTED_KEYS[] = "QWERTOP";
static const char SHIFTED_JAMO[] = "ㅃㅉㄸㄲㅆㅒㅖ";

// By vowel index, the vowel typed second in a compound vowel, whose first is HANGUL_VOWEL_BASE; 21 for none.
static const unsigned char HANGUL_VOWEL_SECOND[21] = {
    21, 21, 21, 21, 21, 21, 21, 21, 21, 0, 1, 20, 21, 21, 4, 5, 20, 21, 21, 20, 21,
};

static size_t emit_syllable(int L, int V, int T, char *out) {
    if (L < 0) return V < 0 ? 0 : utf8_encode(0x314F + V, out);
    if (V < 0) {
        memcpy(out, HANGUL_INITIALS[L], 3);
        return 3;
    }
    return utf8_encode(0xAC00 + L * 588 + V * 28 + T, out);
}

// Spells an ASCII query as the 2-set IME shows it mid-typing; returns 0 when it holds no letter.
static size_t qwerty_to_hangul(const char *q, size_t qlen, char *out) {
    size_t n = 0;
    int L = -1, V = -1, T = 0, letters = 0;
    for (size_t i = 0; i < qlen; i++) {
        const char *shifted = q[i] ? strchr(SHIFTED_KEYS, q[i]) : NULL;
        unsigned char lower = ascii_lower((unsigned char)q[i]);
        const char *jamo = shifted ? SHIFTED_JAMO + (shifted - SHIFTED_KEYS) * 3
                         : lower >= 'a' && lower <= 'z' ? QWERTY_JAMO + (lower - 'a') * 3 : NULL;
        if (!jamo) {
            n += emit_syllable(L, V, T, out + n);
            L = -1, V = -1, T = 0;
            out[n++] = q[i];
            continue;
        }
        letters = 1;
        size_t pos = 0;
        uint32_t cp = utf8_next((const unsigned char *)jamo, 3, &pos);
        if (cp >= 0x314F) {
            int v = (int)(cp - 0x314F), compound = -1;
            for (int k = 0; k < 21; k++) {
                if (HANGUL_VOWEL_BASE[k] == V && HANGUL_VOWEL_SECOND[k] == v) compound = k;
            }
            if (V >= 0 && T == 0 && compound >= 0) {
                V = compound;
            } else if (L >= 0 && V < 0) {
                V = v;
            } else if (T) {
                n += emit_syllable(L, V, HANGUL_FINAL_SPLIT[T][0], out + n);
                L = HANGUL_FINAL_SPLIT[T][1], V = v, T = 0;
            } else {
                n += emit_syllable(L, V, T, out + n);
                L = -1, V = v, T = 0;
            }
            continue;
        }
        int k = 0;
        while (memcmp(jamo, HANGUL_INITIALS[k], 3) != 0) k++;
        int final = 0;
        for (int t = 1; t < 28 && L >= 0 && V >= 0; t++) {
            if (HANGUL_FINAL_SPLIT[t][0] == T && HANGUL_FINAL_SPLIT[t][1] == k) final = t;
        }
        if (final) {
            T = final;
        } else {
            n += emit_syllable(L, V, T, out + n);
            L = k, V = -1, T = 0;
        }
    }
    n += emit_syllable(L, V, T, out + n);
    return letters ? n : 0;
}

// The keys that type each initial, vowel and final index, and each compatibility consonant U+3131..U+314E,
// lower-cased: a shifted key types the same letter.
static const char HANGUL_INITIAL_KEYS[] = "rrseefaqqttdwwczxvg";
static const char *const HANGUL_VOWEL_KEYS[21] = {
    "k", "o", "i", "o", "j", "p", "u", "p", "h", "hk", "ho", "hl", "y", "n", "nj", "np", "nl", "b", "m", "ml", "l",
};
static const char *const HANGUL_FINAL_KEYS[28] = {
    "", "r", "r", "rt", "s", "sw", "sg", "e", "f", "fr", "fa", "fq", "ft", "fx", "fv", "fg",
    "a", "q", "qt", "t", "t", "d", "w", "c", "z", "x", "v", "g",
};
static const char *const HANGUL_CONSONANT_KEYS[30] = {
    "r", "r", "rt", "s", "sw", "sg", "e", "e", "f", "fr", "fa", "fq", "ft", "fx", "fv", "fg",
    "a", "q", "q", "qt", "t", "t", "d", "w", "w", "c", "z", "x", "v", "g",
};

// Spells a Hangul query as the QWERTY keys that type it; returns 0 when it holds any other non-ASCII character.
static size_t hangul_to_qwerty(const char *q, size_t qlen, char *out) {
    char nfc[40];
    size_t len = hangul_nfc(q, qlen, nfc), pos = 0, n = 0;
    while (pos < len) {
        uint32_t cp = utf8_next((const unsigned char *)nfc, len, &pos);
        const char *keys[3] = { "", "", "" };
        char initial[2] = { 0, 0 };
        if (cp < 0x80) {
            initial[0] = (char)cp;
            keys[0] = initial;
        } else if (cp >= 0xAC00 && cp <= 0xD7A3) {
            initial[0] = HANGUL_INITIAL_KEYS[(cp - 0xAC00) / 588];
            keys[0] = initial;
            keys[1] = HANGUL_VOWEL_KEYS[(cp - 0xAC00) / 28 % 21];
            keys[2] = HANGUL_FINAL_KEYS[(cp - 0xAC00) % 28];
        } else if (cp >= 0x3131 && cp <= 0x314E) {
            keys[0] = HANGUL_CONSONANT_KEYS[cp - 0x3131];
        } else if (cp >= 0x314F && cp <= 0x3163) {
            keys[0] = HANGUL_VOWEL_KEYS[cp - 0x314F];
        } else {
            return 0;
        }
        for (int k = 0; k < 3; k++) {
            for (const char *c = keys[k]; *c; c++) out[n++] = *c;
        }
    }
    return n;
}

// Lists running GUI apps via AppKit's NSWorkspace when AppKit is linked (as in luacast),
// avoiding the 60-200 ms `lsappinfo list` subprocess. Returns nil when AppKit is absent.
static pthread_once_t ws_once = PTHREAD_ONCE_INIT;
static void *ws_cls = NULL;
static void *(*ws_pool_push)(void) = NULL;
static void (*ws_pool_pop)(void *) = NULL;
static void *(*ws_msg0)(void *, void *) = NULL;
static unsigned long (*ws_msg_ul)(void *, void *) = NULL;
static void *(*ws_msg_idx)(void *, void *, unsigned long) = NULL;
static void *(*ws_msg_pid)(void *, void *, pid_t) = NULL;
static signed char (*ws_msg_bool)(void *, void *) = NULL;
static int (*ws_msg_int)(void *, void *) = NULL;
static const char *(*ws_msg_cstr)(void *, void *) = NULL;
static void *ws_shared, *ws_running, *ws_count, *ws_at, *ws_term, *ws_pid, *ws_url, *ws_path, *ws_utf8;
static void *ws_app_cls, *ws_with_pid, *ws_quit;

static void resolve_workspace(void) {
    void *(*get_class)(const char *) = dlsym(RTLD_DEFAULT, "objc_getClass");
    void *(*sel_reg)(const char *) = dlsym(RTLD_DEFAULT, "sel_registerName");
    ws_pool_push = dlsym(RTLD_DEFAULT, "objc_autoreleasePoolPush");
    ws_pool_pop = dlsym(RTLD_DEFAULT, "objc_autoreleasePoolPop");
    void *msg_sym = dlsym(RTLD_DEFAULT, "objc_msgSend");
    if (get_class && sel_reg && ws_pool_push && ws_pool_pop && msg_sym) {
        ws_cls = get_class("NSWorkspace");
        if (ws_cls) {
            ws_msg0 = msg_sym;
            ws_msg_ul = msg_sym;
            ws_msg_idx = msg_sym;
            ws_msg_pid = msg_sym;
            ws_msg_bool = msg_sym;
            ws_msg_int = msg_sym;
            ws_msg_cstr = msg_sym;
            ws_shared = sel_reg("sharedWorkspace");
            ws_running = sel_reg("runningApplications");
            ws_count = sel_reg("count");
            ws_at = sel_reg("objectAtIndex:");
            ws_term = sel_reg("isTerminated");
            ws_pid = sel_reg("processIdentifier");
            ws_url = sel_reg("bundleURL");
            ws_path = sel_reg("path");
            ws_utf8 = sel_reg("UTF8String");
            ws_app_cls = get_class("NSRunningApplication");
            ws_with_pid = sel_reg("runningApplicationWithProcessIdentifier:");
            ws_quit = sel_reg("terminate");
        }
    }
}

// AppKit hands out new app objects every 100 ms or so, and each answers its first message (here
// `processIdentifier`) and then `bundleURL` with a LaunchServices round trip apiece: 10-27 ms for 95
// apps on a refresh. A process's bundle never changes, so it is asked once and remembered by pid and
// start time, as a later process may reuse the pid. `path` is NULL for an app without a bundle, and
// `start` 0 when it could not be read (another user's process), which never matches. LaunchServices
// can list a dead app for days; it is remembered too, by its place in the list (`dead_at`, one past
// its index; 0 for a live app), as a new app may take that place without the count changing.
struct ws_app {
    pid_t pid;
    uint64_t start;
    char *path;
    unsigned long dead_at;
};
static pthread_mutex_t ws_lock = PTHREAD_MUTEX_INITIALIZER;
static struct ws_app *ws_seen = NULL;
static size_t ws_nseen = 0;
static unsigned long ws_listed = 0;

static int push_running_apps(lua_State *L) {
    lua_createtable(L, 0, ws_nseen < INT_MAX ? (int)ws_nseen : INT_MAX);
    for (size_t i = 0; i < ws_nseen; i++) {
        if (!ws_seen[i].path) continue;
        lua_pushinteger(L, ws_seen[i].pid);
        lua_setfield(L, -2, ws_seen[i].path);
    }
    return 1;
}

static int sys_running_apps(lua_State *L) {
    pthread_once(&ws_once, resolve_workspace);
    if (!ws_cls) {
        lua_pushnil(L);
        return 1;
    }
    pthread_mutex_lock(&ws_lock);
    void *pool = ws_pool_push();
    void *ws = ws_msg0(ws_cls, ws_shared);
    void *arr = ws ? ws_msg0(ws, ws_running) : NULL;
    unsigned long n = arr ? ws_msg_ul(arr, ws_count) : 0;
    // As many apps listed as last time, every live one remembered still running and every dead one
    // still in its place: none started or quit, so only a dead app's object needs a message.
    int same = ws_seen && n == ws_listed;
    for (size_t i = 0; same && i < ws_nseen; i++) {
        struct proc_bsdinfo info;
        pid_t pid = ws_seen[i].pid;
        void *dead = ws_seen[i].dead_at ? ws_msg_idx(arr, ws_at, ws_seen[i].dead_at - 1) : NULL;
        same = ws_seen[i].dead_at ? dead && ws_msg_int(dead, ws_pid) == pid
            : ws_seen[i].start
            ? proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof info) == sizeof info
                && info.pbi_start_tvsec * 1000000 + info.pbi_start_tvusec == ws_seen[i].start
            : kill(pid, 0) == 0 || errno == EPERM;
    }
    struct ws_app *apps = !same && n ? calloc(n, sizeof *apps) : NULL;
    if (!same && n && !apps) {
        ws_pool_pop(pool);
        pthread_mutex_unlock(&ws_lock);
        lua_pushnil(L);
        return 1;
    }
    size_t found = 0;
    for (unsigned long i = 0; apps && i < n; i++) {
        void *app = ws_msg_idx(arr, ws_at, i);
        int pid = app ? ws_msg_int(app, ws_pid) : 0;
        if (pid <= 0) continue;
        struct proc_bsdinfo info;
        uint64_t start = 0;
        if (proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof info) == sizeof info) {
            start = info.pbi_start_tvsec * 1000000 + info.pbi_start_tvusec;
        } else if (errno == ESRCH) {
            apps[found++] = (struct ws_app){ pid, 0, NULL, i + 1 };
            continue;
        }
        size_t at = 0;
        while (at < ws_nseen && !(start && ws_seen[at].pid == pid && ws_seen[at].start == start)) at++;
        if (at < ws_nseen) {
            apps[found++] = ws_seen[at];
            ws_seen[at].path = NULL;
            continue;
        }
        if (ws_msg_bool(app, ws_term) || (kill((pid_t)pid, 0) != 0 && errno != EPERM)) {
            apps[found++] = (struct ws_app){ pid, 0, NULL, i + 1 };
            continue;
        }
        void *url = ws_msg0(app, ws_url);
        void *pobj = url ? ws_msg0(url, ws_path) : NULL;
        const char *path = pobj ? ws_msg_cstr(pobj, ws_utf8) : NULL;
        char *copy = path && *path ? strdup(path) : NULL;
        if (path && *path && !copy) continue;
        apps[found++] = (struct ws_app){ pid, start, copy, 0 };
    }
    ws_pool_pop(pool);
    if (!same) {
        for (size_t i = 0; i < ws_nseen; i++) free(ws_seen[i].path);
        free(ws_seen);
        ws_seen = apps;
        ws_nseen = found;
        // An app listed before it has a pid, or whose path could not be copied, is not remembered, so
        // the next call asks again.
        ws_listed = found == n ? n : ULONG_MAX;
    }
    // Built in a protected call so that running out of memory cannot unwind past the held lock.
    lua_pushcfunction(L, push_running_apps);
    int failed = lua_pcall(L, 0, 1, 0) != LUA_OK;
    pthread_mutex_unlock(&ws_lock);
    if (failed) return lua_error(L);
    return 1;
}

static int sys_quit(lua_State *L) {
    pid_t pid = (pid_t)luaL_checkinteger(L, 1);
    pthread_once(&ws_once, resolve_workspace);
    if (!ws_app_cls) return luaL_error(L, "quit needs AppKit");
    void *pool = ws_pool_push();
    void *app = ws_msg_pid(ws_app_cls, ws_with_pid, pid);
    lua_pushboolean(L, app && ws_msg_bool(app, ws_quit));
    ws_pool_pop(pool);
    return 1;
}

#define PLIST_MAX_DEPTH 64

static int push_cf_string(lua_State *L, CFStringRef str) {
    CFRange range = CFRangeMake(0, CFStringGetLength(str));
    CFIndex used = 0;
    if (CFStringGetBytes(str, range, kCFStringEncodingUTF8, '?', false, NULL, 0, &used) != range.length) {
        return 0;
    }
    luaL_Buffer b;
    char *buf = luaL_buffinitsize(L, &b, (size_t)used);
    CFIndex written = 0;
    if (CFStringGetBytes(str, range, kCFStringEncodingUTF8, '?', false, (UInt8 *)buf, used, &written) != range.length) {
        return 0;
    }
    luaL_pushresultsize(&b, (size_t)written);
    return 1;
}

static int push_cf_value(lua_State *L, CFTypeRef val, int depth) {
    if (!val || depth > PLIST_MAX_DEPTH || !lua_checkstack(L, 5)) return 0;
    int base = lua_gettop(L);
    CFTypeID tid = CFGetTypeID(val);
    if (tid == CFStringGetTypeID()) return push_cf_string(L, (CFStringRef)val);
    if (tid == CFBooleanGetTypeID()) {
        lua_pushboolean(L, CFBooleanGetValue((CFBooleanRef)val) ? 1 : 0);
        return 1;
    }
    if (tid == CFNumberGetTypeID()) {
        int64_t i = 0;
        double d = 0.0;
        if (!CFNumberIsFloatType((CFNumberRef)val) && CFNumberGetValue((CFNumberRef)val, kCFNumberSInt64Type, &i)) {
            lua_pushinteger(L, (lua_Integer)i);
        } else {
            CFNumberGetValue((CFNumberRef)val, kCFNumberFloat64Type, &d);
            lua_pushnumber(L, (lua_Number)d);
        }
        return 1;
    }
    if (tid == CFDateGetTypeID()) {
        lua_pushnumber(L, (lua_Number)(CFDateGetAbsoluteTime((CFDateRef)val) + kCFAbsoluteTimeIntervalSince1970));
        return 1;
    }
    if (tid == CFDataGetTypeID()) {
        CFIndex len = CFDataGetLength((CFDataRef)val);
        const UInt8 *bytes = len > 0 ? CFDataGetBytePtr((CFDataRef)val) : NULL;
        lua_pushlstring(L, bytes ? (const char *)bytes : "", len > 0 ? (size_t)len : 0);
        return 1;
    }
    if (tid == CFArrayGetTypeID()) {
        CFIndex count = CFArrayGetCount((CFArrayRef)val);
        lua_createtable(L, count < INT_MAX ? (int)count : INT_MAX, 0);
        for (CFIndex i = 0; i < count; i++) {
            if (!push_cf_value(L, CFArrayGetValueAtIndex((CFArrayRef)val, i), depth + 1)) {
                lua_settop(L, base);
                return 0;
            }
            lua_rawseti(L, -2, (lua_Integer)(i + 1));
        }
        return 1;
    }
    if (tid == CFDictionaryGetTypeID()) {
        CFIndex count = CFDictionaryGetCount((CFDictionaryRef)val);
        lua_createtable(L, 0, count < INT_MAX ? (int)count : INT_MAX);
        if (count > 0) {
            const void **keys = lua_newuserdatauv(L, (size_t)count * 2 * sizeof(void *), 0);
            const void **vals = keys + count;
            CFDictionaryGetKeysAndValues((CFDictionaryRef)val, keys, vals);
            for (CFIndex i = 0; i < count; i++) {
                if (!keys[i] || CFGetTypeID(keys[i]) != CFStringGetTypeID()) continue;
                if (!push_cf_string(L, (CFStringRef)keys[i]) || !push_cf_value(L, vals[i], depth + 1)) {
                    lua_settop(L, base);
                    return 0;
                }
                lua_rawset(L, -4);
            }
            lua_pop(L, 1);
        }
        return 1;
    }
    lua_pushnil(L);
    return 1;
}

static int sys_plist_read(lua_State *L) {
    size_t path_len;
    const char *path = luaL_checklstring(L, 1, &path_len);
    CFURLRef url = CFURLCreateFromFileSystemRepresentation(
        kCFAllocatorDefault, (const UInt8 *)path, (CFIndex)path_len, false);
    CFReadStreamRef stream = url ? CFReadStreamCreateWithFile(kCFAllocatorDefault, url) : NULL;
    if (url) CFRelease(url);
    CFPropertyListRef plist = NULL;
    if (stream && CFReadStreamOpen(stream)) {
        plist = CFPropertyListCreateWithStream(
            kCFAllocatorDefault, stream, 0, kCFPropertyListImmutable, NULL, NULL);
        CFReadStreamClose(stream);
    }
    if (stream) CFRelease(stream);
    int top = lua_gettop(L);
    int ok = plist && push_cf_value(L, plist, 0);
    if (plist) CFRelease(plist);
    if (!ok) {
        lua_settop(L, top);
        lua_pushnil(L);
    }
    return 1;
}

#define EXEC_DEFAULT_MAX_BYTES (16 * 1024 * 1024)

struct output {
    int fd; // -1 once the program closed its end
    char *data;
    size_t len, cap;
};

static int read_ready(struct output *o, size_t *total, size_t max_bytes) {
    if (*total >= max_bytes) {
        // Probe for one more byte: EOF means output fit exactly; any byte means overflow.
        char extra;
        ssize_t n = read(o->fd, &extra, 1);
        if (n > 0) return 1;
        if (n == 0 || errno != EINTR) {
            close(o->fd);
            o->fd = -1;
        }
        return 0;
    }
    size_t room = max_bytes - *total;
    size_t want = room < 4096 ? room : 4096;
    if (o->len + want > o->cap) {
        size_t next = o->cap * 2 + 4096;
        if (next < o->len + want) next = o->len + want;
        if (next > o->len + room) next = o->len + room;
        char *grown = realloc(o->data, next);
        if (!grown) return 1;
        o->data = grown;
        o->cap = next;
    }
    ssize_t n = read(o->fd, o->data + o->len, want);
    if (n > 0) {
        o->len += (size_t)n;
        *total += (size_t)n;
        return 0;
    }
    if (n == 0 || errno != EINTR) {
        close(o->fd);
        o->fd = -1;
    }
    return 0;
}

static char **build_env(lua_State *L, int env_idx, size_t *out_count) {
    size_t cap = 64, len = 0;
    char **list = malloc(cap * sizeof(*list));
    if (!list) return NULL;
    for (char **e = environ; e && *e; e++) {
        if (len + 2 >= cap) {
            char **grown = realloc(list, (cap *= 2) * sizeof(*list));
            if (!grown) goto fail;
            list = grown;
        }
        if (!(list[len] = strdup(*e))) goto fail;
        len++;
    }
    lua_pushnil(L);
    while (lua_next(L, env_idx) != 0) {
        if (lua_type(L, -2) == LUA_TSTRING) {
            size_t klen;
            const char *k = lua_tolstring(L, -2, &klen);
            for (size_t i = 0; i < len;) {
                if (strncmp(list[i], k, klen) == 0 && list[i][klen] == '=') {
                    free(list[i]);
                    list[i] = list[--len];
                } else {
                    i++;
                }
            }
            if (lua_type(L, -1) == LUA_TSTRING) {
                size_t vlen;
                const char *v = lua_tolstring(L, -1, &vlen);
                if (len + 2 >= cap) {
                    char **grown = realloc(list, (cap *= 2) * sizeof(*list));
                    if (!grown) {
                        lua_pop(L, 2);
                        goto fail;
                    }
                    list = grown;
                }
                char *entry = malloc(klen + 1 + vlen + 1);
                if (!entry) {
                    lua_pop(L, 2);
                    goto fail;
                }
                memcpy(entry, k, klen);
                entry[klen] = '=';
                memcpy(entry + klen + 1, v, vlen + 1);
                list[len++] = entry;
            }
        }
        lua_pop(L, 1);
    }
    list[len] = NULL;
    *out_count = len;
    return list;
fail:
    for (size_t i = 0; i < len; i++) free(list[i]);
    free(list);
    return NULL;
}

// exec(argv_table, opts?) runs argv[1] found on PATH and returns stdout, exit status (nil when a
// signal, per-call timeout or max_bytes ended it), stderr and whether output was truncated.
static int sys_exec(lua_State *L) {
    if (stop_reason()) return stop_error(L);
    luaL_checktype(L, 1, LUA_TTABLE);
    lua_Integer n = luaL_len(L, 1);
    if (n < 1) return luaL_error(L, "exec expects a program name");
    const char **argv = lua_newuserdatauv(L, (size_t)(n + 1) * sizeof *argv, 0);
    for (lua_Integer i = 0; i < n; i++) {
        lua_geti(L, 1, i + 1);
        argv[i] = luaL_checkstring(L, -1);
        lua_pop(L, 1);
    }
    argv[n] = NULL;

    const char *cwd = NULL, *stdin_data = NULL;
    size_t stdin_len = 0, max_bytes = EXEC_DEFAULT_MAX_BYTES;
    uint64_t exec_deadline = call.deadline;
    char **envp = environ;
    size_t env_count = 0;

    if (lua_istable(L, 2)) {
        if (lua_getfield(L, 2, "cwd") == LUA_TSTRING) cwd = lua_tostring(L, -1);
        lua_pop(L, 1);
        if (lua_getfield(L, 2, "stdin") == LUA_TSTRING) stdin_data = lua_tolstring(L, -1, &stdin_len);
        lua_pop(L, 1);
        if (lua_getfield(L, 2, "max_bytes") == LUA_TNUMBER) {
            lua_Number m = lua_tonumber(L, -1);
            if (m >= 0) max_bytes = (size_t)m;
        }
        lua_pop(L, 1);
        if (lua_getfield(L, 2, "timeout") == LUA_TNUMBER) {
            lua_Number secs = lua_tonumber(L, -1);
            if (secs > 0 && secs < 86400) {
                uint64_t d = now() + (uint64_t)(secs * 1e9);
                if (d < exec_deadline) exec_deadline = d;
            }
        }
        lua_pop(L, 1);
        if (lua_getfield(L, 2, "env") == LUA_TTABLE) {
            envp = build_env(L, lua_gettop(L), &env_count);
            if (!envp) {
                lua_pop(L, 1);
                return luaL_error(L, "exec: out of memory");
            }
        }
        lua_pop(L, 1);
    }

    int out[2], err[2], in[2] = { -1, -1 };
    if (pipe(out) != 0) goto err_out;
    if (pipe(err) != 0) {
        close(out[0]);
        close(out[1]);
        goto err_out;
    }
    if (stdin_data && pipe(in) != 0) {
        close(out[0]);
        close(out[1]);
        close(err[0]);
        close(err[1]);
        goto err_out;
    }
    // Another thread spawning a child at this moment must not inherit these.
    for (int i = 0; i < 2; i++) {
        fcntl(out[i], F_SETFD, FD_CLOEXEC);
        fcntl(err[i], F_SETFD, FD_CLOEXEC);
        if (in[i] >= 0) fcntl(in[i], F_SETFD, FD_CLOEXEC);
    }
    if (in[1] >= 0) fcntl(in[1], F_SETFL, fcntl(in[1], F_GETFL, 0) | O_NONBLOCK);

    posix_spawn_file_actions_t files;
    posix_spawn_file_actions_init(&files);
    if (cwd) {
        // `_np` works on macOS 10.15+; the non-`_np` name needs SDK 26.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        posix_spawn_file_actions_addchdir_np(&files, cwd);
#pragma clang diagnostic pop
    }
    if (in[0] >= 0) posix_spawn_file_actions_adddup2(&files, in[0], 0);
    else posix_spawn_file_actions_addopen(&files, 0, "/dev/null", O_RDONLY, 0);
    posix_spawn_file_actions_adddup2(&files, out[1], 1);
    posix_spawn_file_actions_adddup2(&files, err[1], 2);
    // The program leads a process group of its own, so killing the group ends what it started. It
    // gets none of luacast's open files, and SIGPIPE as a program expects it: Rust ignores it.
    posix_spawnattr_t attr;
    posix_spawnattr_init(&attr);
    sigset_t defaults;
    sigemptyset(&defaults);
    sigaddset(&defaults, SIGPIPE);
    posix_spawnattr_setsigdefault(&attr, &defaults);
    posix_spawnattr_setflags(&attr, POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSIGDEF);
    pid_t pid;
    int failed = posix_spawnp(&pid, argv[0], &files, &attr, (char *const *)argv, envp);
    posix_spawn_file_actions_destroy(&files);
    posix_spawnattr_destroy(&attr);
    if (envp != environ) {
        for (size_t i = 0; i < env_count; i++) free(envp[i]);
        free(envp);
    }
    close(out[1]);
    close(err[1]);
    if (in[0] >= 0) close(in[0]);
    if (failed) {
        close(out[0]);
        close(err[0]);
        if (in[1] >= 0) close(in[1]);
        lua_pushliteral(L, "");
        lua_pushinteger(L, 127);
        lua_pushfstring(L, "%s: %s", argv[0], strerror(failed));
        lua_pushboolean(L, 0);
        return 4;
    }

    int in_fd = in[1];
    size_t stdin_pos = 0, total = 0;
    if (in_fd >= 0 && stdin_len == 0) {
        close(in_fd);
        in_fd = -1;
    }
    struct output outputs[2] = { { .fd = out[0] }, { .fd = err[0] } };
    int status = 0, truncated = 0, killed_early = 0;
    // Done once the program has closed its output and ended. Its error output
    // may stay open in a program it left running, so that is read only as far as it has come.
    while (outputs[0].fd >= 0 || waitpid(pid, &status, WNOHANG) == 0) {
        if (stop_reason() || now() > exec_deadline) {
            kill(-pid, SIGKILL);
            waitpid(pid, &status, 0);
            killed_early = 1;
            break;
        }
        struct pollfd ready[3] = {
            { outputs[0].fd, POLLIN, 0 },
            { outputs[1].fd, POLLIN, 0 },
            { in_fd, POLLOUT, 0 },
        };
        // Once the output has ended only the program's end is awaited, and that comes at once.
        if (poll(ready, 3, outputs[0].fd >= 0 || in_fd >= 0 ? POLL_MS : 1) > 0) {
            if (in_fd >= 0 && ready[2].revents) {
                ssize_t w = write(in_fd, stdin_data + stdin_pos, stdin_len - stdin_pos);
                if (w > 0) {
                    stdin_pos += (size_t)w;
                    if (stdin_pos >= stdin_len) {
                        close(in_fd);
                        in_fd = -1;
                    }
                } else if (w < 0 && errno != EINTR && errno != EAGAIN) {
                    close(in_fd);
                    in_fd = -1;
                }
            }
            for (int i = 0; i < 2; i++) {
                if (ready[i].revents && read_ready(&outputs[i], &total, max_bytes)) {
                    truncated = 1;
                    kill(-pid, SIGKILL);
                    waitpid(pid, &status, 0);
                    killed_early = 1;
                    break;
                }
            }
            if (killed_early) break;
        }
    }
    if (in_fd >= 0) close(in_fd);
    struct pollfd left = { outputs[1].fd, POLLIN, 0 };
    while (!killed_early && outputs[1].fd >= 0 && !stop_reason() && poll(&left, 1, 0) > 0) {
        if (read_ready(&outputs[1], &total, max_bytes)) {
            truncated = 1;
            break;
        }
    }
    for (int i = 0; i < 2; i++) {
        if (outputs[i].fd >= 0) close(outputs[i].fd);
    }
    if (!call.stop) {
        lua_pushlstring(L, outputs[0].data ? outputs[0].data : "", outputs[0].len);
        if (!killed_early && WIFEXITED(status)) lua_pushinteger(L, WEXITSTATUS(status));
        else lua_pushnil(L);
        lua_pushlstring(L, outputs[1].data ? outputs[1].data : "", outputs[1].len);
        lua_pushboolean(L, truncated);
    }
    free(outputs[0].data);
    free(outputs[1].data);
    return call.stop ? stop_error(L) : 4;

err_out:
    if (envp != environ) {
        for (size_t i = 0; i < env_count; i++) free(envp[i]);
        free(envp);
    }
    return luaL_error(L, "exec: %s", strerror(errno));
}

// Escapes a string for JSON (RFC 8259 control chars, '"', '\\'). Returns the input string
// unchanged without allocation when no byte needs escaping.
static int sys_json_escape(lua_State *L) {
    size_t len;
    const char *s = luaL_checklstring(L, 1, &len);
    size_t i = 0;
    while (i < len) {
        unsigned char c = (unsigned char)s[i];
        if (c < 0x20 || c == '"' || c == '\\') break;
        i++;
    }
    if (i == len) {
        lua_pushvalue(L, 1);
        return 1;
    }
    luaL_Buffer b;
    luaL_buffinit(L, &b);
    if (i > 0) luaL_addlstring(&b, s, i);
    static const char HEX[] = "0123456789abcdef";
    for (; i < len; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c >= 0x20 && c != '"' && c != '\\') {
            luaL_addchar(&b, (char)c);
        } else if (c == '"') {
            luaL_addlstring(&b, "\\\"", 2);
        } else if (c == '\\') {
            luaL_addlstring(&b, "\\\\", 2);
        } else if (c == '\b') {
            luaL_addlstring(&b, "\\b", 2);
        } else if (c == '\f') {
            luaL_addlstring(&b, "\\f", 2);
        } else if (c == '\n') {
            luaL_addlstring(&b, "\\n", 2);
        } else if (c == '\r') {
            luaL_addlstring(&b, "\\r", 2);
        } else if (c == '\t') {
            luaL_addlstring(&b, "\\t", 2);
        } else {
            char esc[6] = { '\\', 'u', '0', '0', HEX[c >> 4], HEX[c & 0xF] };
            luaL_addlstring(&b, esc, 6);
        }
    }
    luaL_pushresult(&b);
    return 1;
}

// A state with api.lua compiled at stack index 1.
lua_State *lc_new(const char *api, size_t len) {
    lua_State *L = luaL_newstate();
    luaL_openlibs(L);
    luaL_Reg sys[] = {
        { "exec", sys_exec }, { "fs_list", sys_fs_list }, { "fs_mkdir", sys_fs_mkdir }, { "fs_mtime", sys_fs_mtime },
        { "fs_stat", sys_fs_stat }, { "fs_write", sys_fs_write }, { "json_escape", sys_json_escape },
        { "match", sys_match }, { "plist_read", sys_plist_read }, { "quit", sys_quit },
        { "running_apps", sys_running_apps }, { "sleep", sys_sleep },
        { NULL, NULL },
    };
    luaL_newlib(L, sys);
    lua_setglobal(L, "_sys");
    luaL_loadbuffer(L, api, len, "=api.lua");
    return L;
}

// Calls the function at stack index 1 with `arg` and points `out` at the string it returned, or
// for LC_ERROR at why it failed; `out` lasts until the next call. api.lua takes the init message
// and returns its reply and the function that answers requests, which takes over index 1. The
// call ends early, as LC_CANCELLED or LC_TIMED_OUT, once `*current` is no longer `seq` (unless
// `seq` is 0) or `limit_ms` has passed.
int lc_call(lua_State *L, const char *arg, size_t len, const uint64_t *current, uint64_t seq, uint32_t limit_ms,
            const char **out, size_t *out_len) {
    call.current = current;
    call.seq = seq;
    call.deadline = now() + (uint64_t)limit_ms * 1000000;
    call.stop = 0;
    if (stop_reason()) return call.stop;
    lua_sethook(L, hook, LUA_MASKCOUNT, HOOK_EVERY);
    lua_settop(L, 1);
    lua_pushvalue(L, 1);
    lua_pushlstring(L, arg, len);
    int failed = lua_pcall(L, 1, 2, 0) != LUA_OK;
    if (!failed && lua_isfunction(L, -1)) {
        lua_replace(L, 1);
    } else if (!failed) {
        lua_pop(L, 1);
    }
    if (call.stop) return call.stop;
    *out = lua_tolstring(L, -1, out_len);
    if (!*out) {
        *out = "the extension did not answer with text";
        *out_len = strlen(*out);
        return LC_ERROR;
    }
    return failed ? LC_ERROR : LC_OK;
}
