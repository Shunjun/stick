// Run in an isolated desktop. This test takes clipboard ownership.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <assert.h>
#include "../clip.h"

int stick_watch(void);
int stick_write(const char *, size_t);
void stick_baseline(uint64_t revision) {}
int stick_changed(uint64_t revision) {
    return 0;
}
void stick_observed(const char *text, size_t bytes, const char *source) {}
void stick_observed_image(const char *source, uint64_t revision) {}
void stick_clip_error(void) {
    assert(0);
}
static int reads;
int stick_render(int64_t id, int rgba, void *context, StickRender render) {
    const unsigned char data[] = {21, 44, 115, 255};
    ++reads;
    assert(id == 42);
    return render(context, data, 4, rgba ? 1 : 0, rgba ? 1 : 0);
}
int main(void) {
    assert(stick_watch());
    assert(stick_offer(42));
    UINT png = RegisterClipboardFormatW(L"PNG");
    assert(stick_offer_current() == 42 && !reads);
    assert(IsClipboardFormatAvailable(png) && IsClipboardFormatAvailable(CF_DIBV5));
    assert(OpenClipboard(NULL));
    HANDLE handle = GetClipboardData(png);
    assert(handle && reads == 1 && !memcmp(GlobalLock(handle), "\x15\x2c\x73\xff", 4));
    GlobalUnlock(handle);
    handle = GetClipboardData(CF_DIBV5);
    assert(handle && reads == 2);
    BITMAPV5HEADER *header = GlobalLock(handle);
    assert(header && header->bV5Width == 1 && header->bV5BitCount == 32);
    assert(!memcmp(header + 1, "\x73\x2c\x15\xff", 4));
    GlobalUnlock(handle);
    CloseClipboard();
    assert(stick_write("new", 3));
    stick_retry(42);
    assert(!stick_offer_current() && !IsClipboardFormatAvailable(png));
    return 0;
}
