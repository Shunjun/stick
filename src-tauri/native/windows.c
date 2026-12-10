#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0600
#include <windows.h>
#include <string.h>
#include "clip.h"
static HWND window;
static int retries;

static void observe(void) {
    if (!IsClipboardFormatAvailable(CF_UNICODETEXT)) return;
    if (!OpenClipboard(window)) {
        if (++retries <= 8) SetTimer(window, 1, 25, NULL);
        else stick_clip_error();
        return;
    }
    DWORD revision = GetClipboardSequenceNumber();
    HANDLE data = stick_changed(revision) && GetClipboardOwner() != window
        ? GetClipboardData(CF_UNICODETEXT) : NULL;
    char *text = NULL;
    int bytes = 0, failed = 0;
    if (data) {
        size_t count = GlobalSize(data) / sizeof(WCHAR);
        const WCHAR *wide = GlobalLock(data);
        if (wide) {
            size_t n = 0;
            while (n < count && n <= STICK_LIMIT && wide[n]) ++n;
            bytes = n <= STICK_LIMIT
                ? WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)n, NULL, 0, NULL, NULL) : -1;
            if (bytes > 0 && bytes <= STICK_LIMIT) {
                text = HeapAlloc(GetProcessHeap(), 0, bytes);
                if (!text || !WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)n, text, bytes, NULL, NULL))
                    failed = 1;
            } else if (n) failed = 1;
            GlobalUnlock(data);
        } else failed = 1;
        stick_baseline(GetClipboardSequenceNumber());
    }
    CloseClipboard();
    if (failed) stick_clip_error();
    else if (text) stick_observed(text, bytes);
    if (text) HeapFree(GetProcessHeap(), 0, text);
}
static LRESULT CALLBACK handler(HWND h, UINT msg, WPARAM w, LPARAM l) {
    if (msg == WM_CLIPBOARDUPDATE) { retries=0; observe(); return 0; }
    if (msg == WM_TIMER) { KillTimer(h,1); observe(); return 0; }
    return DefWindowProcW(h,msg,w,l);
}
int stick_watch(void) {
    WNDCLASSW cls = {0};
    cls.lpfnWndProc = handler;
    cls.hInstance = GetModuleHandleW(NULL);
    cls.lpszClassName = L"StickClipboardListener";
    if (!RegisterClassW(&cls)) return 0;
    window = CreateWindowExW(0,cls.lpszClassName,L"",0,0,0,0,0,HWND_MESSAGE,NULL,cls.hInstance,NULL);
    if (!window || !AddClipboardFormatListener(window)) return 0;
    stick_baseline(GetClipboardSequenceNumber());
    return 1;
}
int stick_write(const char *text, size_t length) {
    if (memchr(text, 0, length)) return 0;
    int n = MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,text,(int)length,NULL,0);
    if (!n) return 0;
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE,(n+1)*sizeof(WCHAR));
    if (!data) return 0;
    WCHAR *wide = GlobalLock(data);
    if (!wide) { GlobalFree(data); return 0; }
    MultiByteToWideChar(CP_UTF8,0,text,(int)length,wide,n);
    wide[n]=0;
    GlobalUnlock(data);
    if (!OpenClipboard(window)) { GlobalFree(data); return 0; }
    int ok = EmptyClipboard() && SetClipboardData(CF_UNICODETEXT,data);
    if (ok) stick_baseline(GetClipboardSequenceNumber());
    CloseClipboard();
    if (!ok) GlobalFree(data);
    return ok;
}
