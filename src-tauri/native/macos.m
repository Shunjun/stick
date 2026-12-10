#import <AppKit/AppKit.h>
#include "clip.h"

int stick_watch(void) {
    NSPasteboard *board = NSPasteboard.generalPasteboard;
    stick_baseline(board.changeCount);
    [NSTimer scheduledTimerWithTimeInterval:0.35 repeats:YES block:^(NSTimer *timer) {
        NSInteger revision = board.changeCount;
        if (!stick_changed(revision)) return;
        NSString *text = [board stringForType:NSPasteboardTypeString];
        if (!text || revision != board.changeCount) return;
        if (text.length > STICK_LIMIT) { stick_clip_error(); return; }
        NSUInteger bytes = [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
        if (bytes > STICK_LIMIT) { stick_clip_error(); return; }
        stick_observed(text.UTF8String, bytes);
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
