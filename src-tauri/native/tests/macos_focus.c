// cc -std=c11 -Wall -Werror macos_focus.c -o /tmp/macos-focus && /tmp/macos-focus
#include <assert.h>
#include "../panel_macos_focus.h"

static bool equal(const void *a, const void *b) { return a == b; }

int main(void) {
    int field, other, window, otherWindow;
    StickFocus saved = { .input = &field, .window = &window };
    StickFocus sample = saved;
    assert(stickFocusDecision(saved, sample, equal) == StickVerified);
    sample.input = NULL;
    assert(stickFocusDecision(saved, sample, equal) == StickUnknown);
    sample = saved;
    sample.window = NULL;
    assert(stickFocusDecision(saved, sample, equal) == StickUnknown);
    assert(stickFocusDecision(sample, sample, equal) == StickVerified);
    sample.input = NULL;
    assert(stickFocusDecision(sample, saved, equal) == StickUnknown);
    sample = saved;
    sample.window = &otherWindow;
    assert(stickFocusDecision(saved, sample, equal) == StickChanged);
    sample = saved;
    sample.input = &other;
    assert(stickFocusDecision(saved, sample, equal) == StickChanged);
    sample = saved;
    sample.foreign = true;
    assert(stickFocusDecision(saved, sample, equal) == StickChanged);
    sample = saved;
    sample.blocked = true;
    assert(stickFocusDecision(saved, sample, equal) == StickBlocked);
    assert(stickFocusDecision(sample, saved, equal) == StickBlocked);
    sample = (StickFocus){ .window = &window };
    assert(stickFocusDecision(sample, sample, equal) == StickUnknown);
    sample.windowOnly = true;
    // A matching window alone is insufficient evidence of an input.
    assert(stickFocusDecision(sample, sample, equal) == StickUnknown);
    StickFocus afterSearch = sample;
    afterSearch.windowOnly = false;
    assert(stickFocusDecision(sample, afterSearch, equal) == StickUnknown);
    assert(stickFocusDecision(sample, saved, equal) == StickChanged);
    assert(stickFocusSource(NULL, &field, equal, &sample.foreign) == &field);
    assert(stickFocusSource(&field, NULL, equal, &sample.foreign) == &field);
    assert(stickFocusSource(&field, &other, equal, &sample.foreign) == NULL && sample.foreign);
    assert(stickCanBrowse(StickUnknown) && stickCanBrowse(StickBlocked));
    assert(!stickCanBrowse(StickChanged));
}
