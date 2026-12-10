// Interactive Windows desktop required. Build alongside ../panel_windows.c,
// linking user32, gdi32 and imm32, then run the executable in the foreground.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <assert.h>
#include <string.h>
#include "../panel.h"

static char last_query[1025];
static int copies;
int stick_panel_query(const char *query, size_t len, void *ctx, StickPanelRow row) {
    assert(len < sizeof(last_query));
    memcpy(last_query, query, len);
    last_query[len] = 0;
    row(ctx, 1, "first", 5);
    row(ctx, 2, "second", 6);
    return 1;
}
int stick_panel_copy(int64_t id) {
    assert(id == 2);
    ++copies;
    return 1;
}
void stick_panel_error(const char *message) { (void)message; assert(0); }

static void pump(DWORD ms) {
    DWORD start = GetTickCount();
    do {
        MSG msg;
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Sleep(2);
    } while (GetTickCount() - start < ms);
}

static void key(WORD key, int ctrl) {
    INPUT events[4] = {0};
    const WORD keys[4] = {VK_CONTROL, key, key, VK_CONTROL};
    for (int i = 0; i < 4; ++i) {
        events[i].type = INPUT_KEYBOARD;
        events[i].ki.wVk = keys[i];
        events[i].ki.dwFlags = i >= 2 ? KEYEVENTF_KEYUP : 0;
    }
    UINT n = ctrl ? 4 : 2;
    assert(SendInput(n, events + (ctrl ? 0 : 1), sizeof(INPUT)) == n);
    pump(150);
}

int main(void) {
    HINSTANCE module = GetModuleHandleW(NULL);
    HWND editor = CreateWindowExW(0, L"STATIC", L"Stick panel test", WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, 500, 300, NULL, NULL, module, NULL);
    HWND field = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE,
        4, 4, 200, 30, editor, NULL, module, NULL);
    HWND other = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE,
        4, 44, 200, 30, editor, NULL, module, NULL);
    ShowWindow(editor, SW_SHOW);
    assert(SetForegroundWindow(editor));
    SetFocus(field);
    assert(stick_panel_toggle());
    HWND popup = FindWindowW(L"StickQuickPastePanel", NULL);
    assert(IsWindowVisible(popup) && GetForegroundWindow() == editor && GetFocus() == field);
    key('F', 1);
    HWND search = GetFocus();
    assert(GetForegroundWindow() == popup && IsChild(popup, search));
    SetWindowTextW(search, L"query");
    pump(220);
    assert(strcmp(last_query, "query") == 0);
    key(VK_DOWN, 0);
    key(VK_RETURN, 0);
    assert(copies == 1 && !IsWindowVisible(popup) && GetFocus() == field);
    assert(stick_panel_toggle());
    SetFocus(other);
    pump(100);
    assert(!IsWindowVisible(popup) && copies == 1);
    assert(stick_panel_toggle());
    key(VK_ESCAPE, 0);
    assert(!IsWindowVisible(popup));
    assert(RegisterHotKey(editor, 1, 0, VK_RETURN));
    UnregisterHotKey(editor, 1);
    DestroyWindow(editor);
    return 0;
}
