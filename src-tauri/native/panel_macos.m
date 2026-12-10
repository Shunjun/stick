#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#import "panel.h"

@interface StickShelfWindow : NSPanel
@property BOOL allowsSearchFocus;
@end
@implementation StickShelfWindow
- (BOOL)canBecomeKeyWindow { return self.allowsSearchFocus; }
- (BOOL)canBecomeMainWindow { return NO; }
@end

// A nonactivating panel can temporarily borrow keyboard focus for its field
// editor. Ordering it out returns keyboard focus through the window server.
@interface StickShelf : NSObject <NSSearchFieldDelegate, NSWindowDelegate> {
    StickShelfWindow *_panel;
    NSButton *_searchButton;
    NSSearchField *_search;
    NSScrollView *_scroll;
    NSTextField *_hint;
    NSMutableArray<NSNumber *> *_ids;
    NSMutableArray<NSButton *> *_cards;
    NSInteger _selection;
    NSString *_loadedQuery;
    NSRunningApplication *_target;
    id _axApp, _axWindow, _axInput;
    EventHandlerRef _handler;
    EventHotKeyRef _keys[5];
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

static void stickRow(void *context, int64_t item, const char *bytes, size_t length) {
    NSString *preview = [[NSString alloc] initWithBytes:bytes length:length encoding:NSUTF8StringEncoding];
    if (preview) [(__bridge NSMutableArray *)context addObject:@[@(item), preview]];
}

@implementation StickShelf
- (void)buildWindow {
    _panel = [[StickShelfWindow alloc] initWithContentRect:NSMakeRect(0, 0, 600, 110)
        styleMask:NSWindowStyleMaskNonactivatingPanel | NSWindowStyleMaskTitled |
                  NSWindowStyleMaskFullSizeContentView
        backing:NSBackingStoreBuffered defer:NO];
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
    _searchButton = [NSButton buttonWithTitle:@"搜索  ⌘F" target:self action:@selector(startSearch:)];
    _searchButton.frame = NSMakeRect(12, 74, 112, 28);
    [content addSubview:_searchButton];
    _search = [[NSSearchField alloc] initWithFrame:NSMakeRect(12, 74, 180, 28)];
    _search.placeholderString = @"搜索剪贴记录";
    _search.delegate = self;
    [content addSubview:_search];
    _hint = [NSTextField labelWithString:@""];
    [content addSubview:_hint];
    _scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(12, 8, 576, 58)];
    _scroll.autoresizingMask = NSViewWidthSizable;
    _scroll.drawsBackground = NO;
    _scroll.hasHorizontalScroller = YES;
    _scroll.autohidesScrollers = YES;
    [content addSubview:_scroll];
}

- (BOOL)validTarget {
    if (!_target || _target.terminated ||
        NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != _target.processIdentifier)
        return NO;
    return [_axWindow isEqual:stickAttribute(_axApp, kAXFocusedWindowAttribute)] &&
           [_axInput isEqual:stickAttribute(_axApp, kAXFocusedUIElementAttribute)];
}

- (BOOL)sourceHasKeyboardFocus {
    if (![self validTarget]) return NO;
    id system = CFBridgingRelease(AXUIElementCreateSystemWide());
    return [_axInput isEqual:stickAttribute(system, kAXFocusedUIElementAttribute)];
}

- (NSScreen *)targetScreen {
    CGPoint point;
    CGSize size;
    id position = stickAttribute(_axWindow, kAXPositionAttribute);
    id extent = stickAttribute(_axWindow, kAXSizeAttribute);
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
    for (NSUInteger i = 0; i < 5; ++i) {
        if (_keys[i]) UnregisterEventHotKey(_keys[i]);
        _keys[i] = NULL;
    }
    if (_handler) RemoveEventHandler(_handler);
    _handler = NULL;
}

- (void)dismiss {
    [_watch invalidate];
    [_debounce invalidate];
    _watch = _debounce = nil;
    [self unregisterKeys];
    [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:self];
    _panel.allowsSearchFocus = NO;
    [_panel orderOut:nil];
    _target = nil;
    _axApp = _axInput = _axWindow = nil;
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
    [_cards[_selection] scrollRectToVisible:_cards[_selection].bounds];
}

- (BOOL)reload {
    NSString *query = _panel.allowsSearchFocus ? _search.stringValue : @"";
    NSMutableArray *rows = [NSMutableArray new];
    if (!stick_panel_query(query.UTF8String, [query lengthOfBytesUsingEncoding:NSUTF8StringEncoding],
                           (__bridge void *)rows, stickRow))
        return [self fail:@"无法读取剪贴记录。请打开主窗口检查数据库后重试。"];
    _loadedQuery = [query copy];
    _ids = [NSMutableArray new];
    _cards = [NSMutableArray new];
    NSView *strip = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, MAX(_scroll.contentSize.width, rows.count * 184), 48)];
    for (NSArray *row in rows) {
        NSButton *card = [NSButton buttonWithTitle:row[1] target:self action:@selector(clickCard:)];
        card.tag = _cards.count;
        card.frame = NSMakeRect(card.tag * 184, 2, 178, 44);
        card.bezelStyle = NSBezelStyleRegularSquare;
        [card setButtonType:NSButtonTypePushOnPushOff];
        [(NSButtonCell *)card.cell setLineBreakMode:NSLineBreakByTruncatingTail];
        card.toolTip = row[1];
        [strip addSubview:card];
        [_ids addObject:row[0]];
        [_cards addObject:card];
    }
    if (!rows.count) {
        NSTextField *empty = [NSTextField labelWithString:query.length ? @"没有匹配的记录" : @"暂无剪贴记录"];
        [empty setFrameOrigin:NSMakePoint(4, 16)];
        [strip addSubview:empty];
    }
    _scroll.documentView = strip;
    [self selectIndex:0];
    return YES;
}

- (void)clickCard:(NSButton *)sender {
    if ([(NSTextView *)_search.currentEditor hasMarkedText]) return;
    if (![self validTarget]) { [self dismiss]; return; }
    [self selectIndex:sender.tag];
    if (NSApp.currentEvent.clickCount == 2) [self paste];
}

- (void)paste {
    if ([(NSTextView *)_search.currentEditor hasMarkedText]) return;
    if (![self validTarget]) { [self dismiss]; return; }
    if (_panel.allowsSearchFocus && ![_loadedQuery isEqualToString:_search.stringValue] && ![self reload]) return;
    if (!_ids.count) { NSBeep(); return; }
    int64_t item = _ids[_selection].longLongValue;
    pid_t pid = _target.processIdentifier;
    _panel.allowsSearchFocus = NO;
    [_panel orderOut:nil];
    if (![self validTarget]) { [self dismiss]; return; }
    if (!AXIsProcessTrusted() || !CGPreflightPostEventAccess()) {
        [self fail:@"请在「系统设置 → 隐私与安全性 → 辅助功能」中允许 Stick 控制电脑，然后重试。"];
        return;
    }
    CGEventRef down = CGEventCreateKeyboardEvent(NULL, kVK_ANSI_V, true);
    CGEventRef up = CGEventCreateKeyboardEvent(NULL, kVK_ANSI_V, false);
    if (!down || !up) {
        if (down) CFRelease(down);
        if (up) CFRelease(up);
        [self fail:@"无法创建粘贴按键事件，请重新打开快速粘贴。"];
        return;
    }
    CGEventSetFlags(down, kCGEventFlagMaskCommand);
    CGEventSetFlags(up, kCGEventFlagMaskCommand);
    BOOL valid = [self sourceHasKeyboardFocus];
    BOOL copied = valid && stick_panel_copy(item);
    if (copied && [self sourceHasKeyboardFocus]) {
        CGEventPostToPid(pid, down);
        CGEventPostToPid(pid, up);
    }
    CFRelease(down);
    CFRelease(up);
    if (valid && !copied) [self fail:@"无法将这条记录写入剪贴板，请重新选择记录再试。"];
    else [self dismiss];
}

- (void)startSearch:(id)sender {
    if (![self validTarget]) { [self dismiss]; return; }
    [self unregisterKeys];
    _panel.allowsSearchFocus = YES;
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
    else if (command == @selector(moveUp:)) [self selectIndex:_selection - 1];
    else if (command == @selector(moveDown:)) [self selectIndex:_selection + 1];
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
    if (!_panel.visible || _panel.allowsSearchFocus || offset >= 5) return NO;
    if (![self validTarget]) { [self dismiss]; return YES; }
    switch (offset) {
        case 0: [self selectIndex:_selection - 1]; break;
        case 1: [self selectIndex:_selection + 1]; break;
        case 2: [self paste]; break;
        case 3: [self dismiss]; break;
        case 4: [self startSearch:nil]; break;
    }
    return YES;
}

- (BOOL)toggle {
    if (_panel.visible) { [self dismiss]; return YES; }
    if (!AXIsProcessTrusted())
        return [self fail:@"请在「系统设置 → 隐私与安全性 → 辅助功能」中勾选 Stick，然后返回编辑器重试。"];
    _target = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (!_target || _target.processIdentifier == NSRunningApplication.currentApplication.processIdentifier)
        return [self fail:@"请先在其他应用中点选需要粘贴的位置，再使用快捷键。"];
    _axApp = CFBridgingRelease(AXUIElementCreateApplication(_target.processIdentifier));
    AXUIElementSetMessagingTimeout((__bridge AXUIElementRef)_axApp, 0.15);
    _axWindow = stickAttribute(_axApp, kAXFocusedWindowAttribute);
    _axInput = stickAttribute(_axApp, kAXFocusedUIElementAttribute);
    if (![self validTarget] || [stickAttribute(_axInput, kAXSubroleAttribute) isEqual:@"AXSecureTextField"])
        return [self fail:@"无法确认输入位置，请点选支持辅助功能的普通文本输入框后重试。"];
    if (!_panel) [self buildWindow];
    NSRect area = [self targetScreen].visibleFrame;
    CGFloat width = MIN(920, MAX(0, NSWidth(area) - 24));
    [_panel setFrame:NSMakeRect(NSMidX(area) - width / 2, NSMinY(area) + 12, width, 110) display:NO];
    _hint.stringValue = @"← → 选择　↵ 粘贴　Esc 取消　搜索时 ↑ ↓ 选择";
    _hint.frame = NSMakeRect(202, 79, MAX(0, width - 212), 20);
    _search.hidden = YES;
    _searchButton.hidden = NO;
    if (![self reload]) return NO;

    EventTypeSpec type = { kEventClassKeyboard, kEventHotKeyPressed };
    if (InstallEventHandler(GetApplicationEventTarget(), stickHotKey, 1, &type,
                            (__bridge void *)self, &_handler) != noErr)
        return [self fail:@"无法监听导航快捷键，请重新启动 Stick。"];
    const UInt32 codes[] = { kVK_LeftArrow, kVK_RightArrow, kVK_Return, kVK_Escape, kVK_ANSI_F };
    NSArray *names = @[@"←", @"→", @"Return", @"Esc", @"⌘F"];
    _firstKey += 5;
    for (UInt32 i = 0; i < 5; ++i) {
        EventHotKeyID key = { 'StQP', _firstKey + i };
        if (RegisterEventHotKey(codes[i], i == 4 ? cmdKey : 0, key,
                                GetApplicationEventTarget(), 0, &_keys[i]) != noErr)
            return [self fail:[NSString stringWithFormat:@"无法注册 %@。请退出占用此键的快捷键工具后重试。", names[i]]];
    }
    [NSWorkspace.sharedWorkspace.notificationCenter addObserver:self selector:@selector(activated:)
        name:NSWorkspaceDidActivateApplicationNotification object:nil];
    if (![self validTarget]) { [self dismiss]; return YES; }
    [_panel orderFrontRegardless];
    _watch = [NSTimer scheduledTimerWithTimeInterval:0.18 repeats:YES block:^(NSTimer *timer) {
        if (![self validTarget]) [self dismiss];
    }];
    return YES;
}
@end

int stick_panel_toggle(void) {
    static StickShelf *shelf;
    if (!shelf) shelf = [StickShelf new];
    return [shelf toggle] ? 1 : 0;
}
