// Compile this file on its own. Never touches the general pasteboard or live input.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#include <assert.h>
#include <unistd.h>

static BOOL password, trusted = YES, secureInput;
static NSString *menuShortcut;
static AXError readAttribute(AXUIElementRef element, CFStringRef name, CFTypeRef *value) {
    assert(trusted);
    if (menuShortcut && CFEqual(name, kAXMenuItemCmdCharAttribute))
        *value = CFBridgingRetain(menuShortcut);
    else if (CFEqual(name, kAXFocusedUIElementAttribute)) *value = CFRetain(element);
    else if (CFEqual(name, kAXSubroleAttribute)) {
        if (!password) return kAXErrorNoValue;
        *value = CFRetain(kAXSecureTextFieldSubrole);
    } else assert(0 && "Must only request the focused element and its subrole");
    return kAXErrorSuccess;
}

#define AXIsProcessTrusted() trusted
#define IsSecureEventInputEnabled() secureInput
#define AXUIElementCopyAttributeValue readAttribute
#import "../macos_watch.m"

static uint64_t baseline;
static int textCount, imageCount;
static NSString *lastSource;
void stick_baseline(uint64_t revision) { baseline = revision; }
int stick_changed(uint64_t revision) {
    if (revision == baseline) return 0;
    baseline = revision;
    return 1;
}
void stick_observed(const char *text, size_t bytes, const char *source) {
    ++textCount;
    lastSource = @(source);
}
void stick_observed_image(const char *source, uint64_t revision) { ++imageCount; }
void stick_clip_error(void) { assert(0); }

@interface TestBoard : NSObject
@property NSInteger changeCount;
@property NSInteger reads;
@property BOOL changeDuringRead;
@property(copy) NSArray *types;
@end
@implementation TestBoard
- (NSString *)stringForType:(NSString *)type {
    _reads++;
    if (_changeDuringRead) _changeCount++;
    return [_types containsObject:type] ? @"sample" : nil;
}
@end

@interface Command : NSObject
@property NSEventModifierFlags modifierFlags;
@property unsigned short keyCode;
@end
@implementation Command
@end

@interface Watch : StickClipboardWatch
@property NSTimeInterval clock;
@property(copy) NSString *localizedName;
@end
@implementation Watch
- (NSTimeInterval)now { return _clock; }
- (NSRunningApplication *)front { return (id)self; }
- (pid_t)processIdentifier { return getpid(); }
@end

int main(void) {
    @autoreleasepool {
        Command *event = [Command new];
        event.keyCode = kVK_ANSI_C;
        assert(!copyShortcut((id)event));
        event.modifierFlags = NSEventModifierFlagCommand;
        assert(copyShortcut((id)event));
        event.keyCode = kVK_ANSI_X;
        assert(copyShortcut((id)event));
        event.keyCode = kVK_ANSI_V;
        assert(!copyShortcut((id)event));
        event.keyCode = kVK_ANSI_C;
        event.modifierFlags |= NSEventModifierFlagShift;
        assert(!copyShortcut((id)event));

        TestBoard *board = [TestBoard new];
        board.types = @[NSPasteboardTypeString];
        Watch *watch = [[Watch alloc] initWithBoard:(id)board];
        watch.localizedName = @"Editor";
        [watch scan];
        assert(!board.reads);

        // The password field loses focus before an asynchronous pasteboard write.
        password = YES;
        [watch copyHint];
        password = NO;
        board.changeCount++;
        [watch scan];
        assert(!board.reads && !textCount && [watch importRevision] < 0);
        [watch scan];
        assert(!board.reads && board.changeCount == 1);

        // First normal copy is recorded once. Stick's own writes stay suppressed.
        [watch copyHint];
        board.changeCount++;
        [watch scan];
        [watch scan];
        assert(board.reads == 1 && textCount == 1 && [lastSource isEqual:@"Editor"]);
        assert([watch importRevision] == 2);
        board.changeCount++; stick_baseline(board.changeCount);
        [watch scan];
        assert(board.reads == 1);

        // A menu/programmatic copy with no shortcut, and a manager's marker.
        password = YES;
        board.changeCount++;
        [watch scan];
        password = NO;
        assert([watch importRevision] < 0 && board.reads == 1);
        board.types = @[NSPasteboardTypeString, @"org.nspasteboard.ConcealedType"];
        board.changeCount++;
        assert([watch importRevision] < 0);
        [watch scan];
        assert(board.reads == 1 && textCount == 1);

        // No-op copy commands expire; an empty pasteboard can be populated later.
        board.types = @[];
        password = YES;
        [watch copyHint];
        password = NO;
        watch.clock += 2;
        board.changeCount++;
        [watch scan];
        board.types = @[NSPasteboardTypeString];
        [watch scan];
        assert(textCount == 2);
        board.changeDuringRead = YES;
        board.changeCount++;
        [watch scan];
        assert(textCount == 2);
        board.changeDuringRead = NO;
        board.types = @[NSPasteboardTypePNG];
        [watch scan];
        assert(imageCount == 1);

        // A protected copy immediately followed by a normal shortcut must
        // not inherit the normal copy's classification.
        password = YES;
        [watch copyHint];
        board.types = @[NSPasteboardTypeString];
        board.changeCount++;
        password = NO;
        [watch copyHint];
        [watch scan];
        assert([watch importRevision] < 0 && textCount == 2);
        board.changeCount++;
        [watch scan];
        assert(textCount == 3);

        // Manual import can arrive before the automatic watcher's first probe.
        password = YES;
        [watch copyHint];
        password = NO;
        board.changeCount++;
        assert([watch importRevision] < 0);
        [watch scan];
        assert(textCount == 3);

        // A focus transition can be the first signal after a protected copy.
        password = YES;
        [watch focusChanged];
        board.changeCount++;
        password = NO;
        [watch focusChanged];
        assert(textCount == 3 && [watch importRevision] < 0);

        // Secure input and concealed types also work with AX access revoked.
        trusted = NO;
        secureInput = YES;
        board.changeCount++;
        [watch scan];
        secureInput = NO;
        assert(textCount == 3 && [watch importRevision] < 0);
        board.types = @[NSPasteboardTypePNG, @"org.nspasteboard.ConcealedType"];
        board.changeCount++;
        [watch scan];
        assert(imageCount == 1 && [watch importRevision] < 0);
        board.types = @[NSPasteboardTypeString];
        board.changeCount++;
        [watch scan];
        assert(textCount == 4);
        trusted = YES;

        // Duplicate hints (shortcut + menu) can precede a single delayed write.
        password = YES;
        [watch copyHint];
        password = NO;
        [watch copyHint];
        board.changeCount++;
        [watch scan];
        assert(textCount == 4 && [watch importRevision] < 0);

        // A real scheduled probe, with no fallback timer or manual scan.
        menuShortcut = @"C";
        axChanged(NULL, NULL, kAXMenuItemSelectedNotification, (__bridge void *)watch);
        board.changeCount++;
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.3]];
        assert(textCount == 5);
    }
}
