#ifndef STICK_PANEL_H
#define STICK_PANEL_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* All calls are synchronous on the UI thread. Copy preview bytes during row(). */
typedef void (*StickPanelRow)(void *context, int64_t id, const char *preview, size_t len);
extern int stick_panel_toggle(void);
extern int stick_panel_query(const char *query, size_t len, void *context, StickPanelRow row);
extern int stick_panel_copy(int64_t id);
extern void stick_panel_error(const char *utf8_message);
#ifdef __cplusplus
}
#endif
#endif
