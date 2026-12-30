#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#include "clip.h"

// The Rust callbacks ask for the source icon synchronously, on this thread.
static NSRunningApplication *observedSource;

int stick_source_icon(unsigned char *rgba) {
    NSImage *icon = observedSource.icon;
    if (!icon) return 0;
    NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:NULL
                                                                    pixelsWide:32
                                                                    pixelsHigh:32
                                                                 bitsPerSample:8
                                                               samplesPerPixel:4
                                                                      hasAlpha:YES
                                                                      isPlanar:NO
                                                                colorSpaceName:NSDeviceRGBColorSpace
                                                                   bytesPerRow:128
                                                                  bitsPerPixel:32];
    if (!rep) return 0;
    NSGraphicsContext *context = [NSGraphicsContext graphicsContextWithBitmapImageRep:rep];
    if (!context) return 0;
    [NSGraphicsContext saveGraphicsState];
    NSGraphicsContext.currentContext = context;
    NSRect rect = NSMakeRect(0, 0, 32, 32);
    [NSColor.whiteColor setFill];
    NSRectFill(rect);
    [icon drawInRect:rect];
    [NSGraphicsContext restoreGraphicsState];
    memcpy(rgba, rep.bitmapData, 32 * 32 * 4);
    return 1;
}

static BOOL copyShortcut(NSEvent *event) {
    NSEventModifierFlags modifiers = NSEventModifierFlagCommand | NSEventModifierFlagShift |
        NSEventModifierFlagOption | NSEventModifierFlagControl;
    return (event.modifierFlags & modifiers) == NSEventModifierFlagCommand &&
        (event.keyCode == kVK_ANSI_C || event.keyCode == kVK_ANSI_X);
}

static BOOL concealed(NSArray *types) {
    return [types containsObject:@"org.nspasteboard.ConcealedType"] ||
           [types containsObject:@"com.agilebits.onepassword"];
}

// Query only the kind of field, never its contents or selection.
static BOOL passwordField(NSRunningApplication *app) {
    if (!app || !AXIsProcessTrusted()) return NO;
    AXUIElementRef target = AXUIElementCreateApplication(app.processIdentifier);
    AXUIElementSetMessagingTimeout(target, 0.05);
    CFTypeRef field = NULL, subrole = NULL;
    BOOL secure =
        AXUIElementCopyAttributeValue(target, kAXFocusedUIElementAttribute, &field) == kAXErrorSuccess &&
        field && CFGetTypeID(field) == AXUIElementGetTypeID() &&
        AXUIElementCopyAttributeValue((AXUIElementRef)field, kAXSubroleAttribute, &subrole) == kAXErrorSuccess &&
        subrole && CFEqual(subrole, kAXSecureTextFieldSubrole);
    if (subrole) CFRelease(subrole);
    if (field) CFRelease(field);
    CFRelease(target);
    return secure;
}

// All monitoring and classification runs on the main thread.
@interface StickClipboardWatch : NSObject {
    NSPasteboard *_board;
    NSInteger _examined, _protectedRevision;
    NSRunningApplication *_pendingSource;
    NSTimeInterval _deadline;
    NSUInteger _generation;
    BOOL _pendingSensitive, _passwordFocused;
    id _monitor;
    pid_t _observedPID;
    AXObserverRef _observer;
}
- (instancetype)initWithBoard:(NSPasteboard *)board;
- (void)start;
- (void)scan;
- (void)copyHint;
- (void)focusChanged;
- (NSInteger)importRevision;
@end

static void axChanged(AXObserverRef observer, AXUIElementRef element, CFStringRef notification, void *context) {
    (void)observer;
    StickClipboardWatch *watch = (__bridge StickClipboardWatch *)context;
    if (CFEqual(notification, kAXFocusedUIElementChangedNotification)) {
        [watch focusChanged];
        return;
    }
    // Match the menu command without reading menu titles or selected text.
    CFTypeRef command = NULL;
    if (AXUIElementCopyAttributeValue(element, kAXMenuItemCmdCharAttribute, &command) == kAXErrorSuccess &&
        command && CFGetTypeID(command) == CFStringGetTypeID()) {
        NSString *key = [(__bridge NSString *)command lowercaseString];
        if ([key isEqual:@"c"] || [key isEqual:@"x"]) [watch copyHint];
    }
    if (command) CFRelease(command);
}

@implementation StickClipboardWatch
- (instancetype)initWithBoard:(NSPasteboard *)board {
    if ((self = [super init])) {
        _board = board;
        _examined = board.changeCount;
        _protectedRevision = -1;
        stick_baseline(_examined);
    }
    return self;
}

- (NSTimeInterval)now { return NSProcessInfo.processInfo.systemUptime; }
- (NSRunningApplication *)front { return NSWorkspace.sharedWorkspace.frontmostApplication; }
- (BOOL)protectedFocus:(NSRunningApplication *)app {
    return IsSecureEventInputEnabled() || passwordField(app);
}

- (void)clearHint {
    ++_generation;
    _pendingSource = nil;
    _pendingSensitive = NO;
    _deadline = 0;
}

- (void)copyHint {
    // Resolve the previous command before a new shortcut replaces its context.
    if (_deadline) [self scan];
    _pendingSource = self.front;
    // A menu notification can follow the key event before the same write.
    _pendingSensitive = _pendingSensitive || _passwordFocused || [self protectedFocus:_pendingSource];
    _deadline = self.now + 1;
    NSUInteger generation = ++_generation;
    // A command can precede the pasteboard write (and the app can lose focus).
    for (NSNumber *delay in @[@20, @80, @220, @600, @950]) {
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, delay.integerValue * NSEC_PER_MSEC),
                       dispatch_get_main_queue(), ^{
            if (generation == self->_generation) [self scan];
        });
    }
}

- (BOOL)protectedContent:(NSArray *)types source:(NSRunningApplication *)source {
    return concealed(types) || _pendingSensitive || _passwordFocused || [self protectedFocus:source];
}

- (NSInteger)importRevision {
    // A manual import can run before the first probe or after focus moved.
    if (_deadline && self.now >= _deadline) [self clearHint];
    NSInteger revision = _board.changeCount;
    NSArray *types = _board.types;
    if (revision == _protectedRevision || !types.count || concealed(types)) return -1;
    if (revision != _examined && [self protectedContent:types source:_pendingSource ?: self.front]) {
        _protectedRevision = revision;
        return -1;
    }
    return revision == _board.changeCount ? revision : -1;
}

- (void)scan {
    if (_deadline && self.now >= _deadline) [self clearHint];
    NSInteger revision = _board.changeCount;
    if (revision == _examined) return;
    // clearContents can advance changeCount before writeObjects supplies types.
    NSArray *types = _board.types;
    if (!types.count || revision != _board.changeCount) return;
    _examined = revision;
    NSRunningApplication *source = _pendingSource ?: self.front;
    BOOL changed = stick_changed(revision);
    BOOL skip = changed && (revision == _protectedRevision || [self protectedContent:types source:source]);
    [self clearHint];
    if (!changed) return;
    if (skip) {
        _protectedRevision = revision;
        return;
    }
    if (revision != _board.changeCount) return;
    NSString *text = [_board stringForType:NSPasteboardTypeString];
    if (revision != _board.changeCount) return;
    NSUInteger bytes = text.length > STICK_LIMIT ? STICK_LIMIT + 1 :
        [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    if (bytes > STICK_LIMIT) { stick_clip_error(); return; }
    observedSource = source;
    if (text.length) stick_observed(text.UTF8String, bytes, source.localizedName.UTF8String);
    else if ([types containsObject:NSPasteboardTypePNG] || [types containsObject:NSPasteboardTypeTIFF])
        stick_observed_image(source.localizedName.UTF8String, revision);
    observedSource = nil;
}

- (void)focusChanged {
    // Secure input can suppress key events. Check for a write while the
    // previous field's classification is still available.
    [self scan];
    _passwordFocused = passwordField(self.front);
}

- (void)refreshObservers {
    BOOL trusted = AXIsProcessTrusted();
    if (trusted && !_monitor) {
        _monitor = [NSEvent addGlobalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^(NSEvent *event) {
            if (copyShortcut(event)) [self copyHint];
        }];
    } else if (!trusted && _monitor) {
        [NSEvent removeMonitor:_monitor];
        _monitor = nil;
    }

    NSRunningApplication *app = self.front;
    pid_t pid = trusted ? app.processIdentifier : 0;
    if (pid == _observedPID) return;
    [self scan];
    _observedPID = pid;
    _passwordFocused = NO;
    if (_observer) {
        CFRunLoopRemoveSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(_observer), kCFRunLoopCommonModes);
        CFRelease(_observer);
        _observer = NULL;
    }
    if (!pid || AXObserverCreate(pid, axChanged, &_observer) != kAXErrorSuccess) return;
    AXUIElementRef target = AXUIElementCreateApplication(pid);
    AXUIElementSetMessagingTimeout(target, 0.05);
    void *context = (__bridge void *)self;
    if (AXObserverAddNotification(_observer, target, kAXFocusedUIElementChangedNotification, context) == kAXErrorSuccess)
        _passwordFocused = passwordField(app);
    AXObserverAddNotification(_observer, target, kAXMenuItemSelectedNotification, context);
    CFRelease(target);
    CFRunLoopAddSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(_observer), kCFRunLoopCommonModes);
}

- (void)start {
    [self refreshObservers];
    [NSWorkspace.sharedWorkspace.notificationCenter
        addObserverForName:NSWorkspaceDidActivateApplicationNotification object:nil queue:NSOperationQueue.mainQueue
        usingBlock:^(__unused NSNotification *note) { [self refreshObservers]; }];
    // Fallback for apps without AX notifications, programmatic writes and
    // missing permissions. No pasteboard data is read on an unchanged tick.
    NSTimer *timer = [NSTimer scheduledTimerWithTimeInterval:1 repeats:YES block:^(__unused NSTimer *timer) {
        [self scan];
        [self refreshObservers];
    }];
    timer.tolerance = 0.1;
}
@end

static StickClipboardWatch *watch;

int stick_watch(void) {
    watch = [[StickClipboardWatch alloc] initWithBoard:NSPasteboard.generalPasteboard];
    [watch start];
    return 1;
}

int64_t stick_import_revision(void) {
    return watch ? [watch importRevision] : -1;
}
