// UTF-8 BOM keeps Chinese literals intact with MSVC's default code page.
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <imm.h>
#include <stdint.h>
#include <stdlib.h>
#include <wchar.h>
#include "panel.h"

enum { CLOSED, BROWSE, SEARCH };
enum { WATCH = 1, FILTER };
enum { OUTSIDE_CLICK = WM_APP + 1 };
enum { PREVIOUS = 100, NEXT, UP, DOWN, CONFIRM, CANCEL, FIND, ADVANCE, REMOVE_CARD, PAGE_UP, PAGE_DOWN };
static const UINT keys[] = {VK_LEFT, VK_RIGHT, VK_UP,   VK_DOWN,  VK_RETURN, VK_ESCAPE,
                            'F',     VK_TAB,   VK_BACK, VK_PRIOR, VK_NEXT};
static HWND panel, edit, target, input;
static int access_denied;
static DWORD thread_id;
static WCHAR property[64];
static WNDPROC edit_proc;
static HWINEVENTHOOK foreground_hook, focus_hook;
static HHOOK click_hook;
static int dragging, grab_offset;
static HFONT font, label_font, bold_font;
static int filter, total, offset, edge;
static int side(void) {
    return edge >= ST_LEFT;
}
static const WCHAR *labels[] = {L"全部", L"文本", L"链接", L"图片", L"颜色"};
static int mode, registered, composing, pending, count, active, first, columns;
static DWORD pending_since;
static int filter_dirty, ime_enter;
typedef struct {
    int64_t id;
    int kind, width, height;
    WCHAR preview[256], source[128], detail[320], age[32];
    DWORD *pixels;
    DWORD icon[32 * 32];
    int has_icon;
} Card;
static Card cards[20];
static void clear_cards(void) {
    for (int i = 0; i < count; ++i)
        free(cards[i].pixels);
    SecureZeroMemory(cards, sizeof(cards));
    count = active = first = 0;
}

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
    if (click_hook) UnhookWindowsHookEx(click_hook);
    click_hook = NULL;
    if (GetCapture() == panel) ReleaseCapture();
    dragging = 0;
    access_denied = 0;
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
    clear_cards();
    filter = offset = 0;
}

// Browsing intentionally leaves the editor focused. A click in the same
// field can therefore escape both foreground and focus change notifications.
static LRESULT CALLBACK outside_click(int code, WPARAM msg, LPARAM data) {
    if (code == HC_ACTION && (msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN ||
                              msg == WM_MBUTTONDOWN || msg == WM_XBUTTONDOWN)) {
        RECT bounds;
        if (GetWindowRect(panel, &bounds) && !PtInRect(&bounds, ((MSLLHOOKSTRUCT *)data)->pt))
            PostMessageW(panel, OUTSIDE_CLICK, (WPARAM)click_hook, 0);
    }
    return CallNextHookEx(NULL, code, msg, data);
}

static void show_panel(void) {
    ShowWindow(panel, SW_SHOWNOACTIVATE);
    // If the hook is unavailable, normal focus-based dismissal still works.
    click_hook = SetWindowsHookExW(WH_MOUSE_LL, outside_click, GetModuleHandleW(NULL), 0);
}

static int fail(const WCHAR *message) {
    if (panel) dismiss();
    char utf8[512];
    if (WideCharToMultiByte(CP_UTF8, 0, message, -1, utf8, sizeof(utf8), NULL, NULL))
        stick_panel_error(utf8);
    MessageBoxW(NULL, message, L"Stick · 快速粘贴", MB_OK | MB_ICONWARNING | MB_TOPMOST);
    return 0;
}

static void row(void *context, const StickCard *value) {
    (void)context;
    if (count == 20) return;
    Card *c = &cards[count++];
    c->id = value->id;
    c->kind = value->kind;
    MultiByteToWideChar(CP_UTF8, 0, value->text, -1, c->preview, 256);
    MultiByteToWideChar(CP_UTF8, 0, value->source, -1, c->source, 128);
    MultiByteToWideChar(CP_UTF8, 0, value->detail, -1, c->detail, 320);
    MultiByteToWideChar(CP_UTF8, 0, value->age, -1, c->age, 32);
    if (value->icon) {
        c->has_icon = 1;
        for (int i = 0; i < 32 * 32; ++i) {
            const unsigned char *p = value->icon + i * 4;
            c->icon[i] = RGB(p[2], p[1], p[0]);
        }
    }
    if (value->pixels) {
        c->width = value->width;
        c->height = value->height;
        c->pixels = malloc(c->width * c->height * sizeof(DWORD));
        if (!c->pixels) return;
        for (int i = 0; i < c->width * c->height; ++i) {
            const unsigned char *p = value->pixels + i * 4;
            int a = p[3], inv = 255 - a;
            c->pixels[i] = RGB(inv + p[2] * a / 255, inv + p[1] * a / 255, inv + p[0] * a / 255);
        }
    }
}

static void refresh(void) {
    WCHAR wide[257];
    char query[1025];
    GetWindowTextW(edit, wide, 257);
    int bytes = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, -1, query, sizeof(query), NULL, NULL);
    clear_cards();
    if (!bytes || !stick_panel_query(query, bytes - 1, filter, offset, NULL, row, &total)) {
        fail(L"读取历史记录失败。请打开 Stick 检查历史记录后重试。");
        return;
    }
    if (!count && offset) {
        offset = total ? (total - 1) / 20 * 20 : 0;
        refresh();
        return;
    }
    InvalidateRect(panel, NULL, FALSE);
}
static void turn_page(int direction) {
    if (pending || filter_dirty || composing) return;
    int next = offset + direction * 20;
    if (next < 0 || next >= total) return;
    offset = next;
    refresh();
}
static void move_selection(int delta) {
    if (!count || pending) return;
    if (active + delta >= count && offset + 20 < total) {
        turn_page(1);
        return;
    }
    if (active + delta < 0 && offset) {
        turn_page(-1);
        delta = count - 1;
    }
    active = max(0, min(count - 1, active + delta));
    first = min(first, active);
    first = max(first, active - columns + 1);
    InvalidateRect(panel, NULL, FALSE);
}

static void remove_card(void) {
    if (!count || pending || composing || filter_dirty) return;
    int idx = active;
    if (!stick_panel_delete(cards[active].id)) {
        fail(L"删除记录失败");
        return;
    }
    refresh();
    move_selection(min(idx, count - 1));
}

static int pressed(int vk) { return (GetAsyncKeyState(vk) & 0x8000) != 0; }
static int modified(void) {
    return pressed(VK_CONTROL) || pressed(VK_MENU) || pressed(VK_SHIFT) ||
        pressed(VK_LWIN) || pressed(VK_RWIN);
}

static void paste(void) {
    int64_t id = cards[active].id;
    pending = 0;
    if (!target) {
        if (GetForegroundWindow() == panel && !stick_panel_copy(id))
            fail(L"无法复制该记录。");
        else
            dismiss();
        return;
    }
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
        fail(L"内容已复制，但 Windows 未能发送粘贴键。若目标应用以管理员身份运行，可能会限制自动粘贴。请返回输入框按 Ctrl+V。");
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
    if (mode != BROWSE || (target && !valid_target())) {
        dismiss();
        return;
    }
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
    if (msg == WM_KEYDOWN && w == VK_TAB && !has_composition(h)) {
        move_selection(pressed(VK_SHIFT) ? -1 : 1);
        return 0;
    }
    if (msg == WM_CHAR && w == VK_TAB) return 0;
    if (msg == WM_KEYDOWN && !has_composition(h) && !modified()) {
        if (w == VK_PRIOR || w == VK_NEXT) {
            turn_page(w == VK_PRIOR ? -1 : 1);
            return 0;
        }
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

static const COLORREF red = RGB(232, 65, 78), ink = RGB(32, 34, 39), muted = RGB(109, 112, 122);
static RECT card_rect(int index) {
    RECT r;
    GetClientRect(panel, &r);
    if (side()) {
        int step = (r.bottom - px(131)) / columns;
        r.left = px(16);
        r.right -= px(16);
        r.top = px(96) + index * step;
        r.bottom = r.top + step - px(10);
        return r;
    }
    int step = (r.right - px(22)) / columns;
    r.left = px(16) + index * step;
    r.right = r.left + step - px(10);
    r.top = px(58);
    r.bottom -= px(45);
    return r;
}

// Three logical pixels in the existing margin, with a larger drag target.
static int scroll_thumb(RECT *thumb) {
    if (columns <= 0 || count <= columns) return 0;
    RECT start = card_rect(0), end = card_rect(columns - 1);
    int track = side() ? end.bottom - start.top : end.right - start.left;
    int length = max(px(28), MulDiv(track, columns, count));
    int travel = track - length;
    if (travel <= 0) return 0;
    int pos = MulDiv(travel, first, count - columns);
    thumb->left = side() ? end.right + px(6) : start.left + pos;
    thumb->top = side() ? start.top + pos : end.bottom + px(3);
    thumb->right = thumb->left + (side() ? px(3) : length);
    thumb->bottom = thumb->top + (side() ? length : px(3));
    return travel;
}

static void drag_thumb(POINT p) {
    RECT thumb;
    int travel = scroll_thumb(&thumb);
    if (travel <= 0) return;
    RECT start = card_rect(0);
    int pos = (side() ? p.y - start.top : p.x - start.left) - grab_offset;
    first = MulDiv(max(0, min(travel, pos)), count - columns, travel);
    active = min(first + columns - 1, max(first, active));
    InvalidateRect(panel, NULL, FALSE);
}

static RECT tool(int index) {
    RECT r;
    GetClientRect(panel, &r);
    int step = min(px(56), max(px(40), (r.right - px(310)) / ST_TYPES));
    int field = min(px(266), max(px(100), r.right - px(146) - step * ST_TYPES));
    int x = px(26) + field + index * step;
    RECT box = {x, px(15), x + step - px(5), px(45)};
    if (index == -1) {
        box.left = px(16);
        box.right = box.left + field;
    }
    if (side() && index == -1) box.right = r.right - px(148);
    if (side() && index >= 0 && index < ST_TYPES) {
        int width = (r.right - px(27)) / ST_TYPES;
        box.left = px(16) + index * width;
        box.right = box.left + width - px(5);
        box.top = px(54);
        box.bottom = px(84);
    }
    if (index == ST_TYPES) {
        box.left = r.right - px(49);
        box.right = r.right - px(14);
    }
    return box;
}
static void layout(void) {
    RECT r;
    GetClientRect(panel, &r);
    columns = side() ? max(1, (r.bottom - px(131)) / max(px(154), 1))
                     : max(1, min(6, (r.right - px(20)) / max(1, px(196))));
    first = max(0, min(max(0, count - columns), max(first, active - columns + 1)));
    RECT box = tool(-1);
    if (edit)
        MoveWindow(edit, box.left + px(6), box.top + px(3), box.right - box.left - px(12), px(24), TRUE);
    SetWindowRgn(panel, CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, px(38), px(38)), TRUE);
}
static void rounded(HDC dc, RECT r, int radius, COLORREF fill, COLORREF border, int weight) {
    HBRUSH brush = CreateSolidBrush(fill);
    HPEN pen = CreatePen(PS_SOLID, max(1, px(weight)), border);
    HGDIOBJ ob = SelectObject(dc, brush), op = SelectObject(dc, pen);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, px(radius * 2), px(radius * 2));
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(brush);
    DeleteObject(pen);
}
static void line(HDC dc, RECT r, const WCHAR *str, HFONT face, COLORREF color, UINT flags) {
    SelectObject(dc, face);
    SetTextColor(dc, color);
    DrawTextW(dc, str, -1, &r, flags | DT_END_ELLIPSIS | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER);
}
static void stroke(HDC dc, int x, int y, int x2, int y2) {
    MoveToEx(dc, x, y, NULL);
    LineTo(dc, x2, y2);
}
// Use native outlines instead of font-specific Unicode gear / return characters.
static void toolbar_icon(HDC dc, RECT r, int settings) {
    int x = (r.left + r.right) / 2, y = (r.top + r.bottom) / 2;
    HGDIOBJ oldPen = SelectObject(dc, CreatePen(PS_SOLID, max(1, px(1)), muted));
    HGDIOBJ oldBrush = SelectObject(dc, GetStockObject(NULL_BRUSH));
    if (settings) {
        int outer = px(7), inner = px(3);
        Ellipse(dc, x - outer, y - outer, x + outer + 1, y + outer + 1);
        Ellipse(dc, x - inner, y - inner, x + inner + 1, y + inner + 1);
        for (int d = -1; d <= 1; d += 2) {
            stroke(dc, x + d * outer, y, x + d * px(10), y);
            stroke(dc, x, y + d * outer, x, y + d * px(10));
            for (int v = -1; v <= 1; v += 2)
                stroke(dc, x + d * px(5), y + v * px(5), x + d * px(7), y + v * px(7));
        }
    } else {
        x = r.left + px(16);
        y -= px(1);
        Ellipse(dc, x - px(5), y - px(5), x + px(5), y + px(5));
        stroke(dc, x + px(3), y + px(3), x + px(8), y + px(8));
    }
    SelectObject(dc, oldBrush);
    DeleteObject(SelectObject(dc, oldPen));
}
static void hint(HDC dc, RECT *area, const WCHAR *key, const WCHAR *action) {
    SIZE extent;
    SelectObject(dc, label_font);
    GetTextExtentPoint32W(dc, key, (int)wcslen(key), &extent);
    RECT box = *area;
    box.right = box.left + extent.cx + px(14);
    box.top += px(7);
    box.bottom -= px(7);
    GetTextExtentPoint32W(dc, action, (int)wcslen(action), &extent);
    if (box.right + px(6) + extent.cx > area->right) return;
    rounded(dc, box, 5, RGB(236, 237, 241), RGB(236, 237, 241), 1);
    line(dc, box, key, label_font, muted, DT_CENTER);
    area->left = box.right + px(6);
    line(dc, *area, action, label_font, muted, DT_LEFT);
    area->left += extent.cx + px(18);
}
static void draw_pixels(HDC dc, RECT r, const DWORD *pixels, int width, int height) {
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = width;
    bi.bmiHeader.biHeight = -height;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    int w = r.right - r.left, h = r.bottom - r.top;
    if (w * height > h * width)
        w = max(1, h * width / height);
    else
        h = max(1, w * height / width);
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, NULL);
    StretchDIBits(dc, (r.left + r.right - w) / 2, (r.top + r.bottom - h) / 2, w, h, 0, 0, width, height,
                  pixels, &bi, DIB_RGB_COLORS, SRCCOPY);
}
static void paint_card(HDC dc, Card *c, RECT r, int selected) {
    RECT shadow = r;
    OffsetRect(&shadow, 0, px(2));
    rounded(dc, shadow, 14, RGB(240, 240, 244), RGB(240, 240, 244), 1);
    rounded(dc, r, 14, RGB(255, 255, 255), selected ? RGB(255, 121, 131) : RGB(230, 231, 235),
            selected ? 2 : 1);
    InflateRect(&r, -px(12), -px(9));
    RECT title = {r.left + px(19), r.top, r.right, r.top + px(20)};
    RECT glyph = {r.left, r.top + px(2), r.left + px(16), r.top + px(18)};
    title.left = r.left + px(22);
    if (c->has_icon) {
        draw_pixels(dc, glyph, c->icon, 32, 32);
    } else {
        const COLORREF icons[] = {0, RGB(111, 112, 194), RGB(54, 137, 216), RGB(12, 161, 132),
                                  RGB(240, 142, 38)};
        rounded(dc, glyph, 3, icons[c->kind], icons[c->kind], 1);
        const WCHAR *marks[] = {L"", L"T", L"↗", L"▧", L"#"};
        line(dc, glyph, marks[c->kind], label_font, RGB(255, 255, 255), DT_CENTER);
    }
    line(dc, title, c->source, label_font, muted, DT_LEFT);
    RECT bottom = {r.left, r.bottom - px(17), r.right, r.bottom};
    line(dc, bottom, labels[c->kind], label_font, muted, DT_LEFT);
    line(dc, bottom, c->age, label_font, muted, DT_RIGHT);
    r.top += px(26);
    r.bottom -= px(22);
    if (r.bottom <= r.top) return;
    if (c->kind == ST_COLOR) {
        unsigned long rgb = wcstoul(c->detail + 1, NULL, 16);
        if (wcslen(c->detail) == 9) rgb >>= 8;
        int a = wcslen(c->detail) == 9 ? wcstoul(c->detail + 7, NULL, 16) : 255;
        COLORREF swatch = RGB(255 - a + ((rgb >> 16) & 255) * a / 255, 255 - a + ((rgb >> 8) & 255) * a / 255,
                              255 - a + (rgb & 255) * a / 255);
        RECT chip = r;
        chip.bottom -= px(24);
        rounded(dc, chip, 8, swatch, RGB(228, 229, 233), 1);
        r.top = chip.bottom;
        line(dc, r, c->preview, bold_font, ink, DT_LEFT);
    } else if (c->kind == ST_IMAGE && c->pixels) {
        draw_pixels(dc, r, c->pixels, c->width, c->height);
    } else {
        if (c->kind == ST_LINK) {
            RECT domain = r;
            domain.bottom = r.top + px(20);
            line(dc, domain, c->detail, bold_font, ink, DT_LEFT);
            r.top += px(22);
        }
        SelectObject(dc, font);
        SetTextColor(dc, c->kind == ST_LINK ? red : ink);
        DrawTextW(dc, c->preview, -1, &r, DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX | DT_EDITCONTROL);
    }
}
static void paint(void) {
    PAINTSTRUCT ps;
    HDC screen = BeginPaint(panel, &ps);
    RECT r;
    GetClientRect(panel, &r);
    HDC dc = CreateCompatibleDC(screen);
    HBITMAP buffer = CreateCompatibleBitmap(screen, r.right, r.bottom);
    HGDIOBJ old = SelectObject(dc, buffer);
    const COLORREF gray = RGB(239, 239, 242), white = RGB(255, 255, 255);
    SetBkMode(dc, TRANSPARENT);
    HBRUSH bg = CreateSolidBrush(RGB(250, 250, 252));
    FillRect(dc, &r, bg);
    DeleteObject(bg);
    RECT box = tool(-1);
    rounded(dc, box, 8, gray, gray, 1);
    if (mode == BROWSE) {
        toolbar_icon(dc, box, 0);
        box.left += px(31);
        line(dc, box, L"搜索剪贴板    Ctrl F", font, muted, DT_LEFT);
    }
    for (int i = 0; i < ST_TYPES; i++) {
        box = tool(i);
        rounded(dc, box, 7, filter == i ? red : gray, filter == i ? red : gray, 1);
        line(dc, box, labels[i], font, filter == i ? white : ink, DT_CENTER);
    }
    box = tool(ST_TYPES);
    toolbar_icon(dc, box, 1);
    box.left = tool(side() ? -1 : ST_TYPES - 1).right;
    box.right = r.right - px(53);
    WCHAR position[40];
    swprintf(position, 40, L"%d / %d", count ? offset + active + 1 : 0, total);
    line(dc, box, position, label_font, muted, DT_RIGHT);
    if (!count)
        line(dc, r, filter || GetWindowTextLengthW(edit) ? L"没有匹配的记录" : L"暂无剪贴记录", font, muted,
             DT_CENTER);
    for (int i = 0; i < columns && first + i < count; i++)
        paint_card(dc, &cards[first + i], card_rect(i), first + i == active);
    RECT thumb;
    if (scroll_thumb(&thumb)) {
        COLORREF color = RGB(188, 190, 198);
        rounded(dc, thumb, 2, color, color, 1);
    }
    RECT keysBox = {px(18), r.bottom - px(39), r.right - px(12), r.bottom - px(4)};
    if (access_denied) {
        line(dc, keysBox, L"目标窗口权限受限 · 回车复制，返回后按 Ctrl+V", label_font, muted, DT_LEFT);
    } else {
        hint(dc, &keysBox, mode == BROWSE && !side() ? L"Tab   ←  →" : L"Tab   ↑  ↓", L"选择");
        hint(dc, &keysBox, L"Enter", target ? L"复制并粘贴" : L"复制");
        if (mode == BROWSE && !side()) hint(dc, &keysBox, L"Ctrl + Backspace", L"删除");
        hint(dc, &keysBox, L"Esc", L"关闭");
    }
    BitBlt(screen, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(buffer);
    DeleteDC(dc);
    EndPaint(panel, &ps);
}
static HFONT face(int size, int weight) {
    return CreateFontW(-px(size), 0, 0, 0, weight, FALSE, FALSE, FALSE, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                       CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_PITCH, L"Microsoft YaHei UI");
}
static void update_font(void) {
    HFONT prev = font;
    font = face(13, FW_NORMAL);
    if (edit) SendMessageW(edit, WM_SETFONT, (WPARAM)font, TRUE);
    if (prev) DeleteObject(prev);
    if (label_font) DeleteObject(label_font);
    if (bold_font) DeleteObject(bold_font);
    label_font = face(12, FW_NORMAL);
    bold_font = face(14, FW_SEMIBOLD);
}

static int position(void) {
    MONITORINFO monitor = {0};
    monitor.cbSize = sizeof(monitor);
    if (!GetMonitorInfoW(MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST), &monitor)) return 0;
    RECT r = monitor.rcWork;
    int w = min(px(side() ? 360 : 1360), max(1, r.right - r.left - px(16)));
    int h = min(px(side() ? 840 : 260), max(1, r.bottom - r.top - px(28)));
    int x = edge == ST_LEFT    ? r.left + px(14)
            : edge == ST_RIGHT ? r.right - px(14) - w
                               : (r.left + r.right - w) / 2;
    int y = side() ? (r.top + r.bottom - h) / 2 : edge == ST_TOP ? r.top + px(14) : r.bottom - px(14) - h;
    return SetWindowPos(panel, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
}

static LRESULT CALLBACK panel_handler(HWND h, UINT msg, WPARAM w, LPARAM l) {
    switch (msg) {
        case OUTSIDE_CLICK:
            if (click_hook && (WPARAM)click_hook == w) dismiss();
            return 0;
        case WM_MOUSEMOVE:
            if (dragging && (w & MK_LBUTTON)) {
                POINT p = { (short)LOWORD(l), (short)HIWORD(l) };
                drag_thumb(p);
            }
            return 0;
        case WM_LBUTTONUP:
        case WM_CANCELMODE:
            if (dragging && GetCapture() == panel) ReleaseCapture();
            dragging = 0;
            break;
        case WM_CAPTURECHANGED:
            dragging = 0;
            break;
        case WM_MOUSEACTIVATE:
            if (mode == BROWSE) return MA_NOACTIVATE;
            break;
        case WM_LBUTTONDOWN:
        case WM_LBUTTONDBLCLK: {
            if (!mode || pending || composing) return 0;
            POINT point = { (short)LOWORD(l), (short)HIWORD(l) };
            RECT thumb;
            if (scroll_thumb(&thumb)) {
                RECT hit = thumb;
                InflateRect(&hit, side() ? px(4) : 0, side() ? 0 : px(3));
                if (PtInRect(&hit, point)) {
                    grab_offset = side() ? point.y - thumb.top : point.x - thumb.left;
                    SetCapture(panel);
                    dragging = 1;
                    return 0;
                }
            }
            for (int t = -1; t <= ST_TYPES; ++t) {
                RECT box = tool(t);
                if (!PtInRect(&box, point)) continue;
                if (t == ST_TYPES) {
                    dismiss();
                    stick_panel_settings();
                } else if (t == -1) {
                    if (mode == BROWSE) start_search();
                } else {
                    offset = 0;
                    filter = t;
                    filter_dirty = 0;
                    refresh();
                }
                return 0;
            }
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
        case WM_MOUSEWHEEL:
        case WM_MOUSEHWHEEL:
            if (mode) move_selection(((short)HIWORD(w) > 0) == (msg == WM_MOUSEHWHEEL) ? 1 : -1);
            return 0;
        case WM_COMMAND:
            if (mode == SEARCH && (HWND)l == edit && HIWORD(w) == EN_CHANGE) {
                offset = 0;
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
                    (mode == SEARCH &&
                     (GetForegroundWindow() != panel || (target && (!tagged(input) || !tagged(target))))))
                    dismiss();
                else if (pending) {
                    if (modified() || GetTickCount() - pending_since > 2000) pending = 0;
                    else if (!pressed(VK_RETURN)) paste();
                }
            }
            return 0;
        case WM_HOTKEY:
            if (mode != BROWSE) return 0;
            if (!valid_target()) { dismiss(); return 0; }
            if (w == PAGE_UP || w == PAGE_DOWN)
                turn_page(w == PAGE_UP ? -1 : 1);
            else if (w == REMOVE_CARD)
                remove_card();
            else if (w == ADVANCE)
                move_selection(active + 1 == count && !offset && offset + count == total ? -active : 1);
            else if (w == FIND)
                start_search();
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
    edit = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | ES_AUTOHSCROLL, 0, 0, 1, 1, panel, NULL, module, NULL);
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
    edge = stick_panel_edge();
    target = GetForegroundWindow();
    DWORD pid = 0;
    thread_id = target ? GetWindowThreadProcessId(target, &pid) : 0;
    GUITHREADINFO info = {0};
    info.cbSize = sizeof(info);
    WCHAR cls[64] = {0};
    if (target) GetClassNameW(target, cls, 64);
    // A tray click can leave Explorer in the foreground. Never inject paste
    // into the shell or an unverified target. Keep the shelf usable for copy.
    int candidate = thread_id && wcscmp(cls, L"Shell_TrayWnd") && wcscmp(cls, L"Shell_SecondaryTrayWnd") &&
                    wcscmp(cls, L"NotifyIconOverflowWindow");
    int denied = 0;
    if (candidate && !GetGUIThreadInfo(thread_id, &info)) {
        denied = GetLastError() == ERROR_ACCESS_DENIED;
        candidate = 0;
    }
    input = info.hwndFocus;
    int usable = candidate && input && (target == input || IsChild(target, input));
    // SetPropW reports ERROR_ACCESS_DENIED for a higher-integrity window.
    // Read it before cleanup. SendInput alone cannot tell us why it failed.
    if (usable && (!SetPropW(target, property, (HANDLE)panel) ||
                   !SetPropW(input, property, (HANDLE)panel))) {
        denied = GetLastError() == ERROR_ACCESS_DENIED;
        usable = 0;
    }
    if (!usable || !valid_target()) {
        dismiss();
        access_denied = denied;
        mode = BROWSE;
        refresh();
        if (!mode || !position() || !SetTimer(panel, WATCH, 35, NULL)) return fail(L"无法打开历史浮层。");
        layout();
        show_panel();
        start_search();
        return mode != CLOSED;
    }
    mode = BROWSE;
    SetWindowLongPtrW(panel, GWL_EXSTYLE, GetWindowLongPtrW(panel, GWL_EXSTYLE) | WS_EX_NOACTIVATE);
    foreground_hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, NULL,
        changed, 0, 0, WINEVENT_OUTOFCONTEXT);
    focus_hook = SetWinEventHook(EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS, NULL,
        changed, pid, thread_id, WINEVENT_OUTOFCONTEXT);
    if (!foreground_hook || !focus_hook || !SetTimer(panel, WATCH, 35, NULL))
        return fail(L"无法监测编辑窗口。请关闭面板后重试。");
    for (; registered < (int)(sizeof(keys)/sizeof(keys[0])); ++registered) {
        UINT mods =
            MOD_NOREPEAT |
            ((PREVIOUS + registered == FIND || PREVIOUS + registered == REMOVE_CARD) ? MOD_CONTROL : 0);
        if (!RegisterHotKey(panel, PREVIOUS + registered, mods, keys[registered])) {
            static const WCHAR *names[] = {
                L"←",       L"→",        L"↑", L"↓", L"Enter", L"Esc", L"Ctrl+F", L"Tab", L"Ctrl+Backspace",
                L"Page Up", L"Page Down"};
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
    show_panel();
    return 1;
}
