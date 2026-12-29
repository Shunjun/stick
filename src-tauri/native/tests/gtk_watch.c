// Run in an isolated X display. Advance on a timer so GTK can dispatch ownership notifications.
#include <gtk/gtk.h>
#include <stdint.h>
#include <string.h>
#include "../clip.h"

int stick_watch(void);
int stick_write(const char *, size_t);
int stick_write_rgba(const unsigned char *rgba, unsigned width, unsigned height);
static int observed, images, failed, rendered;
int stick_render(int64_t id, int rgba, void *ctx, StickRender render) {
    if (id != 42 || rgba) failed = 1;
    rendered++;
    return render(ctx, (const unsigned char *)"test", 4, 0, 0);
}
void stick_baseline(uint64_t value) {}
int stick_changed(uint64_t value) { return 1; }
void stick_clip_error(void) { failed = 1; }
void stick_observed_image(const char *source, uint64_t revision) {
    ++images;
}
void stick_observed(const char *text, size_t size, const char *source) {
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
        case 5: {
            const unsigned char rgba[] = {0xef, 0x11, 0x11, 0xff};
            if (!stick_write_rgba(rgba, 1, 1)) failed = 1;
            break;
        }
        case 6: {
            if (images) failed = 1;
            GdkPixbuf *sample = gtk_clipboard_wait_for_image(clipboard);
            if (!sample) {
                failed = 1;
                break;
            }
            if (gdk_pixbuf_get_pixels(sample)[0] != 0xef) failed = 1;
            gtk_clipboard_set_image(clipboard, sample);
            g_object_unref(sample);
            break;
        }
        case 7:
            if (!stick_offer(42) || rendered) failed = 1;
            break;
        case 8: {
            GtkSelectionData *s =
                gtk_clipboard_wait_for_contents(clipboard, gdk_atom_intern_static_string("image/png"));
            if (!s || gtk_selection_data_get_length(s) != 4 || rendered != 1) failed = 1;
            if (s) gtk_selection_data_free(s);
            if (!stick_write("same", 4) || stick_offer_current()) failed = 1;
            break;
        }
        default:
            if (observed != 2 || images != 1) failed = 1;
            gtk_main_quit();
            return G_SOURCE_REMOVE;
    }
    return G_SOURCE_CONTINUE;
}
int main(int argc, char **argv) {
    gtk_init(&argc, &argv);
    g_timeout_add(120, step, NULL);
    gtk_main();
    g_print("External copy notifications: %d text, %d image, result: %s\n", observed, images,
            failed ? "FAIL" : "PASS");
    return failed;
}
