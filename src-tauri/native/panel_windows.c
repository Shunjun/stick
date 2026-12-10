// UTF-8 BOM keeps Chinese literals intact with MSVC's default code page.
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <imm.h>
#include <stdint.h>
#include <wchar.h>
#include "panel.h"

enum { CLOSED, BROWSE, SEARCH };
enum { WATCH = 1, FILTER };
enum { PREVIOUS = 100, NEXT, UP, DOWN, CONFIRM, CANCEL, FIND };
static const UINT keys[] = { VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_RETURN, VK_ESCAPE, 'F' };
static HWND panel, edit, target, input;
static DWORD thread_id;
static WCHAR property[64];
static WNDPROC edit_proc;
static HWINEVENTHOOK foreground_hook, focus_hook;
static HFONT font;
static int mode, registered, composing, pending, count, active, first, columns;
static DWORD pending_since;
static int filter_dirty, ime_enter;
static struct { int64_t id; WCHAR preview[512]; } cards[20];

static int px(int n) {
    UINT dpi = GetDpiForWindow(panel);
    return MulDiv(n, dpi ? dpi : 96, 96);
}

static int tagged(HWND h) {
    return h && GetPropW(h, property) == (HANDLE)panel;
}

static int valid_target(void) {
    GUITHREADINFO info = {0};
    info.cbSize = sizeof(info);
    return tagged(target) && tagged(input) && GetForegroundWindow() == target &&
        GetGUIThreadInfo(thread_id, &info) && info.hwndFocus == input &&
        !(info.flags & (GUI_INMENUMODE | GUI_INMOVESIZE | GUI_POPUPMENUMODE));
}

static void unregister_keys(void) {
    while (registered) UnregisterHotKey(panel, PREVIOUS + --registered);
}

static void dismiss(void) {
    mode = CLOSED;
    pending = composing = filter_dirty = ime_enter = 0;
    unregister_keys();
    if (foreground_hook) UnhookWinEvent(foreground_hook);
    if (focus_hook) UnhookWinEvent(focus_hook);
    foreground_hook = focus_hook = NULL;
    KillTimer(panel, WATCH);
    KillTimer(panel, FILTER);
    ShowWindow(panel, SW_HIDE);
    ShowWindow(edit, SW_HIDE);
    SetWindowTextW(edit, L"");
    if (tagged(input)) RemovePropW(input, property);
    if (tagged(target)) RemovePropW(target, property);
    target = input = NULL;
    SecureZeroMemory(cards, sizeof(cards));
    count = active = first = 0;
}

static int fail(const WCHAR *message) {
    if (panel) dismiss();
    char utf8[512];
    if (WideCharToMultiByte(CP_UTF8, 0, message, -1, utf8, sizeof(utf8), NULL, NULL))
        stick_panel_error(utf8);
    MessageBoxW(NULL, message, L"Stick · 快速粘贴", MB_OK | MB_ICONWARNING | MB_TOPMOST);
    return 0;
}

static void row(void *context, int64_t id, const char *preview, size_t len) {
    (void)context;
    if (count == 20) return;
    WCHAR *out = cards[count].preview;
    // At most 511 UTF-8 bytes. Keep the truncated prefix on a character boundary.
    if (len > 511) {
        len = 511;
        while (len && ((unsigned char)preview[len] & 0xc0) == 0x80) --len;
    }
    int chars = len ? MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, preview, (int)len, out, 511) : 0;
    out[chars] = 0;
    cards[count++].id = id;
}

static void refresh(void) {
    WCHAR wide[257];
    char query[1025];
    GetWindowTextW(edit, wide, 257);
    int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, -1, query, sizeof(query), NULL, NULL);
    count = active = first = 0;
    if (!bytes || !stick_panel_query(query, bytes - 1, NULL, row)) {
        fail(L"读取历史记录失败。请打开 Stick 检查历史记录后重试。");
        return;
    }
    InvalidateRect(panel, NULL, FALSE);
}

static void move_selection(int delta) {
    if (!count || pending) return;
    active = max(0, min(count - 1, active + delta));
    first = min(first, active);
    first = max(first, active - columns + 1);
    InvalidateRect(panel, NULL, FALSE);
}

static int pressed(int vk) { return (GetAsyncKeyState(vk) & 0x8000) != 0; }
static int modified(void) {
    return pressed(VK_CONTROL) || pressed(VK_MENU) || pressed(VK_SHIFT) ||
        pressed(VK_LWIN) || pressed(VK_RWIN);
}

static void paste(void) {
    int64_t id = cards[active].id;
    pending = 0;
    if (mode == SEARCH) {
        if (GetForegroundWindow() != panel || GetFocus() != edit ||
            !tagged(target) || !tagged(input)) { dismiss(); return; }
        // Remove the foreground watcher before our intentional transition.
        if (foreground_hook) UnhookWinEvent(foreground_hook);
        foreground_hook = NULL;
        if (!SetForegroundWindow(target)) {
            fail(L"无法返回原编辑窗口。请重新选中输入框后重试。");
            return;
        }
    }
    if (!valid_target()) {
        if (mode == SEARCH) fail(L"原输入框已变更。请重新选中输入框后重试。");
        else dismiss();
        return;
    }
    if (!stick_panel_copy(id)) {
        fail(L"写入剪贴板失败。请检查记录是否仍存在，稍后再试。");
        return;
    }
    INPUT events[4] = {0};
    const WORD vk[] = { VK_CONTROL, 'V', 'V', VK_CONTROL };
    for (int i = 0; i < 4; ++i) {
        events[i].type = INPUT_KEYBOARD;
        events[i].ki.wVk = vk[i];
        events[i].ki.dwFlags = i >= 2 ? KEYEVENTF_KEYUP : 0;
    }
    if (!valid_target() || modified() || pressed('V')) { dismiss(); return; }
    UINT sent = SendInput(4, events, sizeof(INPUT));
    if (sent != 4) {
        // Only release keys that the accepted prefix pressed.
        if (sent > 0) SendInput(sent == 2 ? 2 : 1, events + (sent == 2 ? 2 : 3), sizeof(INPUT));
        fail(L"Windows 未能发送粘贴键。请确认编辑器与 Stick 权限相同，或使用 Ctrl+V 手动粘贴。");
    } else dismiss();
}

static void confirm(void) {
    if (composing || pending || modified()) return;
    if (mode == SEARCH) {
        KillTimer(panel, FILTER);
        // A pending debounce must never paste a stale selection.
        if (filter_dirty) {
            filter_dirty = 0;
            refresh();
        }
    }
    if (mode && count) {
        pending = 1;
        pending_since = GetTickCount();
    }
}

static void start_search(void) {
    if (mode != BROWSE || !valid_target()) { dismiss(); return; }
    mode = SEARCH;
    unregister_keys();
    SetWindowLongPtrW(panel, GWL_EXSTYLE, GetWindowLongPtrW(panel, GWL_EXSTYLE) & ~WS_EX_NOACTIVATE);
    ShowWindow(edit, SW_SHOWNA);
    if (!SetForegroundWindow(panel)) {
        fail(L"无法激活搜索框。请重新选中编辑器并打开快速粘贴。");
        return;
    }
    SetFocus(edit);
    InvalidateRect(panel, NULL, FALSE);
}

static void CALLBACK changed(HWINEVENTHOOK hook, DWORD event, HWND h, LONG object,
                              LONG child, DWORD thread, DWORD time) {
    (void)object; (void)child; (void)thread; (void)time;
    if (!mode) return;
    if (event == EVENT_SYSTEM_FOREGROUND && hook == foreground_hook) {
        if (h != (mode == SEARCH ? panel : target)) dismiss();
    } else if (mode == BROWSE && hook == focus_hook && (h != input || !valid_target())) dismiss();
}

static int has_composition(HWND h) {
    if (composing) return 1;
    HIMC imc = ImmGetContext(h);
    if (!imc) return 0;
    int active_composition = ImmGetCompositionStringW(imc, GCS_COMPSTR, NULL, 0) > 0;
    ImmReleaseContext(h, imc);
    return active_composition;
}

static LRESULT CALLBACK edit_handler(HWND h, UINT msg, WPARAM w, LPARAM l) {
    if (msg == WM_IME_STARTCOMPOSITION) composing = 1;
    if (msg == WM_KEYUP && w == VK_RETURN) ime_enter = 0;
    if (msg == WM_KEYDOWN && !has_composition(h) && !modified()) {
        if (w == VK_RETURN || w == VK_ESCAPE || w == VK_UP || w == VK_DOWN) {
            if (!(l & (1L << 30))) {
                if (w == VK_RETURN) { if (!ime_enter) confirm(); }
                else if (w == VK_ESCAPE) {
                    if (GetForegroundWindow() == panel && tagged(target)) SetForegroundWindow(target);
                    dismiss();
                } else move_selection(w == VK_UP ? -1 : 1);
            }
            return 0;
        }
    }
    if (msg == WM_CHAR && (w == VK_RETURN || w == VK_ESCAPE) && !composing) return 0;
    LRESULT result = CallWindowProcW(edit_proc, h, msg, w, l);
    if (msg == WM_IME_ENDCOMPOSITION) {
        composing = 0;
        ime_enter = pressed(VK_RETURN);
        if (mode == SEARCH) SetTimer(panel, FILTER, 120, NULL);
    }
    return result;
}

static RECT card_rect(int index) {
    RECT r;
    GetClientRect(panel, &r);
    int width = (r.right - px(12)) / columns;
    r.left = px(8) + index * width;
    r.right = r.left + width - px(5);
    r.top = px(44);
    r.bottom -= px(8);
    return r;
}

static void layout(void) {
    RECT r;
    GetClientRect(panel, &r);
    columns = max(1, min(5, (r.right - px(12)) / max(1, px(150))));
    first = max(first, active - columns + 1);
    if (edit) MoveWindow(edit, px(8), px(7), max(1,r.right - px(16)), px(30), TRUE);
}

static void paint(void) {
    PAINTSTRUCT ps;
    HDC dc = BeginPaint(panel, &ps);
    RECT r;
    GetClientRect(panel, &r);
    FillRect(dc, &r, GetSysColorBrush(COLOR_BTNFACE));
    HGDIOBJ old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, GetSysColor(COLOR_BTNTEXT));
    if (mode == BROWSE) {
        RECT search = { px(12), 0, r.right, px(42) };
        DrawTextW(dc, L"搜索历史记录 (Ctrl+F)     ← → 选择     Enter 粘贴     Esc 取消", -1,
                  &search, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
    if (!count) {
        RECT empty = { px(14), px(44), r.right, r.bottom };
        DrawTextW(dc, L"没有匹配的记录", -1, &empty, DT_NOPREFIX);
    }
    for (int i = 0; i < columns && first + i < count; ++i) {
        RECT card = card_rect(i);
        int selected = first + i == active;
        FillRect(dc, &card, GetSysColorBrush(selected ? COLOR_HIGHLIGHT : COLOR_WINDOW));
        SetTextColor(dc, GetSysColor(selected ? COLOR_HIGHLIGHTTEXT : COLOR_WINDOWTEXT));
        InflateRect(&card, -px(8), -px(6));
        DrawTextW(dc, cards[first+i].preview, -1, &card, DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX | DT_EDITCONTROL);
    }
    SelectObject(dc, old);
    EndPaint(panel, &ps);
}

static void update_font(void) {
    HFONT replacement = CreateFontW(-px(16), 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
        DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
        DEFAULT_PITCH, L"Microsoft YaHei UI");
    if (replacement) {
        SendMessageW(edit, WM_SETFONT, (WPARAM)replacement, TRUE);
        if (font) DeleteObject(font);
        font = replacement;
    }
}

static int position(void) {
    MONITORINFO monitor = {0};
    monitor.cbSize = sizeof(monitor);
    if (!GetMonitorInfoW(MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST), &monitor)) return 0;
    RECT r = monitor.rcWork;
    int w = min(px(1000), max(1, r.right - r.left - px(16)));
    int h = min(px(132), max(1, r.bottom - r.top - px(16)));
    return SetWindowPos(panel, HWND_TOPMOST, (r.left + r.right - w) / 2,
        r.bottom - px(8) - h, w, h, SWP_NOACTIVATE);
}

static LRESULT CALLBACK panel_handler(HWND h, UINT msg, WPARAM w, LPARAM l) {
    switch (msg) {
        case WM_MOUSEACTIVATE:
            if (mode == BROWSE) return MA_NOACTIVATE;
            break;
        case WM_LBUTTONDOWN:
        case WM_LBUTTONDBLCLK: {
            if (!mode || pending || composing) return 0;
            POINT point = { (short)LOWORD(l), (short)HIWORD(l) };
            if (point.y < px(42) && mode == BROWSE) { start_search(); return 0; }
            for (int i = 0; i < columns && first + i < count; ++i) {
                RECT card = card_rect(i);
                if (PtInRect(&card, point)) {
                    active = first + i;
                    InvalidateRect(panel, NULL, FALSE);
                    if (msg == WM_LBUTTONDBLCLK) confirm();
                    break;
                }
            }
            return 0;
        }
        case WM_COMMAND:
            if (mode == SEARCH && (HWND)l == edit && HIWORD(w) == EN_CHANGE) {
                filter_dirty = 1;
                pending = 0;
                SetTimer(panel, FILTER, 120, NULL);
            }
            return 0;
        case WM_TIMER:
            if (!mode) return 0;
            if (w == FILTER) {
                KillTimer(panel, FILTER);
                if (mode == SEARCH && !composing && filter_dirty) {
                    filter_dirty = 0;
                    refresh();
                }
            } else if (w == WATCH) {
                if (!pressed(VK_RETURN)) ime_enter = 0;
                if ((mode == BROWSE && !valid_target()) ||
                    (mode == SEARCH && (GetForegroundWindow() != panel || !tagged(input) || !tagged(target)))) dismiss();
                else if (pending) {
                    if (modified() || GetTickCount() - pending_since > 2000) pending = 0;
                    else if (!pressed(VK_RETURN)) paste();
                }
            }
            return 0;
        case WM_HOTKEY:
            if (mode != BROWSE) return 0;
            if (!valid_target()) { dismiss(); return 0; }
            if (w == FIND) start_search();
            else if (w == CANCEL) dismiss();
            else if (w == CONFIRM) confirm();
            else if (w >= PREVIOUS && w <= DOWN) move_selection(w == PREVIOUS || w == UP ? -1 : 1);
            return 0;
        case WM_PAINT: paint(); return 0;
        case WM_ERASEBKGND: return 1;
        case WM_SIZE: if (panel) layout(); return 0;
        case WM_DPICHANGED:
            if (edit) update_font();
            if (mode) position();
            return 0;
        case WM_DISPLAYCHANGE:
        case WM_SETTINGCHANGE:
            if (mode) position();
            break;
        case WM_CLOSE: dismiss(); return 0;
    }
    return DefWindowProcW(h, msg, w, l);
}

static int initialize(void) {
    if (edit) return 1;
    HINSTANCE module = GetModuleHandleW(NULL);
    WNDCLASSW cls = {0};
    cls.hInstance = module;
    cls.lpszClassName = L"StickQuickPastePanel";
    cls.lpfnWndProc = panel_handler;
    cls.style = CS_DBLCLKS;
    cls.hCursor = LoadCursorW(NULL, MAKEINTRESOURCEW(32512));
    if (!RegisterClassW(&cls) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return 0;
    if (!panel) panel = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        cls.lpszClassName, L"Stick 快速粘贴", WS_POPUP | WS_CLIPCHILDREN,
        0, 0, 1, 1, NULL, NULL, module, NULL);
    if (!panel) return 0;
    edit = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", L"", WS_CHILD | ES_AUTOHSCROLL,
        0, 0, 1, 1, panel, NULL, module, NULL);
    if (!edit) return 0;
    SendMessageW(edit, EM_SETLIMITTEXT, 256, 0);
    edit_proc = (WNDPROC)SetWindowLongPtrW(edit, GWLP_WNDPROC, (LONG_PTR)edit_handler);
    if (!edit_proc) { DestroyWindow(edit); edit = NULL; return 0; }
    swprintf(property, 64, L"Stick.QuickPaste.%lu.Target", (unsigned long)GetCurrentProcessId());
    update_font();
    return 1;
}

int stick_panel_toggle(void) {
    if (mode) {
        if (mode == SEARCH && GetForegroundWindow() == panel && tagged(target)) SetForegroundWindow(target);
        dismiss();
        return 1;
    }
    if (!initialize()) return fail(L"无法创建快速粘贴窗口。请重新启动 Stick。");
    target = GetForegroundWindow();
    DWORD pid = 0;
    thread_id = target ? GetWindowThreadProcessId(target, &pid) : 0;
    GUITHREADINFO info = {0};
    info.cbSize = sizeof(info);
    if (!thread_id || !GetGUIThreadInfo(thread_id, &info) || !(input = info.hwndFocus) ||
        (target != input && !IsChild(target, input)))
        return fail(L"找不到当前输入框。请先点击编辑器，再打开快速粘贴。");
    // Window properties disappear on destruction, including before HWND reuse.
    if (!SetPropW(target, property, (HANDLE)panel) || !SetPropW(input, property, (HANDLE)panel))
        return fail(L"无法访问编辑窗口。请确认编辑器与 Stick 使用相同权限。");
    if (!valid_target()) { dismiss(); return 1; }
    mode = BROWSE;
    SetWindowLongPtrW(panel, GWL_EXSTYLE, GetWindowLongPtrW(panel, GWL_EXSTYLE) | WS_EX_NOACTIVATE);
    foreground_hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, NULL,
        changed, 0, 0, WINEVENT_OUTOFCONTEXT);
    focus_hook = SetWinEventHook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, NULL,
        changed, pid, thread_id, WINEVENT_OUTOFCONTEXT);
    if (!foreground_hook || !focus_hook || !SetTimer(panel, WATCH, 35, NULL))
        return fail(L"无法监测编辑窗口。请关闭面板后重试。");
    for (; registered < (int)(sizeof(keys)/sizeof(keys[0])); ++registered) {
        UINT mods = MOD_NOREPEAT | (registered + PREVIOUS == FIND ? MOD_CONTROL : 0);
        if (!RegisterHotKey(panel, PREVIOUS + registered, mods, keys[registered])) {
            static const WCHAR *names[] = { L"←", L"→", L"↑", L"↓", L"Enter", L"Esc", L"Ctrl+F" };
            WCHAR message[128];
            swprintf(message, 128, L"无法注册快捷键 %ls。请关闭占用该键的程序后重试。", names[registered]);
            return fail(message);
        }
    }
    refresh();
    if (!mode) return 0;
    if (!position()) return fail(L"无法定位面板。请检查显示器设置后重试。");
    layout();
    if (!valid_target()) { dismiss(); return 1; }
    ShowWindow(panel, SW_SHOWNOACTIVATE);
    return 1;
}
