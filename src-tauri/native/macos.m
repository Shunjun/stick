#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <ApplicationServices/ApplicationServices.h>
#include "clip.h"

uint64_t stick_revision(void) {
    return NSPasteboard.generalPasteboard.changeCount;
}
int stick_source_icon(unsigned char *rgba) {
    NSImage *icon = NSWorkspace.sharedWorkspace.frontmostApplication.icon;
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
int stick_watch(void) {
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    stick_baseline(board.changeCount);
    [NSTimer scheduledTimerWithTimeInterval:0.35 repeats:YES block:^(NSTimer *timer) {
        NSInteger revision = board.changeCount;
        if (!stick_changed(revision)) return;
        NSString *text = [board stringForType:NSPasteboardTypeString];
        if (revision != board.changeCount) return;
        NSString *source = NSWorkspace.sharedWorkspace.frontmostApplication.localizedName;
        if (!text.length) {
            if ([board availableTypeFromArray:@[ NSPasteboardTypePNG, NSPasteboardTypeTIFF ]])
                stick_observed_image(source.UTF8String, revision);
            return;
        }
        if (text.length > STICK_LIMIT) { stick_clip_error(); return; }
        NSUInteger bytes = [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
        if (bytes > STICK_LIMIT) { stick_clip_error(); return; }
        stick_observed(text.UTF8String, bytes, source.UTF8String);
    }];
    return 1;
}
int stick_write(const char *utf8, size_t length) {
    NSString *text = [[NSString alloc] initWithBytes:utf8 length:length encoding:NSUTF8StringEncoding];
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    NSPasteboardItem *item = [NSPasteboardItem new];
    NSString *markerType = @"io.stickclip.app.write";
    NSString *marker = NSUUID.UUID.UUIDString;
    if (![item setString:text forType:NSPasteboardTypeString] || ![item setString:marker forType:markerType]) return 0;
    [board clearContents];
    BOOL success = [board writeObjects:@[item]];
    NSInteger revision = board.changeCount;
    if (success && [[board stringForType:markerType] isEqualToString:marker])
        stick_baseline(revision);
    return success;
}

@interface StickImageProvider : NSObject <NSPasteboardItemDataProvider>
@property int64_t entry;
@property NSInteger revision;
@end

static StickImageProvider *currentProvider;
typedef struct {
    __unsafe_unretained NSPasteboardItem *item;
    __unsafe_unretained NSPasteboardType type;
    pid_t front;
    uint32_t keys, clicks;
} StickRequest;

static uint32_t events(CGEventType type) {
    return CGEventSourceCounterForEventType(kCGEventSourceStateCombinedSessionState, type);
}
static int deliverImage(void *context, const unsigned char *bytes, size_t size, unsigned w, unsigned h) {
    StickRequest *request = context;
    NSData *data = [NSData dataWithBytes:bytes length:size];
    if ([request->type isEqualToString:NSPasteboardTypeTIFF])
        data = [[NSBitmapImageRep imageRepWithData:data] TIFFRepresentation];
    if (!data || request->front != NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier ||
        request->keys != events(kCGEventKeyDown) || request->clicks != events(kCGEventLeftMouseDown))
        return 0;
    return [request->item setData:data forType:request->type];
}
@implementation StickImageProvider
- (void)pasteboard:(NSPasteboard *)board
                  item:(NSPasteboardItem *)item
    provideDataForType:(NSPasteboardType)type {
    if (currentProvider != self) return;
    StickRequest request = {item, type, NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier,
                            events(kCGEventKeyDown), events(kCGEventLeftMouseDown)};
    stick_render(self.entry, 0, &request, deliverImage);
}
@end

int64_t stick_offer_current(void) {
    return currentProvider && currentProvider.revision == NSPasteboard.generalPasteboard.changeCount
               ? currentProvider.entry
               : 0;
}
int stick_offer(int64_t entryId) {
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    StickImageProvider *provider = [StickImageProvider new];
    provider.entry = entryId;
    NSPasteboardItem *item = [NSPasteboardItem new];
    if (![item setDataProvider:provider forTypes:@[ NSPasteboardTypePNG, NSPasteboardTypeTIFF ]]) return 0;
    [board clearContents];
    currentProvider = provider;
    if (![board writeObjects:@[ item ]]) {
        currentProvider = nil;
        return 0;
    }
    provider.revision = board.changeCount;
    stick_baseline(provider.revision);
    return 1;
}
void stick_retry(int64_t entryId) {
    if (stick_offer_current() == entryId) stick_offer(entryId);
}
void stick_notice(const char *message) {
    NSString *text = [NSString stringWithUTF8String:message];
    dispatch_async(dispatch_get_main_queue(), ^{
        NSRect screen = NSScreen.mainScreen.visibleFrame;
        NSPanel *panel = [[NSPanel alloc]
            initWithContentRect:NSMakeRect(NSMidX(screen) - 190, NSMinY(screen) + 40, 380, 46)
                      styleMask:NSWindowStyleMaskNonactivatingPanel | NSWindowStyleMaskBorderless
                        backing:NSBackingStoreBuffered
                          defer:NO];
        panel.level = NSFloatingWindowLevel;
        panel.hidesOnDeactivate = NO;
        panel.ignoresMouseEvents = YES;
        panel.opaque = NO;
        panel.backgroundColor = NSColor.clearColor;
        panel.contentView.wantsLayer = YES;
        panel.contentView.layer.backgroundColor = [NSColor colorWithWhite:0.13 alpha:0.95].CGColor;
        panel.contentView.layer.cornerRadius = 12;
        NSTextField *label = [NSTextField labelWithString:text];
        label.alignment = NSTextAlignmentCenter;
        label.frame = NSMakeRect(10, 12, 360, 20);
        label.textColor = NSColor.whiteColor;
        [panel.contentView addSubview:label];
        [panel orderFrontRegardless];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2500 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{
            [panel orderOut:nil];
        });
    });
}
