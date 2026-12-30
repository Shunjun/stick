// Compile this file alone. All focus reads, clipboard writes and key delivery
// are simulated; the test needs no Accessibility permission.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#include <assert.h>
#include <unistd.h>

static AXUIElementRef field;
static BOOL trusted, canPost, secureInput, lostFocus, loseFocusOnCopy;
static int copies, keys, offers;

static AXError readAttribute(AXUIElementRef element, CFStringRef name, CFTypeRef *value) {
    assert(!CFEqual(name, kAXValueAttribute));
    if (CFEqual(name, kAXFocusedUIElementAttribute) && !lostFocus)
        *value = CFRetain(field);
    else if (element == field && CFEqual(name, kAXSubroleAttribute))
        *value = CFRetain(kAXSecureTextFieldSubrole);
    else if (element == field && CFEqual(name, kAXRoleAttribute))
        *value = CFRetain(kAXTextFieldRole);
    else return kAXErrorNoValue;
    return kAXErrorSuccess;
}

static void recordKey(pid_t pid, CGEventRef event) {
    assert(pid == getpid() && (CGEventGetFlags(event) & kCGEventFlagMaskCommand));
    assert(CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode) == kVK_ANSI_V);
    assert(CGEventGetType(event) == (keys % 2 ? kCGEventKeyUp : kCGEventKeyDown));
    keys++;
}

#define AXIsProcessTrusted() trusted
#define CGPreflightPostEventAccess() canPost
#define IsSecureEventInputEnabled() secureInput
#define AXUIElementCopyAttributeValue readAttribute
#define CGEventPostToPid recordKey
#import "../panel_macos.m"

int stick_panel_copy(int64_t id) {
    assert(id == 42);
    copies++;
    if (loseFocusOnCopy) lostFocus = YES;
    return 1;
}
int stick_panel_edge(void) { return ST_BOTTOM; }
int stick_panel_query(const char *q, size_t n, int k, int o, void *ctx, StickPanelRow row, int *total) { return 0; }
int stick_panel_delete(int64_t id) { return 0; }
void stick_panel_settings(void) { assert(0); }
void stick_panel_error(const char *message) { assert(0); }

@interface TestShelf : StickShelf
@end
@implementation TestShelf
- (BOOL)sameApplication { return YES; }
- (void)offerCopy:(int64_t)item { offers++; }
- (BOOL)fail:(NSString *)message { return NO; }
- (void)dismiss {}
- (void)prepare {
    // Command-line tests may have no Launch Services application record.
    _target = (id)NSProcessInfo.processInfo;
    _axSystem = @1;
    _axApp = @2;
    _ids = [@[@42] mutableCopy];
    _origin = [self readFocus];
}
@end

int main(void) {
    @autoreleasepool {
        field = AXUIElementCreateApplication(getpid());
        TestShelf *shelf = [TestShelf new];
        trusted = canPost = YES;
        [shelf prepare];
        [shelf paste];
        assert(copies == 1 && keys == 2 && !offers);
        secureInput = YES;
        [shelf prepare];
        [shelf paste];
        assert(copies == 2 && keys == 4 && !offers);
        trusted = NO;
        [shelf paste];
        trusted = YES;
        canPost = NO;
        [shelf paste];
        assert(offers == 2 && copies == 2 && keys == 4);
        canPost = YES;
        loseFocusOnCopy = YES;
        [shelf paste];
        assert(copies == 3 && keys == 4);
        CFRelease(field);
    }
}
