// A disposable Cocoa host, never linked into the product.
#import "../src/update.m"

static BOOL mode(NSString *value) {
    return [NSProcessInfo.processInfo.environment[@"FIXTURE"] isEqual:value];
}

static NSButton *findButton(NSView *view) {
    if ([view isKindOfClass:NSButton.class] && [[(NSButton *)view title] isEqual:(mode(@"later") ? @"後で" : @"今すぐ更新")])
        return (NSButton *)view;
    for (NSView *child in view.subviews) {
        NSButton *match = findButton(child);
        if (match) return match;
    }
    return nil;
}

@interface TestHost : NSObject <NSApplicationDelegate, SPUUpdaterDelegate>
@property(nonatomic, strong) NSWindow *window;
@end

@implementation AllocDriver (Fixture)
- (void)updater:(SPUUpdater *)instance didAbortWithError:(NSError *)error {
    while (error.userInfo[NSUnderlyingErrorKey]) error = error.userInfo[NSUnderlyingErrorKey];
    NSLog(@"Sparkle error %ld", (long)error.code);
    exit(mode(@"corrupt") && (error.code == SUSignatureError || error.code == SUValidationError) ? 0 : 3);
}
@end
@implementation TestHost
- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    NSBundle *bundle = NSBundle.mainBundle;
    if ([[bundle objectForInfoDictionaryKey:@"CFBundleVersion"] isEqual:@"1.1.0"]) {
        NSString *path = [bundle.bundlePath.stringByDeletingLastPathComponent stringByAppendingPathComponent:@"relaunched"];
        exit([@"ok" writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:nil] ? 0 : 1);
    }
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,520,320)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    [self.window makeKeyAndOrderFront:nil];
    alloc_protect_draft(mode(@"draft"));
    alloc_start_updates();
    if (!updater) exit(2);
    [NSTimer scheduledTimerWithTimeInterval:0.1 repeats:YES block:^(NSTimer *timer) {
        NSButton *button = findButton(driver.host.attachedSheet.contentView);
        if (mode(@"draft") && driver.host.attachedSheet && !updater.sessionInProgress)
            exit(button == nil && !driver.accepted ? 0 : 4);
        if (button) {
            [timer invalidate];

            [button performClick:nil];
            if (mode(@"later")) {
                dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
                    exit(!driver.accepted && !updater.sessionInProgress ? 0 : 5);
                });
            }
        }
    }];
}
@end

int main(void) {
    @autoreleasepool {
        alarm(45);
        TestHost *host = [TestHost new];
        [NSApplication sharedApplication].delegate = host;
        [NSApp run];
        (void)host;
    }
}
