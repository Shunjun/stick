#import <UIKit/UIKit.h>
#include <stddef.h>
extern void stick_lifecycle(int active);
extern int stick_share(const char *text, size_t len);
static BOOL presenting;
static void prompt(void) {
    if (presenting || UIApplication.sharedApplication.applicationState != UIApplicationStateActive) return;
    NSURL *group=[[NSFileManager defaultManager] containerURLForSecurityApplicationGroupIdentifier:@"group.io.stickclip.app"];
    if (!group) return;
    NSURL *file=[group URLByAppendingPathComponent:@"shared-text"];
    // Claim one staging slot by rename. A simultaneous extension write remains for the next activation.
    NSURL *claimed=[group URLByAppendingPathComponent:@"presented-text"];
    NSFileManager *fm=NSFileManager.defaultManager;
    if (![fm fileExistsAtPath:claimed.path]) [fm moveItemAtURL:file toURL:claimed error:nil];
    NSData *data=[NSData dataWithContentsOfURL:claimed options:NSDataReadingMappedIfSafe error:nil];
    if (!data) return;
    NSString *text=data.length<=262144 ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
    if (!text.length) { [fm removeItemAtURL:claimed error:nil]; return; }
    UIViewController *controller=nil;
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if ([scene isKindOfClass:UIWindowScene.class] && scene.activationState==UISceneActivationStateForegroundActive) {
            for (UIWindow *window in ((UIWindowScene *)scene).windows) if (window.isKeyWindow) controller=window.rootViewController;
        }
    }
    if (!controller) {
        for (UIWindow *window in UIApplication.sharedApplication.windows)
            if (window.isKeyWindow) controller=window.rootViewController;
    }
    while (controller.presentedViewController) controller=controller.presentedViewController;
    if (!controller || [controller isKindOfClass:UIAlertController.class]) return;
    presenting=YES;
    NSString *preview=[text substringToIndex:MIN(text.length,240)];
    UIAlertController *alert=[UIAlertController alertControllerWithTitle:@"Send shared text to online devices?" message:preview preferredStyle:UIAlertControllerStyleAlert];
    [alert addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:^(UIAlertAction *a){presenting=NO;[fm removeItemAtURL:claimed error:nil];}]];
    [alert addAction:[UIAlertAction actionWithTitle:@"Send" style:UIAlertActionStyleDefault handler:^(UIAlertAction *a){
        presenting=NO;
        if (stick_share(data.bytes,data.length)) [fm removeItemAtURL:claimed error:nil];
        else {
            UIAlertController *failure=[UIAlertController alertControllerWithTitle:@"Unable to send" message:@"Reopen Stick to retry once the LAN session is ready." preferredStyle:UIAlertControllerStyleAlert];
            [failure addAction:[UIAlertAction actionWithTitle:@"OK" style:UIAlertActionStyleDefault handler:nil]];
            [controller presentViewController:failure animated:YES completion:nil];
        }
    }]];
    [controller presentViewController:alert animated:YES completion:nil];
}
void stick_mobile_install(void) {
    if (![NSThread isMainThread]) { dispatch_async(dispatch_get_main_queue(), ^{ stick_mobile_install(); }); return; }
    NSNotificationCenter *events=NSNotificationCenter.defaultCenter;
    [events addObserverForName:UIApplicationDidBecomeActiveNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n){stick_lifecycle(1);dispatch_async(dispatch_get_main_queue(),^{prompt();});}];
    [events addObserverForName:UIWindowDidBecomeKeyNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n){dispatch_async(dispatch_get_main_queue(), ^{prompt();});}];
    [events addObserverForName:UIApplicationDidEnterBackgroundNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n){stick_lifecycle(0);}];
    if (UIApplication.sharedApplication.applicationState==UIApplicationStateActive){stick_lifecycle(1);dispatch_async(dispatch_get_main_queue(),^{prompt();});}
}
