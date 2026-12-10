// Run in an isolated X display. Advance on a timer so GTK can dispatch ownership notifications.
#include <gtk/gtk.h>
#include <stdint.h>
#include <string.h>
#include "../clip.h"

int stick_watch(void);
int stick_write(const char *, size_t);
static int observed, failed;
void stick_baseline(uint64_t value) {}
int stick_changed(uint64_t value) { return 1; }
void stick_clip_error(void) { failed = 1; }
void stick_observed(const char *text, size_t size) {
    if (size != 4 || memcmp(text, "same", 4)) failed = 1;
    ++observed;
}
static gboolean step(gpointer unused) {
    static int phase;
    GtkClipboard *clipboard = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    switch (phase++) {
        case 0: gtk_clipboard_set_text(clipboard, "startup", -1); break;
        case 1: if (!stick_watch()) failed = 1; break;
        case 2: if (!stick_write("same", 4)) failed = 1; break;
        case 3: if (observed != 0) failed = 1; gtk_clipboard_set_text(clipboard, "same", -1); break;
        case 4: if (observed != 1) failed = 1; gtk_clipboard_set_text(clipboard, "same", -1); break;
        default: if (observed != 2) failed = 1; gtk_main_quit(); return G_SOURCE_REMOVE;
    }
    return G_SOURCE_CONTINUE;
}
int main(int argc, char **argv) {
    gtk_init(&argc, &argv);
    g_timeout_add(120, step, NULL);
    gtk_main();
    g_print("External copy notifications: %d, result: %s\n", observed, failed ? "FAIL" : "PASS");
    return failed;
}
