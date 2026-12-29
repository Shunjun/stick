#ifndef STICK_CLIP_H
#define STICK_CLIP_H
#include <stddef.h>
#include <stdint.h>
#define STICK_LIMIT (256*1024)
extern void stick_baseline(uint64_t revision);
extern int stick_changed(uint64_t revision);
extern void stick_observed(const char *text, size_t bytes, const char *source);
extern void stick_observed_image(const char *source, uint64_t revision);
extern void stick_clip_error(void);
/* Optional local application icon. The caller supplies 32 x 32 RGBA8 pixels. */
int stick_source_icon(unsigned char *rgba);
/* Synchronous provider, valid only inside the native clipboard read. */
typedef int (*StickRender)(void *context, const unsigned char *data, size_t size, unsigned w, unsigned h);
extern int stick_render(int64_t id, int rgba, void *context, StickRender render);
int stick_offer(int64_t id);
int64_t stick_offer_current(void);
void stick_notice(const char *message);
void stick_retry(int64_t id);
#endif
