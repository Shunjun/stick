#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import "panel.h"
#import "panel_macos_focus.h"

// Checking must never prompt. macOS can grant AX trust before this process
// can actually post keyboard events.
enum { StickMissingAX, StickWaitingForEvents, StickPasteReady };
int stick_paste_access(void) {
    if (!AXIsProcessTrusted()) return StickMissingAX;
    return CGPreflightPostEventAccess() ? StickPasteReady : StickWaitingForEvents;
}

int stick_open_paste_settings(void) {
    // Only register Stick in the privacy list after an explicit user action.
    if (!AXIsProcessTrusted()) {
        NSDictionary *options = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt: @YES};
        AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)options);
    }
    NSURL *url = [NSURL URLWithString:@"x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"];
    return [NSWorkspace.sharedWorkspace openURL:url];
}

@interface StickAXFocus : NSObject
@property (strong) id input, window;
@property BOOL foreign, blocked, windowOnly;
- (StickFocus)evidence;
@end
@implementation StickAXFocus
- (StickFocus)evidence {
    return (StickFocus){ (__bridge const void *)self.input, (__bridge const void *)self.window,
                         self.foreign, self.blocked, self.windowOnly };
}
@end

static bool sameAX(const void *a, const void *b) { return CFEqual(a, b); }

static BOOL missingAttribute(AXError status) {
    return status == kAXErrorAttributeUnsupported || status == kAXErrorNoValue;
}

static id readAX(id element, CFStringRef name, AXError *status) {
    CFTypeRef value = NULL;
    *status = element ? AXUIElementCopyAttributeValue((__bridge AXUIElementRef)element, name, &value)
                      : kAXErrorInvalidUIElement;
    return CFBridgingRelease(value);
}

static BOOL isTextTarget(id element) {
    AXError status;
    NSNumber *enabled = readAX(element, kAXEnabledAttribute, &status);
    if (enabled && !enabled.boolValue) return NO;
    NSString *role = readAX(element, kAXRoleAttribute, &status);
    // Rich editors and contenteditable views can have a generic AX role.
    // Query writability only, without requesting the selection or value.
    Boolean writable = false;
    AXUIElementRef field = (__bridge AXUIElementRef)element;
    if (AXUIElementIsAttributeSettable(field, kAXSelectedTextAttribute, &writable) == kAXErrorSuccess &&
        writable) return YES;
    if (![role isEqualToString:NSAccessibilityTextFieldRole] &&
        ![role isEqualToString:NSAccessibilityTextAreaRole] &&
        ![role isEqualToString:NSAccessibilityComboBoxRole]) return NO;
    // Secure fields can omit the value attribute entirely.
    status = AXUIElementIsAttributeSettable(field, kAXValueAttribute, &writable);
    return missingAttribute(status) || (status == kAXErrorSuccess && writable);
}

// Never use an AX object from a different process as evidence for this editor.
static id ownedAX(id element, pid_t owner, StickAXFocus *focus) {
    if (!element || CFGetTypeID((__bridge CFTypeRef)element) != AXUIElementGetTypeID()) return nil;
    pid_t pid = 0;
    if (AXUIElementGetPid((__bridge AXUIElementRef)element, &pid) != kAXErrorSuccess) return nil;
    if (pid == owner) return element;
    focus.foreign = YES;
    return nil;
}


@interface StickShelfWindow : NSPanel
@property BOOL allowsSearchFocus;
@end
@implementation StickShelfWindow
- (BOOL)canBecomeKeyWindow { return self.allowsSearchFocus; }
- (BOOL)canBecomeMainWindow { return NO; }
@end

static NSColor *rgb(unsigned hex) {
    return [NSColor colorWithSRGBRed:((hex >> 16) & 255) / 255.
                               green:((hex >> 8) & 255) / 255.
                                blue:(hex & 255) / 255.
                               alpha:1.];
}
static NSString *typeNames[] = {@"全部", @"文本", @"链接", @"图片", @"颜色"};
static void label(NSString *text, NSRect box, CGFloat size, BOOL bold, unsigned color, BOOL wrap) {
    NSMutableParagraphStyle *style = [NSMutableParagraphStyle new];
    style.lineBreakMode = wrap ? NSLineBreakByCharWrapping : NSLineBreakByTruncatingTail;
    [text drawWithRect:box
               options:NSStringDrawingUsesLineFragmentOrigin | NSStringDrawingTruncatesLastVisibleLine
            attributes:@{
                NSFontAttributeName :
                    [NSFont systemFontOfSize:size weight:bold ? NSFontWeightSemibold : NSFontWeightRegular],
                NSForegroundColorAttributeName : rgb(color),
                NSParagraphStyleAttributeName : style
            }];
}
@interface StickTile : NSButton
@property NSInteger kind;
@property(copy) NSString *sourceName, *detail, *age, *preview;
@property(strong) NSImage *thumbnail, *sourceIcon;
@end
@implementation StickTile
- (BOOL)isFlipped {
    return YES;
}
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}
- (void)drawRect:(NSRect)dirty {
    BOOL selected = self.state == NSControlStateValueOn;
    CGFloat w = NSWidth(self.bounds);
    NSBezierPath *path = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(self.bounds, 1, 1)
                                                         xRadius:14
                                                         yRadius:14];
    [NSColor.whiteColor setFill];
    [path fill];
    [rgb(selected ? 0xff7b85 : 0xe6e7eb) setStroke];
    path.lineWidth = selected ? 2 : 1;
    [path stroke];
    if (self.sourceIcon) {
        [self.sourceIcon drawInRect:NSMakeRect(13, 10, 16, 16)
                           fromRect:NSZeroRect
                          operation:NSCompositingOperationSourceOver
                           fraction:1
                     respectFlipped:YES
                              hints:nil];
    } else {
        unsigned icons[] = {0, 0x6f70c2, 0x3689d8, 0x0ca184, 0xf08e26};
        [rgb(icons[self.kind]) setFill];
        [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(13, 10, 16, 16) xRadius:4 yRadius:4] fill];
        NSString *marks[] = {@"", @"T", @"↗", @"▧", @"#"};
        label(marks[self.kind], NSMakeRect(16, 10, 14, 16), 11, YES, 0xffffff, NO);
    }
    label(self.sourceName, NSMakeRect(35, 10, w - 47, 18), 12, NO, 0x656670, NO);
    label(typeNames[self.kind], NSMakeRect(13, 133, 45, 18), 11, NO, 0x71727b, NO);
    CGFloat ageWidth =
        [self.age sizeWithAttributes:@{NSFontAttributeName : [NSFont systemFontOfSize:11]}].width;
    label(self.age, NSMakeRect(w - 14 - ageWidth, 133, ageWidth + 2, 18), 11, NO, 0x71727b, NO);
    NSRect body = NSMakeRect(13, 36, w - 26, 89);
    if (self.kind == ST_IMAGE && self.thumbnail) {
        NSSize size = self.thumbnail.size;
        CGFloat scale = MIN(body.size.width / size.width, body.size.height / size.height);
        body = NSInsetRect(body, (NSWidth(body) - size.width * scale) / 2,
                           (NSHeight(body) - size.height * scale) / 2);
        [NSGraphicsContext saveGraphicsState];
        [[NSBezierPath bezierPathWithRoundedRect:body xRadius:7 yRadius:7] addClip];
        [self.thumbnail drawInRect:body
                          fromRect:NSZeroRect
                         operation:NSCompositingOperationSourceOver
                          fraction:1
                    respectFlipped:YES
                             hints:nil];
        [NSGraphicsContext restoreGraphicsState];
    } else if (self.kind == ST_COLOR) {
        unsigned value = (unsigned)strtoul(self.detail.UTF8String + 1, NULL, 16);
        CGFloat opacity = self.detail.length == 9 ? (value & 255) / 255. : 1;
        NSBezierPath *chip = [NSBezierPath bezierPathWithRoundedRect:NSMakeRect(13, 36, w - 26, 64)
                                                             xRadius:8
                                                             yRadius:8];
        [[rgb(self.detail.length == 9 ? value >> 8 : value) colorWithAlphaComponent:opacity] setFill];
        [chip fill];
        [rgb(0xe6e7eb) setStroke];
        [chip stroke];
        label(self.preview, NSMakeRect(13, 105, w - 26, 20), 13, YES, 0x202227, NO);
    } else if (self.kind == ST_LINK) {
        label(self.detail, NSMakeRect(13, 36, w - 26, 20), 13, YES, 0x202227, NO);
        label(self.preview, NSMakeRect(13, 58, w - 26, 67), 13, NO, 0xd43c49, YES);
    } else
        label(self.preview, body, 13, NO, 0x202227, YES);
}
@end
@interface StickChip : NSButton
@end
@implementation StickChip
- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}
- (void)drawRect:(NSRect)dirty {
    BOOL selected = self.state == NSControlStateValueOn;
    [rgb(selected ? 0xe8414e : 0xefeff2) setFill];
    [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:8 yRadius:8] fill];
    NSDictionary *attributes = @{
        NSFontAttributeName : [NSFont systemFontOfSize:13 weight:NSFontWeightMedium],
        NSForegroundColorAttributeName : selected ? NSColor.whiteColor : rgb(0x575861)
    };
    NSSize size = [self.title sizeWithAttributes:attributes];
    [self.title drawAtPoint:NSMakePoint((NSWidth(self.bounds) - size.width) / 2,
                                        (NSHeight(self.bounds) - size.height) / 2)
             withAttributes:attributes];
}
@end

// Keep the thumb in the existing margin, outside the clip view. AppKit's
// legacy scrollers would otherwise shrink the viewport when tiles overflow.
@interface StickScrollBar : NSView
@property (weak) NSScrollView *scroll;
@property BOOL vertical;
@property CGFloat grabOffset;
@end

@implementation StickScrollBar
- (BOOL)acceptsFirstMouse:(NSEvent *)event { return YES; }
- (CGFloat)length:(NSRect)r { return _vertical ? NSHeight(r) : NSWidth(r); }
- (CGFloat)origin:(NSRect)r { return _vertical ? NSMinY(r) : NSMinX(r); }
- (CGFloat)range {
    return [self length:_scroll.documentView.frame] - [self length:_scroll.contentView.bounds];
}
- (NSRect)thumb {
    NSRect clip = _scroll.contentView.bounds;
    CGFloat range = self.range, track = [self length:self.bounds];
    if (range <= 0 || track <= 0) return NSZeroRect;
    CGFloat size = MIN(track, MAX(28, round(track * [self length:clip] / [self length:_scroll.documentView.frame])));
    CGFloat start = round((track - size) * MIN(1, MAX(0, [self origin:clip] / range)));
    return _vertical ? NSMakeRect(4, start, 3, size) : NSMakeRect(start, 3, size, 3);
}
- (void)drawRect:(NSRect)dirty {
    [rgb(0xbcbec6) setFill];
    [[NSBezierPath bezierPathWithRoundedRect:self.thumb xRadius:1.5 yRadius:1.5] fill];
}
- (void)moveTo:(CGFloat)offset {
    CGFloat value = MAX(0, MIN(self.range, offset));
    [_scroll.documentView scrollPoint:_vertical ? NSMakePoint(0, value) : NSMakePoint(value, 0)];
}
- (CGFloat)position:(NSEvent *)event {
    NSPoint p = [self convertPoint:event.locationInWindow fromView:nil];
    return _vertical ? p.y : p.x;
}
- (void)mouseDown:(NSEvent *)event {
    NSRect thumb = self.thumb;
    _grabOffset = [self position:event] - [self origin:thumb];
    if (_grabOffset < 0 || _grabOffset > [self length:thumb]) {
        _grabOffset = [self length:thumb] / 2;
        [self mouseDragged:event];
    }
}
- (void)mouseDragged:(NSEvent *)event {
    CGFloat travel = [self length:self.bounds] - [self length:self.thumb];
    if (travel > 0) [self moveTo:([self position:event] - _grabOffset) * self.range / travel];
}
- (void)scrollWheel:(NSEvent *)event {
    CGFloat dx = event.scrollingDeltaX, dy = event.scrollingDeltaY;
    // The document is unflipped. A regular vertical wheel also navigates a row.
    CGFloat delta = _vertical ? dy : -(fabs(dx) > fabs(dy) ? dx : dy);
    [self moveTo:[self origin:_scroll.contentView.bounds] + delta * (event.hasPreciseScrollingDeltas ? 1 : 32)];
}
@end

@interface StickShelfScroll : NSScrollView
@property (strong) StickScrollBar *bar;
@end
@implementation StickShelfScroll
- (void)reflectScrolledClipView:(NSClipView *)clip {
    [super reflectScrolledClipView:clip];
    _bar.hidden = _bar.range <= 0;
    _bar.needsDisplay = YES;
}
- (void)scrollWheel:(NSEvent *)event { [_bar scrollWheel:event]; }
@end

// A nonactivating panel can temporarily borrow keyboard focus for its field
// editor. Ordering it out returns keyboard focus through the window server.
@interface StickShelf : NSObject <NSSearchFieldDelegate, NSWindowDelegate> {
    StickShelfWindow *_panel;
    NSButton *_searchButton;
    NSSearchField *_search;
    StickShelfScroll *_scroll;
    id _localClick, _globalClick;
    NSTextField *_hint, *_count;
    NSMutableArray<StickChip *> *_filters;
    NSButton *_settings, *_previous, *_next, *_enableAccess;
    NSScreen *_display;
    NSInteger _edge, _offset, _total;
    BOOL _copyOnly;
    NSInteger _filter;
    NSMutableArray<NSNumber *> *_ids;
    NSMutableArray<NSButton *> *_cards;
    NSInteger _selection;
    NSString *_loadedQuery;
    NSRunningApplication *_target;
    id _axApp, _axSystem;
    StickAXFocus *_origin;
    BOOL _searched;
    NSUInteger _generation;
    EventHandlerRef _handler;
    EventHotKeyRef _keys[11];
    UInt32 _firstKey;
    NSTimer *_watch, *_debounce;
}
- (BOOL)toggle;
- (BOOL)handleKey:(UInt32)identifier;
@end

static id stickAttribute(id element, CFStringRef attribute) {
    if (!element) return nil;
    CFTypeRef value = NULL;
    AXUIElementCopyAttributeValue((__bridge AXUIElementRef)element, attribute, &value);
    return CFBridgingRelease(value);
}

static OSStatus stickHotKey(EventHandlerCallRef next, EventRef event, void *context) {
    EventHotKeyID key = {0};
    if (GetEventParameter(event, kEventParamDirectObject, typeEventHotKeyID,
                          NULL, sizeof(key), NULL, &key) != noErr || key.signature != 'StQP')
        return eventNotHandledErr;
    return [(__bridge StickShelf *)context handleKey:key.id] ? noErr : eventNotHandledErr;
}

static NSImage *cardImage(const unsigned char *rgba, int width, int height) {
    if (!rgba) return nil;
    NSBitmapImageRep *rep =
        [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                pixelsWide:width
                                                pixelsHigh:height
                                             bitsPerSample:8
                                           samplesPerPixel:4
                                                  hasAlpha:YES
                                                  isPlanar:NO
                                            colorSpaceName:NSDeviceRGBColorSpace
                                              bitmapFormat:NSBitmapFormatAlphaNonpremultiplied
                                               bytesPerRow:width * 4
                                              bitsPerPixel:32];
    if (!rep) return nil;
    memcpy(rep.bitmapData, rgba, width * height * 4);
    NSImage *image = [[NSImage alloc] initWithSize:NSMakeSize(width, height)];
    [image addRepresentation:rep];
    return image;
}

static void stickRow(void *context, const StickCard *value) {
    StickTile *card = [[StickTile alloc] initWithFrame:NSMakeRect(0, 3, 210, 158)];
    card.bordered = NO;
    card.kind = value->kind;
    card.preview = @(value->text);
    card.sourceName = @(value->source);
    card.detail = @(value->detail);
    card.age = @(value->age);
    card.toolTip = card.preview;
    [card setAccessibilityLabel:[NSString stringWithFormat:@"%@ %@ %@", card.sourceName, typeNames[card.kind],
                                                           card.preview]];
    card.thumbnail = cardImage(value->pixels, value->width, value->height);
    card.sourceIcon = cardImage(value->icon, 32, 32);
    [(__bridge NSMutableArray *)context addObject:@[ @(value->id), card ]];
}

@implementation StickShelf
- (void)buildWindow {
    _panel = [[StickShelfWindow alloc]
        initWithContentRect:NSMakeRect(0, 0, 600, 260)
                  styleMask:NSWindowStyleMaskNonactivatingPanel | NSWindowStyleMaskBorderless
                    backing:NSBackingStoreBuffered
                      defer:NO];
    _panel.title = @"快速粘贴";
    _panel.titleVisibility = NSWindowTitleHidden;
    _panel.titlebarAppearsTransparent = YES;
    _panel.floatingPanel = YES;
    _panel.level = NSFloatingWindowLevel;
    _panel.hidesOnDeactivate = NO;
    _panel.becomesKeyOnlyIfNeeded = YES;
    _panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                NSWindowCollectionBehaviorFullScreenAuxiliary;
    _panel.delegate = self;
    NSView *content = _panel.contentView;
    _panel.opaque = NO;
    _panel.backgroundColor = NSColor.clearColor;
    _panel.hasShadow = YES;
    _panel.appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
    content.wantsLayer = YES;
    content.layer.backgroundColor = rgb(0xfafafc).CGColor;
    content.layer.cornerRadius = 20;
    content.layer.masksToBounds = YES;
    _searchButton = [[StickChip alloc] init];
    _searchButton.title = @"搜索剪贴板     ⌘ F";
    _searchButton.bordered = NO;
    _searchButton.target = self;
    _searchButton.action = @selector(startSearch:);
    [content addSubview:_searchButton];
    _search = [[NSSearchField alloc] init];
    _search.placeholderString = @"搜索剪贴板";
    _search.delegate = self;
    [content addSubview:_search];
    _filters = [NSMutableArray new];
    for (int i = 0; i < ST_TYPES; i++) {
        StickChip *chip = [[StickChip alloc] init];
        chip.title = typeNames[i];
        chip.tag = i;
        chip.bordered = NO;
        chip.target = self;
        chip.action = @selector(changeType:);
        [_filters addObject:chip];
        [content addSubview:chip];
    }
    _settings = [NSButton buttonWithTitle:@"⚙" target:self action:@selector(settings:)];
    _settings.font = [NSFont systemFontOfSize:19];
    _settings.bordered = NO;
    _settings.toolTip = @"设置";
    [content addSubview:_settings];
    _previous = [NSButton buttonWithTitle:@"‹" target:self action:@selector(turnPage:)];
    _next = [NSButton buttonWithTitle:@"›" target:self action:@selector(turnPage:)];
    for (NSButton *button in @[ _previous, _next ]) {
        button.tag = button == _previous ? -1 : 1;
        button.toolTip = button == _previous ? @"上一页" : @"下一页";
        button.font = [NSFont systemFontOfSize:19];
        button.bordered = NO;
        [content addSubview:button];
    }
    _count = [NSTextField labelWithString:@""];
    _hint = [NSTextField labelWithString:@""];
    _enableAccess = [NSButton buttonWithTitle:@"开启辅助功能" target:self action:@selector(enableAccess:)];
    _enableAccess.bordered = NO;
    _enableAccess.font = [NSFont systemFontOfSize:12 weight:NSFontWeightMedium];
    _enableAccess.contentTintColor = rgb(0xd43c49);
    [content addSubview:_enableAccess];
    for (NSTextField *label in @[ _count, _hint ]) {
        label.font = [NSFont systemFontOfSize:12];
        label.textColor = rgb(0x666873);
        [content addSubview:label];
    }
    _count.alignment = NSTextAlignmentRight;
    _scroll = [StickShelfScroll new];
    _scroll.drawsBackground = NO;
    _scroll.bar = [StickScrollBar new];
    _scroll.bar.scroll = _scroll;
    [content addSubview:_scroll];
    [content addSubview:_scroll.bar];
}
- (void)layoutShelf:(CGFloat)width {
    BOOL side = _edge >= ST_LEFT;
    CGFloat height = NSHeight(_panel.contentView.bounds);
    CGFloat step = side ? (width - 27) / ST_TYPES : MIN(56, MAX(40, (width - 300) / ST_TYPES));
    CGFloat field = side ? width - 166 : MIN(266, MAX(90, width - 153 - step * ST_TYPES));
    _searchButton.frame = NSMakeRect(16, height - 45, field, 30);
    _search.frame = NSMakeRect(16, height - 43, field, 26);
    for (StickChip *chip in _filters)
        chip.frame =
            NSMakeRect((side ? 16 : 26 + field) + chip.tag * step, height - (side ? 84 : 45), step - 5, 30);
    _settings.frame = NSMakeRect(width - 46, height - 45, 32, 30);
    _count.frame = NSMakeRect(width - 141, height - 41, 90, 20);
    _scroll.frame = NSMakeRect(16, 41, width - 32, height - (side ? 135 : 96));
    _scroll.bar.vertical = side;
    _scroll.bar.frame = side ? NSMakeRect(width - 14, 41, 11, NSHeight(_scroll.frame))
                             : NSMakeRect(16, 35, width - 32, 9);
    _enableAccess.frame = NSMakeRect(width - 170, 9, 92, 23);
    _hint.frame = NSMakeRect(18, 12, width - (_enableAccess.hidden ? 92 : 188), 19);
    _previous.frame = NSMakeRect(width - 73, 8, 28, 27);
    _next.frame = NSMakeRect(width - 43, 8, 28, 27);
}

- (void)turnPage:(NSButton *)sender {
    if ([(NSTextView *)_search.currentEditor hasMarkedText]) return;
    NSInteger next = _offset + sender.tag * 20;
    if (next < 0 || next >= _total) return;
    _offset = next;
    [self reload];
}
- (void)moveBy:(NSInteger)delta {
    NSInteger index = _selection + delta;
    if (index >= (NSInteger)_cards.count && _offset + 20 < _total)
        [self turnPage:_next];
    else if (index < 0 && _offset) {
        [self turnPage:_previous];
        [self selectIndex:(NSInteger)_cards.count - 1];
    } else
        [self selectIndex:index];
}
- (void)settings:(id)sender {
    [self dismiss];
    stick_panel_settings();
}
- (void)enableAccess:(id)sender {
    [self dismiss];
    if (!stick_open_paste_settings()) stick_panel_settings();
}
- (void)changeType:(NSButton *)sender {
    if ([(NSTextView *)_search.currentEditor hasMarkedText]) return;
    _offset = 0;
    _filter = sender.tag;
    [self reload];
}
- (void)removeCard {
    if (!_ids.count || _panel.allowsSearchFocus) return;
    NSInteger index = _selection;
    if (!stick_panel_delete(_ids[index].longLongValue)) {
        [self fail:@"删除记录失败"];
        return;
    }
    if ([self reload]) [self selectIndex:index];
}

- (BOOL)sameApplication {
    return _target && !_target.terminated &&
        NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == _target.processIdentifier;
}

- (StickAXFocus *)readFocus {
    StickAXFocus *focus = [StickAXFocus new];
    if (!AXIsProcessTrusted()) { focus.blocked = YES; return focus; }
    pid_t pid = _target.processIdentifier;
    AXError systemStatus, appStatus;
    __attribute__((objc_precise_lifetime)) id sysInput = readAX(_axSystem, kAXFocusedUIElementAttribute, &systemStatus);
    __attribute__((objc_precise_lifetime)) id appInput = readAX(_axApp, kAXFocusedUIElementAttribute, &appStatus);
    // The window server may still report our field editor immediately after
    // orderOut:. Only the original system focus confirms search restoration.
    if (_searched) {
        pid_t systemPID = 0;
        if (!sysInput || CFGetTypeID((__bridge CFTypeRef)sysInput) != AXUIElementGetTypeID() ||
            AXUIElementGetPid((__bridge AXUIElementRef)sysInput, &systemPID) != kAXErrorSuccess ||
            systemPID == NSRunningApplication.currentApplication.processIdentifier) return focus;
    }
    sysInput = ownedAX(sysInput, pid, focus);
    appInput = ownedAX(appInput, pid, focus);
    bool conflict = false;
    focus.input = (__bridge id)stickFocusSource((__bridge void *)sysInput, (__bridge void *)appInput,
                                                sameAX, &conflict);
    __attribute__((objc_precise_lifetime)) id elementWindow = ownedAX(stickAttribute(focus.input, kAXWindowAttribute), pid, focus);
    __attribute__((objc_precise_lifetime)) id appWindow = ownedAX(stickAttribute(_axApp, kAXFocusedWindowAttribute), pid, focus);
    focus.window = (__bridge id)stickFocusSource((__bridge void *)elementWindow, (__bridge void *)appWindow,
                                                 sameAX, &conflict);
    focus.foreign |= conflict;
    focus.windowOnly = !_searched && missingAttribute(systemStatus) && missingAttribute(appStatus);
    if (focus.input && (sameAX((__bridge void *)focus.input, (__bridge void *)_axApp) ||
        (focus.window && sameAX((__bridge void *)focus.input, (__bridge void *)focus.window)))) {
        focus.input = nil;
        focus.windowOnly = !_searched;
    }
    if (focus.input && !isTextTarget(focus.input)) focus.input = nil;
    return focus;
}

- (StickFocusDecision)decision {
    if (![self sameApplication]) return StickChanged;
    __attribute__((objc_precise_lifetime)) StickAXFocus *now = [self readFocus];
    return stickFocusDecision(_origin.evidence, now.evidence, sameAX);
}

- (NSScreen *)targetScreen {
    CGPoint point;
    CGSize size;
    id position = stickAttribute(_origin.window, kAXPositionAttribute);
    id extent = stickAttribute(_origin.window, kAXSizeAttribute);
    NSArray<NSScreen *> *screens = NSScreen.screens;
    NSScreen *best = screens.firstObject;
    if (position && extent &&
        CFGetTypeID((__bridge CFTypeRef)position) == AXValueGetTypeID() &&
        CFGetTypeID((__bridge CFTypeRef)extent) == AXValueGetTypeID() &&
        AXValueGetValue((__bridge AXValueRef)position, kAXValueCGPointType, &point) &&
        AXValueGetValue((__bridge AXValueRef)extent, kAXValueCGSizeType, &size)) {
        NSRect bounds = NSMakeRect(point.x, NSMaxY(best.frame) - point.y - size.height,
                                   size.width, size.height);
        CGFloat largest = 0;
        for (NSScreen *screen in screens) {
            NSRect intersection = NSIntersectionRect(bounds, screen.frame);
            CGFloat area = intersection.size.width * intersection.size.height;
            if (area > largest) { largest = area; best = screen; }
        }
    }
    return best;
}

- (void)unregisterKeys {
    for (NSUInteger i = 0; i < 11; ++i) {
        if (_keys[i]) UnregisterEventHotKey(_keys[i]);
        _keys[i] = NULL;
    }
    if (_handler) RemoveEventHandler(_handler);
    _handler = NULL;
}

- (void)handleClickInWindow:(NSWindow *)window type:(NSEventType)type {
    if (window == _panel || window.parentWindow == _panel) return;
    // The menu bar icon already toggles on mouse-up.
    if (type == NSEventTypeLeftMouseDown && window.level == NSStatusWindowLevel) return;
    [self dismiss];
}

- (void)watchOutsideClicks {
    NSEventMask down = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown;
    _localClick = [NSEvent addLocalMonitorForEventsMatchingMask:down handler:^NSEvent *(NSEvent *event) {
        [self handleClickInWindow:event.window type:event.type];
        return event;
    }];
    // Browsing leaves the editor active, so a click in that very same editor
    // may produce neither a window deactivation nor an accessibility change.
    _globalClick = [NSEvent addGlobalMonitorForEventsMatchingMask:down handler:^(NSEvent *event) {
        [self handleClickInWindow:nil type:event.type];
    }];
}

- (void)dismiss {
    if (_localClick) [NSEvent removeMonitor:_localClick];
    if (_globalClick) [NSEvent removeMonitor:_globalClick];
    _localClick = _globalClick = nil;
    [_watch invalidate];
    [_debounce invalidate];
    _watch = _debounce = nil;
    [self unregisterKeys];
    [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:self];
    _panel.allowsSearchFocus = NO;
    [_panel orderOut:nil];
    _target = nil;
    _axApp = _axSystem = nil;
    _origin = nil;
    _searched = NO;
    ++_generation;
    _loadedQuery = nil;
    _search.stringValue = @"";
    _scroll.documentView = nil;
    _cards = nil;
    _ids = nil;
}

- (BOOL)fail:(NSString *)message {
    [self dismiss];
    stick_panel_error(message.UTF8String);
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"无法快速粘贴";
    alert.informativeText = message;
    [alert addButtonWithTitle:@"好"];
    [alert.window setLevel:NSFloatingWindowLevel];
    [alert runModal];
    return NO;
}

- (void)selectIndex:(NSInteger)index {
    if (!_cards.count) return;
    _selection = MAX(0, MIN(index, (NSInteger)_cards.count - 1));
    for (NSButton *button in _cards) button.state = button.tag == _selection ? NSControlStateValueOn : NSControlStateValueOff;
    // Include the outer padding at either end. Scrolling just the first
    // tile into view would lose its three-point inset on a tall document.
    if (_selection == 0 || _selection == (NSInteger)_cards.count - 1) {
        BOOL atMax = (_selection == 0) == _scroll.bar.vertical;
        [_scroll.bar moveTo:atMax ? _scroll.bar.range : 0];
    } else {
        [_cards[_selection] scrollRectToVisible:_cards[_selection].bounds];
    }
    _count.stringValue =
        [NSString stringWithFormat:@"%ld / %ld", (long)(_offset + _selection + 1), (long)_total];
}

- (BOOL)reload {
    NSString *query = _panel.allowsSearchFocus ? _search.stringValue : @"";
    if (![_loadedQuery isEqualToString:query]) _offset = 0;
    NSMutableArray *rows = [NSMutableArray new];
    int total = 0;
    if (!stick_panel_query(query.UTF8String, [query lengthOfBytesUsingEncoding:NSUTF8StringEncoding],
                           (int)_filter, (int)_offset, (__bridge void *)rows, stickRow, &total))
        return [self fail:@"无法读取剪贴记录。请打开主窗口检查数据库后重试。"];
    for (StickChip *button in _filters) {
        button.state = button.tag == _filter ? NSControlStateValueOn : NSControlStateValueOff;
        button.needsDisplay = YES;
    }
    _total = total;
    if (!rows.count && _offset) {
        _offset = total ? (total - 1) / 20 * 20 : 0;
        return [self reload];
    }
    _previous.hidden = _next.hidden = total <= 20;
    _previous.enabled = _offset > 0;
    _next.enabled = _offset + 20 < total;
    _count.stringValue = @"0 / 0";
    _loadedQuery = [query copy];
    _ids = [NSMutableArray new];
    _cards = [NSMutableArray new];
    CGFloat width = _scroll.contentSize.width;
    CGFloat height = _scroll.contentSize.height;
    if (_edge >= ST_LEFT)
        height = MAX(height, rows.count * 168);
    else
        width = MAX(width, rows.count * 220);
    NSView *strip = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, width, height)];
    for (NSArray *row in rows) {
        StickTile *card = row[1];
        card.target = self;
        card.action = @selector(clickCard:);
        card.tag = _cards.count;
        if (_edge >= ST_LEFT)
            card.frame = NSMakeRect(0, height - 161 - card.tag * 168, width, 158);
        else
            [card setFrameOrigin:NSMakePoint(card.tag * 220, 3)];
        [strip addSubview:card];
        [_ids addObject:row[0]];
        [_cards addObject:card];
    }
    if (!rows.count) {
        NSTextField *empty =
            [NSTextField labelWithString:(query.length || _filter) ? @"没有匹配的记录" : @"暂无剪贴记录"];
        [empty sizeToFit];
        [empty
            setFrameOrigin:NSMakePoint((NSWidth(strip.bounds) - NSWidth(empty.frame)) / 2, height / 2 - 8)];
        [strip addSubview:empty];
    }
    _scroll.documentView = strip;
    [_scroll reflectScrolledClipView:_scroll.contentView];
    [self selectIndex:0];
    return YES;
}

- (void)clickCard:(NSButton *)sender {
    if ([(NSTextView *)_search.currentEditor hasMarkedText]) return;
    if (![self sameApplication]) { [self dismiss]; return; }
    [self selectIndex:sender.tag];
    if (NSApp.currentEvent.clickCount == 2) [self paste];
}

- (void)paste {
    if ([(NSTextView *)_search.currentEditor hasMarkedText]) return;
    if (![self sameApplication]) { [self dismiss]; return; }
    if (_panel.allowsSearchFocus && ![_loadedQuery isEqualToString:_search.stringValue] && ![self reload]) return;
    if (!_ids.count) { NSBeep(); return; }
    int64_t item = _ids[_selection].longLongValue;
    [self unregisterKeys];
    [_watch invalidate];
    _panel.allowsSearchFocus = NO;
    [_panel orderOut:nil];
    [self finishPaste:item deadline:NSProcessInfo.processInfo.systemUptime + (_searched ? 1.25 : 0)];
}

- (void)showPasteToast:(NSString *)message {
    // One non-activating notice on the same screen as the shelf. A new
    // selection replaces the previous notice and owns its own fade timer.
    static NSPanel *current;
    [current orderOut:nil];
    NSScreen *screen = _display ?: NSScreen.mainScreen;
    if (!screen) return;
    NSRect area = screen.visibleFrame;
    NSTextField *label = [NSTextField labelWithString:message];
    label.font = [NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
    label.textColor = NSColor.whiteColor;
    label.alignment = NSTextAlignmentCenter;
    [label sizeToFit];
    CGFloat width = MIN(NSWidth(area) - 16, ceil(NSWidth(label.frame)) + 32);
    NSRect frame = NSMakeRect(round(NSMidX(area) - width / 2), NSMaxY(area) - 48, width, 34);
    NSPanel *toast = [[NSPanel alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    current = toast;
    toast.level = NSStatusWindowLevel;
    toast.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
        NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle;
    toast.hidesOnDeactivate = NO;
    toast.ignoresMouseEvents = YES;
    toast.opaque = NO;
    toast.backgroundColor = NSColor.clearColor;
    toast.contentView.wantsLayer = YES;
    toast.contentView.layer.backgroundColor = [NSColor colorWithWhite:0.11 alpha:0.94].CGColor;
    toast.contentView.layer.cornerRadius = 17;
    label.frame = NSMakeRect(16, round((34 - NSHeight(label.frame)) / 2), width - 32, NSHeight(label.frame));
    [toast.contentView addSubview:label];
    toast.alphaValue = 0;
    [toast orderFrontRegardless];
    [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
        context.duration = 0.12;
        [[toast animator] setAlphaValue:1];
    } completionHandler:nil];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 840 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
        if (current != toast) return;
        [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
            context.duration = 0.16;
            [[toast animator] setAlphaValue:0];
        } completionHandler:^{
            [toast orderOut:nil];
            if (current == toast) current = nil;
        }];
    });
}

- (BOOL)sendPaste {
    CGEventRef down = CGEventCreateKeyboardEvent(NULL, kVK_ANSI_V, true);
    CGEventRef up = CGEventCreateKeyboardEvent(NULL, kVK_ANSI_V, false);
    BOOL send = down && up && [self decision] == StickVerified && [self sameApplication] &&
        stick_paste_access() == StickPasteReady;
    if (send) {
        CGEventSetFlags(down, kCGEventFlagMaskCommand);
        CGEventSetFlags(up, kCGEventFlagMaskCommand);
        CGEventPostToPid(_target.processIdentifier, down);
        CGEventPostToPid(_target.processIdentifier, up);
    }
    if (down) CFRelease(down);
    if (up) CFRelease(up);
    return send;
}

- (void)finishPaste:(int64_t)item deadline:(NSTimeInterval)deadline {
    if (![self sameApplication]) { [self dismiss]; return; }
    StickFocusDecision state = _copyOnly ? StickUnknown : [self decision];
    if (!_copyOnly && _searched && NSProcessInfo.processInfo.systemUptime < deadline &&
        state == StickUnknown && _origin.input) {
        NSUInteger generation = _generation;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
            if (generation == self->_generation) [self finishPaste:item deadline:deadline];
        });
        return;
    }
    if (![self sameApplication]) { [self dismiss]; return; }
    // Always copy once on an explicit selection. Sending ⌘V additionally
    // requires the same editable field before and after the clipboard write.
    BOOL copied = stick_panel_copy(item);
    BOOL sent = copied && state == StickVerified && [self sendPaste];
    [self dismiss];
    if (!copied) [self showPasteToast:@"复制失败，请重新选择"];
    else if (!sent) {
        int access = stick_paste_access();
        [self showPasteToast:access == StickMissingAX ? @"已复制 · ⌘V 粘贴 · 请开启辅助功能" :
                             access == StickWaitingForEvents ? @"已复制 · ⌘V 粘贴 · 请重启 Stick" :
                             @"已复制，按 ⌘V 粘贴"];
    }
}

- (void)startSearch:(id)sender {
    if (![self sameApplication]) { [self dismiss]; return; }
    [self unregisterKeys];
    _searched = YES;
    _panel.allowsSearchFocus = YES;
    _hint.stringValue =
        _copyOnly ? @"↵  复制      ⌘V  手动粘贴" : @"↑ ↓  选择      ↵  粘贴      Esc  关闭";
    _searchButton.hidden = YES;
    _search.hidden = NO;
    [_panel makeKeyWindow];
    if (![_panel makeFirstResponder:_search] || !_panel.keyWindow || !_search.currentEditor)
        [self fail:@"无法聚焦搜索框，请返回编辑器并重新打开快速粘贴。"];
}

- (void)controlTextDidChange:(NSNotification *)notification {
    [_debounce invalidate];
    if ([(NSTextView *)_search.currentEditor hasMarkedText]) return;
    _debounce = [NSTimer scheduledTimerWithTimeInterval:0.12 repeats:NO block:^(NSTimer *timer) {
        if (self->_panel.visible && ![(NSTextView *)self->_search.currentEditor hasMarkedText])
            [self reload];
    }];
}

- (BOOL)control:(NSControl *)control textView:(NSTextView *)view doCommandBySelector:(SEL)command {
    if (view.hasMarkedText) return NO;
    if (command == @selector(insertNewline:)) [self paste];
    else if (command == @selector(cancelOperation:)) [self dismiss];
    else if (command == @selector(moveUp:))
        [self moveBy:-1];
    else if (command == @selector(moveDown:) || command == @selector(insertTab:))
        [self moveBy:1];
    else return NO;
    return YES;
}

- (void)windowDidResignKey:(NSNotification *)notification {
    if (_panel.allowsSearchFocus) [self dismiss];
}

- (void)activated:(NSNotification *)notification {
    NSRunningApplication *app = notification.userInfo[NSWorkspaceApplicationKey];
    if (app.processIdentifier != _target.processIdentifier) [self dismiss];
}

- (BOOL)handleKey:(UInt32)identifier {
    UInt32 offset = identifier - _firstKey;
    if (!_panel.visible || _panel.allowsSearchFocus || offset >= 11) return NO;
    if (![self sameApplication]) { [self dismiss]; return YES; }
    switch (offset) {
        case 0:
            [self moveBy:-1];
            break;
        case 1:
            [self moveBy:1];
            break;
        case 2: [self paste]; break;
        case 3: [self dismiss]; break;
        case 4: [self startSearch:nil]; break;
        case 5:
            if (_offset + _selection + 1 == _total) {
                _offset = 0;
                [self reload];
            } else
                [self moveBy:1];
            break;
        case 7:
            [self moveBy:-1];
            break;
        case 8:
            [self moveBy:1];
            break;
        case 9:
            [self turnPage:_previous];
            break;
        case 10:
            [self turnPage:_next];
            break;
        case 6:
            [self removeCard];
            break;
    }
    return YES;
}

- (BOOL)toggle {
    if (_target) { [self dismiss]; return YES; }
    _target = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (!_target) _target = NSRunningApplication.currentApplication;
    _copyOnly = _target.processIdentifier == NSRunningApplication.currentApplication.processIdentifier ||
        stick_paste_access() != StickPasteReady;
    _axApp = CFBridgingRelease(AXUIElementCreateApplication(_target.processIdentifier));
    _axSystem = CFBridgingRelease(AXUIElementCreateSystemWide());
    // Set per-application timeout only. Setting it on the system-wide element
    // changes the AX timeout for every accessibility client call in this process.
    AXUIElementSetMessagingTimeout((__bridge AXUIElementRef)_axApp, 0.5);
    _origin = [self readFocus];
    if (!_panel) [self buildWindow];
    if (!_origin.input || _origin.blocked || _origin.foreign) _copyOnly = YES;
    _enableAccess.hidden = stick_paste_access() != StickMissingAX;
    _display = [self targetScreen];
    NSRect area = _display.visibleFrame;
    _edge = stick_panel_edge();
    BOOL side = _edge >= ST_LEFT;
    CGFloat width = MIN(side ? 360 : 1360, MAX(0, NSWidth(area) - 24));
    CGFloat height = MIN(side ? 840 : 260, MAX(0, NSHeight(area) - 24));
    CGFloat x = _edge == ST_LEFT    ? NSMinX(area) + 12
                : _edge == ST_RIGHT ? NSMaxX(area) - 12 - width
                                    : NSMidX(area) - width / 2;
    CGFloat y = side              ? NSMidY(area) - height / 2
                : _edge == ST_TOP ? NSMaxY(area) - height - 12
                                  : NSMinY(area) + 12;
    [_panel setFrame:NSMakeRect(x, y, width, height) display:NO];
    _filter = _offset = 0;
    [self layoutShelf:width];
    _hint.stringValue =
        _copyOnly ? @"↵  复制      ⌘V  手动粘贴"
        : side    ? @"↑ ↓  选择      ↵  粘贴      Esc  关闭"
               : @"Tab  /  ←  →   选择        ↵   复制并粘贴        ⌘ ⌫   删除        Esc   关闭";
    _search.hidden = YES;
    _searchButton.hidden = NO;
    if (![self reload]) return NO;

    EventTypeSpec type = { kEventClassKeyboard, kEventHotKeyPressed };
    if (InstallEventHandler(GetApplicationEventTarget(), stickHotKey, 1, &type,
                            (__bridge void *)self, &_handler) != noErr)
        return [self fail:@"无法监听导航快捷键，请重新启动 Stick。"];
    const UInt32 codes[] = {kVK_LeftArrow, kVK_RightArrow, kVK_Return,    kVK_Escape, kVK_ANSI_F,  kVK_Tab,
                            kVK_Delete,    kVK_UpArrow,    kVK_DownArrow, kVK_PageUp, kVK_PageDown};
    NSArray *names =
        @[ @"←", @"→", @"Return", @"Esc", @"⌘F", @"Tab", @"⌘⌫", @"↑", @"↓", @"Page Up", @"Page Down" ];
    _firstKey += 11;
    for (UInt32 i = 0; i < 11; ++i) {
        EventHotKeyID key = { 'StQP', _firstKey + i };
        if (RegisterEventHotKey(codes[i], (i == 4 || i == 6) ? cmdKey : 0, key, GetApplicationEventTarget(),
                                0, &_keys[i]) != noErr)
            return [self fail:[NSString stringWithFormat:@"无法注册 %@。请退出占用此键的快捷键工具后重试。", names[i]]];
    }
    [NSWorkspace.sharedWorkspace.notificationCenter addObserver:self selector:@selector(activated:)
        name:NSWorkspaceDidActivateApplicationNotification object:nil];
    if (![self sameApplication]) { [self dismiss]; return YES; }
    [_panel orderFrontRegardless];
    [self watchOutsideClicks];
    _watch = [NSTimer scheduledTimerWithTimeInterval:1.0 repeats:YES block:^(NSTimer *timer) {
        if (![self sameApplication] ||
            (!self->_copyOnly && !self->_searched && !stickCanBrowse([self decision]))) [self dismiss];
    }];
    return YES;
}
@end

int stick_panel_toggle(void) {
    static StickShelf *shelf;
    if (!shelf) shelf = [StickShelf new];
    return [shelf toggle] ? 1 : 0;
}
