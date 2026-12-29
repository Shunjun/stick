#ifndef STICK_PANEL_H
#define STICK_PANEL_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* Must match stick_history::Edge. */
enum { ST_BOTTOM, ST_TOP, ST_LEFT, ST_RIGHT };
enum { ST_ALL, ST_TEXT, ST_LINK, ST_IMAGE, ST_COLOR, ST_TYPES };
/* Borrowed for the duration of row() only. Strings are UTF-8, pixels RGBA8. */
typedef struct {
    int64_t id;
    int kind;
    const char *text, *source, *detail, *age;
    const unsigned char *pixels;
    int width, height;
    const unsigned char *icon; /* Optional 32 x 32 RGBA8. */
} StickCard;
typedef void (*StickPanelRow)(void *context, const StickCard *card);
extern int stick_panel_toggle(void);
extern int stick_panel_edge(void);
extern int stick_panel_query(const char *query, size_t len, int kind, int offset, void *context,
                             StickPanelRow row, int *total);
extern int stick_panel_copy(int64_t id);
extern int stick_panel_delete(int64_t id);
extern void stick_panel_settings(void);
extern void stick_panel_error(const char *utf8_message);
#ifdef __cplusplus
}
#endif
#endif
