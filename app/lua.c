// Standalone Lua 5.4 interpreter bundled with luacast, adding five POSIX/macOS primitives
// (_sys.exec, _sys.fs_list, _sys.fs_stat, _sys.plist_read, _sys.sleep) that standard Lua lacks. Zero dependency on Rust.

#include <CoreFoundation/CoreFoundation.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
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

static int sys_fs_list(lua_State *L) {
    const char *path = luaL_checkstring(L, 1);
    lua_newtable(L);
    DIR *dir = opendir(path);
    if (!dir) return 1;
    lua_Integer n = 0;
    for (struct dirent *ent; (ent = readdir(dir)) != NULL;) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        lua_pushstring(L, ent->d_name);
        lua_rawseti(L, -2, ++n);
    }
    closedir(dir);
    return 1;
}

static int sys_fs_stat(lua_State *L) {
    const char *path = luaL_checkstring(L, 1);
    char real[PATH_MAX];
    if (!realpath(path, real)) return 0;
    struct attrlist attr;
    memset(&attr, 0, sizeof(attr));
    attr.bitmapcount = ATTR_BIT_MAP_COUNT;
    attr.commonattr = ATTR_CMN_MODTIME | ATTR_CMN_ADDEDTIME;
    struct __attribute__((packed, aligned(4))) {
        u_int32_t length;
        struct timespec modified;
        struct timespec added;
    } reply;
    memset(&reply, 0, sizeof(reply));
    if (getattrlist(path, &attr, &reply, sizeof(reply), 0) != 0 || reply.length != sizeof(reply)) {
        return 0;
    }
    lua_pushstring(L, real);
    lua_pushnumber(L, (double)reply.modified.tv_sec + (double)reply.modified.tv_nsec / 1e9);
    lua_pushnumber(L, (double)reply.added.tv_sec + (double)reply.added.tv_nsec / 1e9);
    return 3;
}

#define PLIST_MAX_DEPTH 64

static int push_cf_string(lua_State *L, CFStringRef str) {
    CFIndex len = CFStringGetLength(str);
    if (len == 0) {
        lua_pushliteral(L, "");
        return 1;
    }
    CFRange range = CFRangeMake(0, len);
    CFIndex used = 0;
    if (CFStringGetBytes(str, range, kCFStringEncodingUTF8, '?', false, NULL, 0, &used) != len) {
        return 0;
    }
    char stack_buf[256];
    char *buf = (size_t)used <= sizeof(stack_buf) ? stack_buf : malloc((size_t)used);
    if (!buf) return 0;
    CFIndex written = 0;
    CFIndex converted = CFStringGetBytes(
        str, range, kCFStringEncodingUTF8, '?', false, (UInt8 *)buf, used, &written);
    if (converted != len) {
        if (buf != stack_buf) free(buf);
        return 0;
    }
    lua_pushlstring(L, buf, (size_t)written);
    if (buf != stack_buf) free(buf);
    return 1;
}

static int push_cf_value(lua_State *L, CFTypeRef val, int depth) {
    if (!val || depth > PLIST_MAX_DEPTH || !lua_checkstack(L, 4)) return 0;
    int base = lua_gettop(L);
    CFTypeID tid = CFGetTypeID(val);
    if (tid == CFStringGetTypeID()) {
        return push_cf_string(L, (CFStringRef)val);
    }
    if (tid == CFBooleanGetTypeID()) {
        lua_pushboolean(L, CFBooleanGetValue((CFBooleanRef)val) ? 1 : 0);
        return 1;
    }
    if (tid == CFNumberGetTypeID()) {
        CFNumberRef num = (CFNumberRef)val;
        if (!CFNumberIsFloatType(num)) {
            int64_t i = 0;
            if (CFNumberGetValue(num, kCFNumberSInt64Type, &i)) {
                lua_pushinteger(L, (lua_Integer)i);
                return 1;
            }
        }
        double d = 0.0;
        CFNumberGetValue(num, kCFNumberFloat64Type, &d);
        lua_pushnumber(L, (lua_Number)d);
        return 1;
    }
    if (tid == CFDateGetTypeID()) {
        double ts = CFDateGetAbsoluteTime((CFDateRef)val) + kCFAbsoluteTimeIntervalSince1970;
        lua_pushnumber(L, (lua_Number)ts);
        return 1;
    }
    if (tid == CFDataGetTypeID()) {
        CFDataRef data = (CFDataRef)val;
        CFIndex len = CFDataGetLength(data);
        const UInt8 *bytes = len > 0 ? CFDataGetBytePtr(data) : NULL;
        lua_pushlstring(L, bytes ? (const char *)bytes : "", len > 0 ? (size_t)len : 0);
        return 1;
    }
    if (tid == CFArrayGetTypeID()) {
        CFArrayRef arr = (CFArrayRef)val;
        CFIndex count = CFArrayGetCount(arr);
        lua_createtable(L, count < INT_MAX ? (int)count : INT_MAX, 0);
        for (CFIndex i = 0; i < count; i++) {
            if (!push_cf_value(L, CFArrayGetValueAtIndex(arr, i), depth + 1)) {
                lua_settop(L, base);
                return 0;
            }
            lua_rawseti(L, -2, (lua_Integer)(i + 1));
        }
        return 1;
    }
    if (tid == CFDictionaryGetTypeID()) {
        CFDictionaryRef dict = (CFDictionaryRef)val;
        CFIndex count = CFDictionaryGetCount(dict);
        lua_createtable(L, 0, count < INT_MAX ? (int)count : INT_MAX);
        if (count == 0) return 1;
        const void **keys = malloc((size_t)count * sizeof(void *));
        const void **vals = malloc((size_t)count * sizeof(void *));
        if (!keys || !vals) {
            free(keys);
            free(vals);
            lua_settop(L, base);
            return 0;
        }
        CFDictionaryGetKeysAndValues(dict, keys, vals);
        for (CFIndex i = 0; i < count; i++) {
            if (!keys[i] || CFGetTypeID(keys[i]) != CFStringGetTypeID()) continue;
            if (!push_cf_string(L, (CFStringRef)keys[i]) ||
                !push_cf_value(L, vals[i], depth + 1)) {
                free(keys);
                free(vals);
                lua_settop(L, base);
                return 0;
            }
            lua_rawset(L, -3);
        }
        free(keys);
        free(vals);
        return 1;
    }
    lua_pushnil(L);
    return 1;
}

static int sys_plist_read(lua_State *L) {
    const char *path = luaL_checkstring(L, 1);
    FILE *f = fopen(path, "rb");
    if (!f) {
        lua_pushnil(L);
        return 1;
    }
    struct stat st;
    if (fstat(fileno(f), &st) != 0 || !S_ISREG(st.st_mode) || st.st_size <= 0) {
        fclose(f);
        lua_pushnil(L);
        return 1;
    }
    size_t size = (size_t)st.st_size;
    uint8_t *buf = malloc(size);
    if (!buf) {
        fclose(f);
        lua_pushnil(L);
        return 1;
    }
    size_t nread = fread(buf, 1, size, f);
    int io_err = ferror(f);
    fclose(f);
    if (io_err || nread == 0) {
        free(buf);
        lua_pushnil(L);
        return 1;
    }
    CFDataRef data = CFDataCreate(kCFAllocatorDefault, buf, (CFIndex)nread);
    free(buf);
    if (!data) {
        lua_pushnil(L);
        return 1;
    }
    CFPropertyListRef plist = CFPropertyListCreateWithData(
        kCFAllocatorDefault, data, kCFPropertyListImmutable, NULL, NULL);
    CFRelease(data);
    if (!plist) {
        lua_pushnil(L);
        return 1;
    }
    int top = lua_gettop(L);
    int ok = push_cf_value(L, plist, 0);
    CFRelease(plist);
    if (!ok) {
        lua_settop(L, top);
        lua_pushnil(L);
    }
    return 1;
}

struct output {
    int fd; // -1 once the program closed its end
    char *data;
    size_t len, cap;
};

static void read_ready(struct output *o) {
    if (o->len + 4096 > o->cap) o->data = realloc(o->data, o->cap = o->cap * 2 + 4096);
    ssize_t n = read(o->fd, o->data + o->len, o->cap - o->len);
    if (n > 0) {
        o->len += (size_t)n;
    } else if (n == 0 || errno != EINTR) {
        close(o->fd);
        o->fd = -1;
    }
}

// exec(program, argument...) runs the program found on PATH and returns what it printed, its exit
// status (nil when a signal ended it) and what it printed as errors.
static int sys_exec(lua_State *L) {
    int n = lua_gettop(L);
    const char **argv = lua_newuserdatauv(L, (size_t)(n + 1) * sizeof *argv, 0);
    for (int i = 0; i < n; i++) argv[i] = luaL_checkstring(L, i + 1);
    argv[n] = NULL;

    int out[2], err[2];
    if (pipe(out) != 0) return luaL_error(L, "exec: %s", strerror(errno));
    if (pipe(err) != 0) {
        close(out[0]);
        close(out[1]);
        return luaL_error(L, "exec: %s", strerror(errno));
    }
    posix_spawn_file_actions_t files;
    posix_spawn_file_actions_init(&files);
    posix_spawn_file_actions_addopen(&files, 0, "/dev/null", O_RDONLY, 0);
    posix_spawn_file_actions_adddup2(&files, out[1], 1);
    posix_spawn_file_actions_adddup2(&files, err[1], 2);
    // The program gets none of this process's other open files: a copy of a pipe's writing end
    // in a program it leaves running would keep the output from ever ending.
    posix_spawnattr_t attr;
    posix_spawnattr_init(&attr);
    posix_spawnattr_setflags(&attr, POSIX_SPAWN_CLOEXEC_DEFAULT);
    pid_t pid;
    int failed = posix_spawnp(&pid, argv[0], &files, &attr, (char *const *)argv, environ);
    posix_spawn_file_actions_destroy(&files);
    posix_spawnattr_destroy(&attr);
    close(out[1]);
    close(err[1]);
    if (failed) {
        close(out[0]);
        close(err[0]);
        lua_pushliteral(L, "");
        lua_pushinteger(L, 127);
        lua_pushfstring(L, "%s: %s", argv[0], strerror(failed));
        return 3;
    }

    struct output outputs[2] = { { .fd = out[0] }, { .fd = err[0] } };
    int status = 0;
    // Done once the program has closed its output and ended, as io.popen was. Its error output
    // may stay open in a program it left running, so that is read only as far as it has come.
    while (outputs[0].fd >= 0 || waitpid(pid, &status, WNOHANG) == 0) {
        struct pollfd ready[2] = { { outputs[0].fd, POLLIN, 0 }, { outputs[1].fd, POLLIN, 0 } };
        // Once the output has ended only the program's end is awaited, and that comes at once.
        if (poll(ready, 2, outputs[0].fd >= 0 ? -1 : 1) > 0) {
            for (int i = 0; i < 2; i++) {
                if (ready[i].revents) read_ready(&outputs[i]);
            }
        }
    }
    struct pollfd left = { outputs[1].fd, POLLIN, 0 };
    while (outputs[1].fd >= 0 && poll(&left, 1, 0) > 0) read_ready(&outputs[1]);
    for (int i = 0; i < 2; i++) {
        if (outputs[i].fd >= 0) close(outputs[i].fd);
    }
    lua_pushlstring(L, outputs[0].data, outputs[0].len);
    if (WIFEXITED(status)) {
        lua_pushinteger(L, WEXITSTATUS(status));
    } else {
        lua_pushnil(L);
    }
    lua_pushlstring(L, outputs[1].data, outputs[1].len);
    free(outputs[0].data);
    free(outputs[1].data);
    return 3;
}

static int sys_sleep(lua_State *L) {
    lua_Number ms = luaL_checknumber(L, 1);
    if (ms > 0) {
        double secs = ms / 1000.0;
        time_t whole = (time_t)secs;
        long nsec = (long)((secs - (double)whole) * 1e9);
        if (nsec < 0) nsec = 0;
        if (nsec > 999999999L) nsec = 999999999L;
        struct timespec ts = { whole, nsec };
        nanosleep(&ts, NULL);
    }
    return 0;
}

int main(int argc, char **argv) {
    lua_State *L = luaL_newstate();
    if (!L) return 1;
    luaL_openlibs(L);

    luaL_Reg sys[] = {
        { "exec", sys_exec },
        { "fs_list", sys_fs_list },
        { "fs_stat", sys_fs_stat },
        { "plist_read", sys_plist_read },
        { "sleep", sys_sleep },
        { NULL, NULL },
    };
    luaL_newlib(L, sys);
    lua_setglobal(L, "_sys");

    int status = LUA_OK;
    if (argc >= 3 && strcmp(argv[1], "-e") == 0) {
        status = luaL_dostring(L, argv[2]);
    } else if (argc >= 2) {
        status = luaL_dofile(L, argv[1]);
    }
    if (status != LUA_OK) {
        const char *msg = lua_tostring(L, -1);
        fprintf(stderr, "%s\n", msg ? msg : "lua error");
        lua_close(L);
        return 1;
    }
    lua_close(L);
    return 0;
}
