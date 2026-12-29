#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0600
#include <windows.h>
#include <string.h>
#include "clip.h"
static HWND window;
static int retries;

uint64_t stick_revision(void) {
    return GetClipboardSequenceNumber();
}

int stick_source_icon(unsigned char *rgba) {
    HWND window = GetForegroundWindow(), owner = GetClipboardOwner();
    if (!window) return 0;
    if (owner) {
        DWORD pid = 0, source = 0;
        GetWindowThreadProcessId(window, &pid);
        GetWindowThreadProcessId(owner, &source);
        if (pid != source) return 0;
    }
    // Only use an existing window class icon. No messages to another app
    // and no loading resources from paths provided by clipboard contents.
    HICON icon = (HICON)GetClassLongPtrW(window, GCLP_HICON);
    if (!icon) icon = (HICON)GetClassLongPtrW(window, GCLP_HICONSM);
    if (!icon) return 0;
    HDC dc = CreateCompatibleDC(NULL);
    if (!dc) return 0;
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = 32;
    bi.bmiHeader.biHeight = -32;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    void *bits = NULL;
    HBITMAP bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
    int ok = 0;
    if (bmp) {
        HGDIOBJ old = SelectObject(dc, bmp);
        PatBlt(dc, 0, 0, 32, 32, WHITENESS);
        ok = DrawIconEx(dc, 0, 0, icon, 32, 32, 0, NULL, DI_NORMAL);
        GdiFlush();
        if (ok) {
            const unsigned char *bgra = bits;
            for (int i = 0; i < 32 * 32 * 4; i += 4) {
                rgba[i] = bgra[i + 2];
                rgba[i + 1] = bgra[i + 1];
                rgba[i + 2] = bgra[i];
                rgba[i + 3] = 255;
            }
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
    }
    DeleteDC(dc);
    return ok;
}

static void source_name(char *out, int capacity) {
    DWORD pid = 0;
    HWND owner = GetClipboardOwner();
    GetWindowThreadProcessId(owner ? owner : GetForegroundWindow(), &pid);
    HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) return;
    WCHAR path[MAX_PATH];
    DWORD size = MAX_PATH;
    if (QueryFullProcessImageNameW(process, 0, path, &size)) {
        WCHAR *name = wcsrchr(path, L'\\');
        name = name ? name + 1 : path;
        WCHAR *ext = wcsrchr(name, L'.');
        if (ext) *ext = 0;
        if (!WideCharToMultiByte(CP_UTF8, 0, name, -1, out, capacity, NULL, NULL)) out[0] = 0;
    }
    CloseHandle(process);
}

static void observe(void) {
    int plain = IsClipboardFormatAvailable(CF_UNICODETEXT);
    if (!plain && !IsClipboardFormatAvailable(CF_DIB) && !IsClipboardFormatAvailable(CF_DIBV5) &&
        !IsClipboardFormatAvailable(RegisterClipboardFormatW(L"PNG")))
        return;
    if (!OpenClipboard(window)) {
        if (++retries <= 8) SetTimer(window, 1, 25, NULL);
        else stick_clip_error();
        return;
    }
    DWORD revision = GetClipboardSequenceNumber();
    if (!stick_changed(revision) || GetClipboardOwner() == window) {
        CloseClipboard();
        return;
    }
    char source[512] = {0};
    source_name(source, sizeof(source));
    if (!plain) {
        CloseClipboard();
        stick_observed_image(source, revision);
        return;
    }
    HANDLE data = GetClipboardData(CF_UNICODETEXT);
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
    else if (text)
        stick_observed(text, bytes, source);
    if (text) HeapFree(GetProcessHeap(), 0, text);
}
static int64_t offered;
static HWND notice;
static UINT png_format;
int64_t stick_offer_current(void) {
    return window && GetClipboardOwner() == window ? offered : 0;
}
int stick_offer(int64_t id) {
    if (!window || !OpenClipboard(window)) return 0;
    int ok = EmptyClipboard();
    if (ok) {
        offered = id;
        png_format = RegisterClipboardFormatW(L"PNG");
        // NULL advertises the formats. The first reader asks us for the pixels.
        if (png_format) SetClipboardData(png_format, NULL);
        SetClipboardData(CF_DIBV5, NULL);
        SetClipboardData(CF_DIB, NULL);
        ok = IsClipboardFormatAvailable(CF_DIBV5);
        stick_baseline(GetClipboardSequenceNumber());
    }
    CloseClipboard();
    return ok;
}
void stick_retry(int64_t id) {
    // An unanswered WM_RENDERFORMAT stays pending until a reader retries.
    (void)id;
}
void stick_notice(const char *message) {
    WCHAR wide[512];
    if (!MultiByteToWideChar(CP_UTF8, 0, message, -1, wide, 512)) return;
    MONITORINFO m = {0};
    m.cbSize = sizeof(m);
    if (!GetMonitorInfoW(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST), &m)) return;
    if (notice) DestroyWindow(notice);
    notice = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, L"STATIC", wide,
                             WS_POPUP | SS_CENTER | SS_CENTERIMAGE | SS_NOPREFIX,
                             (m.rcWork.left + m.rcWork.right) / 2 - 200, m.rcWork.bottom - 84, 400, 48, NULL,
                             NULL, GetModuleHandleW(NULL), NULL);
    if (notice) {
        ShowWindow(notice, SW_SHOWNOACTIVATE);
        SetTimer(window, 2, 2600, NULL);
    }
}
typedef struct {
    UINT format;
    int64_t id;
    HWND foreground;
    GUITHREADINFO focus;
} Request;
static int provide_image(void *context, const unsigned char *data, size_t size, unsigned w, unsigned h) {
    Request *req = context;
    UINT fmt = req->format;
    int dib = fmt != png_format;
    if (dib && (!w || !h || (size_t)w * h * 4 != size)) return 0;
    size_t header = !dib ? 0 : fmt == CF_DIBV5 ? sizeof(BITMAPV5HEADER) : sizeof(BITMAPINFOHEADER);
    HGLOBAL block = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, header + size);
    if (!block) return 0;
    unsigned char *out = GlobalLock(block);
    if (!out) {
        GlobalFree(block);
        return 0;
    }
    if (!dib)
        memcpy(out, data, size);
    else {
        BITMAPINFOHEADER *bi = (BITMAPINFOHEADER *)out;
        bi->biSize = (DWORD)header;
        bi->biWidth = (LONG)w;
        bi->biHeight = -(LONG)h;
        bi->biPlanes = 1;
        bi->biBitCount = 32;
        bi->biSizeImage = (DWORD)size;
        if (fmt == CF_DIBV5) {
            BITMAPV5HEADER *v = (BITMAPV5HEADER *)out;
            v->bV5Compression = BI_BITFIELDS;
            v->bV5RedMask = 0xff0000;
            v->bV5GreenMask = 0xff00;
            v->bV5BlueMask = 0xff;
            v->bV5AlphaMask = 0xff000000;
            v->bV5CSType = 0x73524742 /* LCS_sRGB */;
            v->bV5Intent = LCS_GM_IMAGES;
        }
        out += header;
        for (size_t i = 0; i < size; i += 4) {
            out[i] = data[i + 2];
            out[i + 1] = data[i + 1];
            out[i + 2] = data[i];
            out[i + 3] = data[i + 3];
        }
    }
    GlobalUnlock(block);
    GUITHREADINFO now = {0};
    now.cbSize = sizeof(now);
    GetGUIThreadInfo(0, &now);
    if (req->id == stick_offer_current() && req->foreground == GetForegroundWindow() &&
        req->focus.hwndFocus == now.hwndFocus && req->focus.hwndCaret == now.hwndCaret &&
        EqualRect(&req->focus.rcCaret, &now.rcCaret) && SetClipboardData(fmt, block))
        return 1;
    GlobalFree(block);
    return 0;
}

static LRESULT CALLBACK handler(HWND h, UINT msg, WPARAM w, LPARAM l) {
    if (msg == WM_DESTROYCLIPBOARD) {
        offered = 0;
        return 0;
    }
    if (msg == WM_RENDERFORMAT && offered && (w == png_format || w == CF_DIBV5 || w == CF_DIB)) {
        // The requesting application already has the clipboard open.
        Request req = {0};
        req.id = offered;
        req.format = (UINT)w;
        req.foreground = GetForegroundWindow();
        req.focus.cbSize = sizeof(req.focus);
        GetGUIThreadInfo(0, &req.focus);
        stick_render(req.id, w != png_format, &req, provide_image);
        return 0;
    }
    if (msg == WM_TIMER && w == 2) {
        KillTimer(h, 2);
        if (notice) DestroyWindow(notice);
        notice = NULL;
        return 0;
    }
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
