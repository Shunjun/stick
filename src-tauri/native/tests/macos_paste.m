// Compile this file alone. All focus reads, clipboard writes and key delivery
// are simulated; the test needs no Accessibility permission.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <Carbon/Carbon.h>
#include <assert.h>
#include <unistd.h>

static AXUIElementRef field;
static BOOL trusted, canPost, secureInput, lostFocus, loseFocusOnCopy;
static int copies, keys, notices;
static BOOL notEditable, copyFails, readOnly, disabled;
static NSString *lastNotice;

static AXError readAttribute(AXUIElementRef element, CFStringRef name, CFTypeRef *value) {
    assert(!CFEqual(name, kAXValueAttribute));
    if (CFEqual(name, kAXFocusedUIElementAttribute) && !lostFocus)
        *value = CFRetain(field);
    else if (element == field && CFEqual(name, kAXEnabledAttribute))
        *value = CFRetain(disabled ? kCFBooleanFalse : kCFBooleanTrue);
    else if (element == field && CFEqual(name, kAXSubroleAttribute))
        *value = CFRetain(kAXSecureTextFieldSubrole);
    else if (element == field && CFEqual(name, kAXRoleAttribute))
        *value = CFRetain(notEditable ? kAXButtonRole : kAXTextFieldRole);
    else return kAXErrorNoValue;
    return kAXErrorSuccess;
}

static AXError isWritable(AXUIElementRef element, CFStringRef attribute, Boolean *writable) {
    if (!readOnly) return kAXErrorAttributeUnsupported;
    *writable = false;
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
#define AXUIElementIsAttributeSettable isWritable
#define CGEventPostToPid recordKey
#import "../panel_macos.m"

int stick_panel_copy(int64_t id) {
    assert(id == 42);
    copies++;
    if (loseFocusOnCopy) lostFocus = YES;
    return !copyFails;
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
- (void)showPasteToast:(NSString *)message { notices++; lastNotice = message; }
- (BOOL)fail:(NSString *)message { assert(0 && "Must not show an alert"); return NO; }
- (void)dismiss {}
- (void)prepare {
    // Command-line tests may have no Launch Services application record.
    _target = (id)NSProcessInfo.processInfo;
    _axSystem = @1;
    _axApp = @2;
    _ids = [@[@42] mutableCopy];
    _origin = [self readFocus];
    _copyOnly = NO;
}
- (void)copyOnly { _copyOnly = YES; }
@end

int main(void) {
    @autoreleasepool {
        field = AXUIElementCreateApplication(getpid());
        TestShelf *shelf = [TestShelf new];
        trusted = canPost = YES;
        [shelf prepare];
        [shelf paste];
        assert(copies == 1 && keys == 2 && !notices);
        secureInput = YES;
        [shelf prepare];
        [shelf paste];
        assert(copies == 2 && keys == 4 && !notices);
        trusted = NO;
        [shelf paste];
        assert([lastNotice containsString:@"辅助功能"]);
        trusted = YES;
        canPost = NO;
        [shelf paste];
        assert(notices == 2 && copies == 4 && keys == 4);
        canPost = YES;
        loseFocusOnCopy = YES;
        [shelf paste];
        assert(copies == 5 && keys == 4 && notices == 3);
        assert([lastNotice containsString:@"⌘V"]);
        loseFocusOnCopy = NO;
        [shelf prepare];
        [shelf paste];
        assert(copies == 6 && keys == 4 && notices == 4);
        lostFocus = NO;
        notEditable = YES;
        [shelf prepare];
        [shelf paste];
        assert(copies == 7 && keys == 4 && notices == 5);
        [shelf copyOnly];
        trusted = NO;
        [shelf paste];
        assert(copies == 8 && keys == 4 && notices == 6 && [lastNotice containsString:@"辅助功能"]);
        copyFails = YES;
        [shelf paste];
        assert(copies == 9 && keys == 4 && notices == 7 && [lastNotice containsString:@"失败"]);
        trusted = YES;
        notEditable = copyFails = NO;
        disabled = YES;
        [shelf prepare];
        [shelf paste];
        assert(copies == 10 && keys == 4 && notices == 8);
        disabled = NO;
        readOnly = YES;
        [shelf prepare];
        [shelf paste];
        assert(copies == 11 && keys == 4 && notices == 9);
        CFRelease(field);
    }
}
