// LD_PRELOAD shim for timing X11 image viewers (used for feh by compare.py).
//
// Logs a CLOCK_REALTIME timestamp for each call that puts pixels on screen
// (XClearWindow shows the window's background pixmap, which is how feh
// presents an image) plus map/flush/sync, one per line, to $XTIME_LOG.
//
// Build: cc -O2 -shared -fPIC -o xtime.so xtime.c -ldl
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <X11/Xlib.h>

static FILE *out;

static void lg(const char *what)
{
    if (!out) {
        const char *p = getenv("XTIME_LOG");
        out = p ? fopen(p, "w") : stderr;
        if (!out)
            out = stderr;
        setvbuf(out, NULL, _IOLBF, 0);
    }
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    fprintf(out, "%ld.%09ld %s\n", (long)ts.tv_sec, ts.tv_nsec, what);
}

#define WRAP(ret, name, params, args, tag)                                                                   \
    ret name params                                                                                          \
    {                                                                                                        \
        static ret(*real) params;                                                                            \
        if (!real)                                                                                           \
            real = dlsym(RTLD_NEXT, #name);                                                                  \
        ret r = real args;                                                                                   \
        lg(tag);                                                                                             \
        return r;                                                                                            \
    }

WRAP(int, XClearWindow, (Display * d, Window w), (d, w), "clear")
WRAP(int, XClearArea, (Display * d, Window w, int x, int y, unsigned a, unsigned b, Bool e), (d, w, x, y, a, b, e),
     "cleararea")
WRAP(int, XMapWindow, (Display * d, Window w), (d, w), "map")
WRAP(int, XFlush, (Display * d), (d), "flush")
WRAP(int, XSync, (Display * d, Bool b), (d, b), "sync")
