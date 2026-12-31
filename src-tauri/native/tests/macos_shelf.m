// Exercise real AppKit layout offscreen. No hotkeys, AX calls or clipboard access.
#import "../panel_macos.m"
#include <assert.h>

static int records;
int stick_panel_edge(void) { return ST_BOTTOM; }
int stick_panel_query(const char *q, size_t n, int k, int o, void *ctx, StickPanelRow row, int *total) {
    *total = records;
    StickCard card = {0, ST_TEXT, "test", "Stick", "", "now", NULL, 0, 0, NULL};
    for (int i = 0; i < records; i++) {
        card.id = i + 1;
        row(ctx, &card);
    }
    return 1;
}
int stick_panel_copy(int64_t id) { assert(0); return 0; }
int stick_panel_delete(int64_t id) { assert(0); return 0; }
void stick_panel_settings(void) { assert(0); }
void stick_panel_error(const char *message) { assert(0); }

@interface Wheel : NSObject
@end
@implementation Wheel
- (CGFloat)scrollingDeltaX { return 0; }
- (CGFloat)scrollingDeltaY { return -42; }
- (BOOL)hasPreciseScrollingDeltas { return YES; }
@end

@interface LayoutShelf : StickShelf
@end
@implementation LayoutShelf
- (void)checkEdge:(NSInteger)edge style:(NSScrollerStyle)style {
    _edge = edge;
    BOOL side = edge >= ST_LEFT;
    CGFloat width = side ? 360 : 840;
    [_panel setContentSize:NSMakeSize(width, side ? 620 : 260)];
    [self layoutShelf:width];
    _scroll.scrollerStyle = style;
    records = 1;
    assert([self reload]);
    [_scroll tile];
    NSSize before = _scroll.contentSize;
    assert(_scroll.bar.hidden);
    NSRect tile = [_cards.firstObject convertRect:_cards.firstObject.bounds toView:_panel.contentView];
    records = 12;
    assert([self reload]);
    [_scroll tile];
    NSSize after = _scroll.contentSize;
    assert(NSEqualSizes(before, after) && NSEqualSizes(after, _scroll.frame.size));
    NSRect current = [_cards.firstObject convertRect:_cards.firstObject.bounds toView:_panel.contentView];
    assert(NSEqualRects(tile, current));
    StickScrollBar *bar = _scroll.bar;
    assert(!bar.hidden && (side ? NSWidth(bar.thumb) : NSHeight(bar.thumb)) == 3);
    NSRect start = bar.thumb;
    [_scroll scrollWheel:(id)[Wheel new]];
    assert(!NSEqualRects(start, bar.thumb));
    [self selectIndex:records - 1];
    assert(NSContainsRect(_scroll.documentVisibleRect, _cards.lastObject.frame));
    NSRect end = bar.thumb;
    assert(side ? NSMinY(end) < NSMinY(start) : NSMinX(end) > NSMinX(start));
    NSPoint p = [bar convertPoint:NSMakePoint(NSMidX(end), NSMidY(end)) toView:nil];
    [bar mouseDown:[NSEvent mouseEventWithType:NSEventTypeLeftMouseDown location:p modifierFlags:0
        timestamp:0 windowNumber:_panel.windowNumber context:nil eventNumber:1 clickCount:1 pressure:1]];
    if (side) p.y += NSHeight(bar.bounds); else p.x -= NSWidth(bar.bounds);
    [bar mouseDragged:[NSEvent mouseEventWithType:NSEventTypeLeftMouseDragged location:p modifierFlags:0
        timestamp:0 windowNumber:_panel.windowNumber context:nil eventNumber:2 clickCount:1 pressure:1]];
    assert(NSContainsRect(_scroll.documentVisibleRect, _cards.firstObject.frame));
    records = 0;
    assert([self reload]);
    assert(bar.hidden && NSEqualSizes(before, _scroll.contentSize));
}
- (void)checkClickDismissal {
    records = 2;
    assert([self reload]);
    [self handleClickInWindow:_panel type:NSEventTypeLeftMouseDown];
    assert(_cards.count == 2);
    [self handleClickInWindow:nil type:NSEventTypeLeftMouseDown];
    assert(!_cards && !_scroll.documentView);
    assert([self reload]);
    _panel.allowsSearchFocus = YES;
    [self handleClickInWindow:_panel type:NSEventTypeRightMouseDown];
    assert(_cards.count == 2);
    [self handleClickInWindow:[NSPanel new] type:NSEventTypeRightMouseDown];
    assert(!_cards && !_panel.allowsSearchFocus);
}
@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        LayoutShelf *shelf = [LayoutShelf new];
        [shelf buildWindow];
        for (int style = 0; style <= 1; style++) {
            for (int edge = ST_BOTTOM; edge <= ST_RIGHT; edge++)
                [shelf checkEdge:edge style:style];
        }
        [shelf checkClickDismissal];
    }
}
