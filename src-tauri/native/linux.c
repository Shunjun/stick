#include <gtk/gtk.h>
#include "clip.h"

static GObject *owner;
static guint revision;
static GtkClipboard *clipboard;
static gboolean reading;
static void request_latest(GtkClipboard *c);
static void received(GtkClipboard *c, const gchar *text, gpointer requested) {
    reading = FALSE;
    if (GPOINTER_TO_UINT(requested) != revision) {
        request_latest(c);
        return;
    }
    if (!text || gtk_clipboard_get_owner(c) == owner) return;
    size_t n = strlen(text);
    if (n > STICK_LIMIT) stick_clip_error();
    else stick_observed(text, n);
}
static void request_latest(GtkClipboard *c) {
    if (reading || gtk_clipboard_get_owner(c) == owner) return;
    reading = TRUE;
    gtk_clipboard_request_text(c, received, GUINT_TO_POINTER(revision));
}
static void changed(GtkClipboard *c, GdkEventOwnerChange *event, gpointer unused) {
    (void)event;
    (void)unused;
    ++revision;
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
    gtk_target_table_free(entries,count);
    gtk_target_list_unref(formats);
    return ok;
}
