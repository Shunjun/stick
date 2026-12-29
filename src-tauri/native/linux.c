#include <gtk/gtk.h>
#include "clip.h"

static GObject *owner;
static int64_t offer_id;
static gint revision;
static GtkClipboard *clipboard;
static gboolean reading;
uint64_t stick_revision(void) {
    return (guint)g_atomic_int_get(&revision);
}
static void request_latest(GtkClipboard *c);
static void check_image(GtkClipboard *c, GdkAtom *formats, gint count, gpointer requested) {
    if (GPOINTER_TO_UINT(requested) == stick_revision() && gtk_clipboard_get_owner(c) != owner && count > 0 &&
        gtk_targets_include_image(formats, count, FALSE)) {
        stick_observed_image(NULL, stick_revision());
    }
}
static void received(GtkClipboard *c, const gchar *text, gpointer requested) {
    reading = FALSE;
    if (GPOINTER_TO_UINT(requested) != stick_revision()) {
        request_latest(c);
        return;
    }
    if (gtk_clipboard_get_owner(c) == owner) return;
    if (!text || !*text) {
        gtk_clipboard_request_targets(c, check_image, requested);
        return;
    }
    size_t n = strlen(text);
    if (n > STICK_LIMIT) stick_clip_error();
    else
        stick_observed(text, n, NULL);
}
static void request_latest(GtkClipboard *c) {
    if (reading || gtk_clipboard_get_owner(c) == owner) return;
    reading = TRUE;
    gtk_clipboard_request_text(c, received, GUINT_TO_POINTER(stick_revision()));
}
static void changed(GtkClipboard *c, GdkEventOwnerChange *event, gpointer unused) {
    (void)event;
    (void)unused;
    g_atomic_int_inc(&revision);
    request_latest(c);
}
int stick_watch(void) {
    clipboard = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
    owner = g_object_new(G_TYPE_OBJECT,NULL);
    g_signal_connect(clipboard,"owner-change",G_CALLBACK(changed),NULL);
    return 1;
}
static void provide(GtkClipboard *c,GtkSelectionData *selection,guint info,gpointer obj) {
    (void)c;
    (void)info;
    (void)obj;
    const char *text=g_object_get_data(owner,"stick-text");
    if(text) gtk_selection_data_set_text(selection,text,-1);
}
static void clear(GtkClipboard *c,gpointer obj) { (void)c; (void)obj; }
int stick_write(const char *text,size_t length) {
    if (memchr(text,0,length)) return 0;
    GtkTargetList *formats=gtk_target_list_new(NULL,0);
    gtk_target_list_add_text_targets(formats,0);
    gint count;
    GtkTargetEntry *entries=gtk_target_table_new_from_list(formats,&count);
    g_object_set_data_full(owner,"stick-text",g_strndup(text,length),g_free);
    gboolean ok=gtk_clipboard_set_with_owner(clipboard,entries,count,provide,clear,owner);
    if (ok) offer_id = 0;
    gtk_target_table_free(entries,count);
    gtk_target_list_unref(formats);
    return ok;
}

static void provide_image(GtkClipboard *c, GtkSelectionData *selection, guint info, gpointer obj) {
    (void)c;
    (void)info;
    (void)obj;
    GdkPixbuf *pixbuf = g_object_get_data(owner, "stick-image");
    if (pixbuf) gtk_selection_data_set_pixbuf(selection, pixbuf);
}
int stick_write_rgba(const unsigned char *rgba, unsigned width, unsigned height) {
    GBytes *bytes = g_bytes_new(rgba, (gsize)width * height * 4);
    GdkPixbuf *image =
        gdk_pixbuf_new_from_bytes(bytes, GDK_COLORSPACE_RGB, TRUE, 8, width, height, width * 4);
    g_bytes_unref(bytes);
    if (!image) return 0;
    GtkTargetList *formats = gtk_target_list_new(NULL, 0);
    gtk_target_list_add_image_targets(formats, 0, TRUE);
    gint count;
    GtkTargetEntry *entries = gtk_target_table_new_from_list(formats, &count);
    g_object_set_data_full(owner, "stick-image", image, g_object_unref);
    gboolean ok = gtk_clipboard_set_with_owner(clipboard, entries, count, provide_image, clear, owner);
    if (ok) offer_id = 0;
    gtk_target_table_free(entries, count);
    gtk_target_list_unref(formats);
    return ok;
}

static int supply_png(void *context, const unsigned char *data, size_t size, unsigned w, unsigned h) {
    (void)w;
    (void)h;
    gtk_selection_data_set(context, gdk_atom_intern_static_string("image/png"), 8, data, (gint)size);
    return 1;
}
static void provide_offer(GtkClipboard *c, GtkSelectionData *selection, guint info, gpointer obj) {
    (void)c;
    (void)info;
    (void)obj;
    if (offer_id) stick_render(offer_id, 0, selection, supply_png);
}
int stick_offer(int64_t id) {
    GtkTargetEntry png = {"image/png", 0, 0};
    if (!gtk_clipboard_set_with_owner(clipboard, &png, 1, provide_offer, clear, owner)) return 0;
    offer_id = id;
    return 1;
}
int64_t stick_offer_current(void) {
    return gtk_clipboard_get_owner(clipboard) == owner ? offer_id : 0;
}
void stick_retry(int64_t id) {
    (void)id;
} /* GTK asks again on every read. */
static gboolean hide_notice(gpointer widget) {
    gtk_widget_destroy(GTK_WIDGET(widget));
    return G_SOURCE_REMOVE;
}
void stick_notice(const char *message) {
    GtkWidget *popup = gtk_window_new(GTK_WINDOW_POPUP);
    gtk_window_set_accept_focus(GTK_WINDOW(popup), FALSE);
    gtk_window_set_position(GTK_WINDOW(popup), GTK_WIN_POS_CENTER);
    gtk_container_set_border_width(GTK_CONTAINER(popup), 16);
    gtk_container_add(GTK_CONTAINER(popup), gtk_label_new(message));
    gtk_widget_show_all(popup);
    g_timeout_add(2300, hide_notice, popup);
}
