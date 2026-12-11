#ifndef STICK_MACOS_FOCUS_H
#define STICK_MACOS_FOCUS_H
#include <stdbool.h>
#include <stddef.h>

typedef bool (*StickFocusEqual)(const void *, const void *);
typedef struct {
    const void *input, *window;
    bool foreign, blocked, windowOnly;
} StickFocus;
typedef enum { StickUnknown, StickVerified, StickChanged, StickBlocked } StickFocusDecision;

static inline const void *stickFocusSource(const void *primary, const void *alternate,
                                           StickFocusEqual equal, bool *conflict) {
    if (primary && alternate && !equal(primary, alternate)) {
        *conflict = true;
        return NULL;
    }
    return primary ? primary : alternate;
}

static inline StickFocusDecision stickFocusDecision(StickFocus saved, StickFocus now, StickFocusEqual equal) {
    if (now.foreign || (saved.windowOnly && now.input) ||
        (saved.window && now.window && !equal(saved.window, now.window)) ||
        (saved.input && now.input && !equal(saved.input, now.input))) return StickChanged;
    if (saved.blocked || now.blocked) return StickBlocked;
    if (!saved.foreign && saved.windowOnly && now.windowOnly && saved.window && now.window &&
        !saved.input && !now.input) return StickVerified;
    if (saved.foreign || !saved.input || !now.input || (saved.window && !now.window)) return StickUnknown;
    return StickVerified;
}

static inline bool stickCanBrowse(StickFocusDecision decision) { return decision != StickChanged; }
#endif
