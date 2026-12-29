// Build this test alone with user32, gdi32 and imm32 on an isolated desktop.
// Simulate a property rejected by UIPI without an elevated helper process.
#define _WIN32_WINNT 0x0A00
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <assert.h>

static DWORD refusal;
static BOOL test_set_prop(HWND window, LPCWSTR name, HANDLE value) {
    // Reject the child only, so the panel must also undo the first tag.
    if (refusal && GetParent(window)) {
        SetLastError(refusal);
        return FALSE;
    }
    return SetPropW(window, name, value);
}
#define SetPropW test_set_prop
#include "../panel_windows.c"
#undef SetPropW

static int copies;
int stick_panel_edge(void) { return ST_BOTTOM; }
int stick_panel_query(const char *query, size_t len, int kind, int offset, void *ctx, StickPanelRow row,
                      int *total) {
    (void)query; (void)len; (void)kind; (void)offset;
    *total = 1;
    StickCard card = {1, ST_TEXT, "first", "Stick", "", "now", NULL, 0, 0, NULL};
    row(ctx, &card);
    return 1;
}
int stick_panel_delete(int64_t id) { (void)id; return 0; }
void stick_panel_settings(void) {}
int stick_panel_copy(int64_t id) {
    assert(id == 1);
    copies++;
    return 1;
}
void stick_panel_error(const char *message) { (void)message; assert(0); }

int main(void) {
    HINSTANCE module = GetModuleHandleW(NULL);
    HWND editor = CreateWindowExW(0, L"STATIC", L"Stick", WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT, CW_USEDEFAULT, 500, 300, NULL, NULL, module, NULL);
    HWND field = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE,
        4, 4, 200, 30, editor, NULL, module, NULL);
    ShowWindow(editor, SW_SHOW);
    const DWORD responses[] = {ERROR_ACCESS_DENIED, ERROR_INVALID_WINDOW_HANDLE, ERROR_SUCCESS};
    for (int i = 0; i < 3; i++) {
        refusal = responses[i];
        assert(SetForegroundWindow(editor));
        SetFocus(field);
        assert(stick_panel_toggle());
        assert(access_denied == (refusal == ERROR_ACCESS_DENIED));
        if (refusal) {
            assert(!tagged(editor) && !target && mode == SEARCH);
            paste();
            assert(copies == i + 1 && mode == CLOSED);
        } else {
            assert(target == editor && valid_target());
            dismiss();
        }
    }
    DestroyWindow(editor);
    return 0;
}
