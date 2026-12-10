#include <stddef.h>
#include <stdint.h>
#define STICK_LIMIT (256*1024)
extern void stick_baseline(uint64_t revision);
extern int stick_changed(uint64_t revision);
extern void stick_observed(const char *text, size_t bytes);
extern void stick_clip_error(void);
