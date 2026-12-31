// Interactive Windows desktop required. Build alongside ../panel_windows.c,
// linking user32, gdi32 and imm32, then run the executable in the foreground.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "../panel.h"

static char last_query[1025];
static int copies, deleted, last_kind, edge, last_offset, settings_opened, field_clicks;
int stick_panel_edge(void) {
    return edge;
}
static WNDPROC base_editor;
static HWND editor_field;
// A bare STATIC does not restore focus to any input on activation. Model a
// document editor that returns focus to its field after the search loses focus.
static LRESULT CALLBACK editor_proc(HWND h, UINT msg, WPARAM w, LPARAM l) {
    if (msg == WM_SETFOCUS && editor_field) {
        SetFocus(editor_field);
        return 0;
    }
    return CallWindowProcW(base_editor, h, msg, w, l);
}
int stick_panel_query(const char *query, size_t len, int kind, int offset, void *ctx, StickPanelRow row,
                      int *total) {
    assert(len < sizeof(last_query));
    memcpy(last_query, query, len);
    last_query[len] = 0;
    last_kind = kind;
    last_offset = offset;
    *total = edge ? 23 : 2;
    StickCard card = {1, ST_TEXT, "first", "Stick", "", "now", NULL, 0, 0, NULL};
    for (int i = 0; i < min(*total - offset, 20); ++i) {
        card.id = offset + i + 1;
        row(ctx, &card);
    }
    return 1;
}
int stick_panel_delete(int64_t id) {
    assert(id == 2);
    ++deleted;
    return 1;
}
void stick_panel_settings(void) {
    ++settings_opened;
}
int stick_panel_copy(int64_t id) {
    assert(id == 2);
    ++copies;
    return 1;
}
void stick_panel_error(const char *message) {
    fprintf(stderr, "%s\n", message);
    assert(0);
}

static void pump(DWORD ms) {
    DWORD start = GetTickCount();
    do {
        MSG msg;
        while (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) {
            if (msg.hwnd == editor_field && msg.message == WM_LBUTTONDOWN) field_clicks++;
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

static void click(HWND window, LONG x, LONG y) {
    POINT p = {x, y};
    assert(ClientToScreen(window, &p) && WindowFromPoint(p) == window);
    assert(SetCursorPos(p.x, p.y));
    INPUT events[2] = {0};
    events[0].type = events[1].type = INPUT_MOUSE;
    events[0].mi.dwFlags = MOUSEEVENTF_LEFTDOWN;
    events[1].mi.dwFlags = MOUSEEVENTF_LEFTUP;
    assert(SendInput(2, events, sizeof(INPUT)) == 2);
    pump(120);
}

int main(void) {
    HINSTANCE module = GetModuleHandleW(NULL);
    HWND editor = CreateWindowExW(0, L"STATIC", L"Stick panel test", WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, 500, 300, NULL, NULL, module, NULL);
    HWND field = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE,
        4, 4, 200, 30, editor, NULL, module, NULL);
    HWND other = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE,
        4, 44, 200, 30, editor, NULL, module, NULL);
    editor_field = field;
    base_editor = (WNDPROC)SetWindowLongPtrW(editor, GWLP_WNDPROC, (LONG_PTR)editor_proc);
    ShowWindow(editor, SW_SHOW);
    assert(SetForegroundWindow(editor));
    SetFocus(field);
    assert(stick_panel_toggle());
    HWND popup = FindWindowW(L"StickQuickPastePanel", NULL);
    assert(IsWindowVisible(popup) && GetForegroundWindow() == editor && GetFocus() == field);
    // Keep focus on the very same control. A focus hook alone misses this.
    click(popup, 32, 90);
    assert(IsWindowVisible(popup) && GetFocus() == field);
    click(field, 12, 10);
    assert(!IsWindowVisible(popup) && GetFocus() == field && field_clicks == 1 && !copies);
    assert(stick_panel_toggle());
    key(VK_TAB, 0);
    key(VK_BACK, 1);
    assert(deleted == 1 && GetFocus() == field);
    RECT bounds;
    GetClientRect(popup, &bounds);
    int scale = GetDpiForWindow(popup);
    if (bounds.right > MulDiv(750, scale, 96)) {
        SendMessageW(popup, WM_LBUTTONDOWN, 0, MAKELPARAM(MulDiv(530, scale, 96), MulDiv(28, scale, 96)));
        assert(last_kind == ST_COLOR && GetFocus() == field);
        SendMessageW(popup, WM_LBUTTONDOWN, 0, MAKELPARAM(MulDiv(310, scale, 96), MulDiv(28, scale, 96)));
        assert(last_kind == ST_ALL);
    }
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
    RECT work;
    assert(SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0));
    for (edge = 1; edge <= 3; edge++) {
        assert(stick_panel_toggle());
        pump(80);
        GetWindowRect(popup, &bounds);
        if (edge == 1) assert(bounds.top - work.top < 50);
        if (edge == 2)
            assert(bounds.left - work.left < 50 && bounds.right - bounds.left < bounds.bottom - bounds.top);
        if (edge == 3)
            assert(work.right - bounds.right < 50 && bounds.right - bounds.left < bounds.bottom - bounds.top);
        // The small thumb moves within the existing margin, even while
        // the panel is not active. Dragging past its end must clamp.
        RECT client;
        GetClientRect(popup, &client);
        int x = edge == 1 ? MulDiv(23, scale, 96) : client.right - MulDiv(9, scale, 96);
        int y = edge == 1 ? client.bottom - MulDiv(41, scale, 96) : MulDiv(104, scale, 96);
        SendMessageW(popup, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(x, y));
        assert(GetCapture() == popup);
        SendMessageW(popup, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(client.right, client.bottom));
        SendMessageW(popup, WM_LBUTTONUP, 0, MAKELPARAM(client.right, client.bottom));
        assert(!GetCapture() && IsWindowVisible(popup));
        RECT after;
        GetWindowRect(popup, &after);
        assert(EqualRect(&bounds, &after));
        key(VK_NEXT, 0);
        assert(last_offset == 20);
        key(VK_PRIOR, 0);
        assert(last_offset == 0);
        key(VK_ESCAPE, 0);
    }
    // Opening from the tray with no focused field must still expose history and settings.
    SetFocus(NULL);
    assert(stick_panel_toggle());
    pump(80);
    assert(IsWindowVisible(popup));
    GetClientRect(popup, &bounds);
    SendMessageW(popup, WM_LBUTTONDOWN, 0,
                 MAKELPARAM(bounds.right - MulDiv(30, scale, 96), MulDiv(28, scale, 96)));
    assert(!IsWindowVisible(popup) && copies == 1 && settings_opened == 1);
    assert(RegisterHotKey(editor, 1, 0, VK_RETURN));
    UnregisterHotKey(editor, 1);
    DestroyWindow(editor);
    return 0;
}
