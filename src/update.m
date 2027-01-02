#import <Cocoa/Cocoa.h>
#import <Sparkle/Sparkle.h>

// The GPUI app owns one window. Keep it covered from consent until termination
// or failure so a new draft cannot be started while Sparkle prepares the update.
static bool protectedDraft = true;
void alloc_protect_draft(bool dirty) { protectedDraft = dirty; }

@interface AllocDriver : NSObject <SPUUserDriver, SPUUpdaterDelegate>
@property(nonatomic, strong) NSWindow *host;
@property(nonatomic, strong) NSWindow *progress;
@property(nonatomic) BOOL manual;
@property(nonatomic) BOOL accepted;
@end

@implementation AllocDriver
- (void)finish {
    if (_progress) [_host endSheet:_progress];
    _progress = nil;
    _accepted = NO;
    _manual = NO;
}

- (void)notice:(NSString *)message {
    NSAlert *alert = [NSAlert new];
    alert.messageText = message;
    [alert beginSheetModalForWindow:_host completionHandler:nil];
}

- (void)showUpdateFoundWithAppcastItem:(SUAppcastItem *)item state:(SPUUserUpdateState *)state
                                reply:(void (^)(SPUUserUpdateChoice))reply {
    NSString *version = item.versionString;
    if (item.signingValidationStatus != SPUAppcastSigningValidationStatusSucceeded ||
        item.channel.length || item.informationOnlyUpdate ||
        [version rangeOfString:@"^(0|[1-9][0-9]*)([.](0|[1-9][0-9]*)){2}\\z"
                       options:NSRegularExpressionSearch].location == NSNotFound) {
        if (_manual) [self notice:@"署名済みの安定版を確認できませんでした。"];
        reply(SPUUserUpdateChoiceDismiss);
        return;
    }
    if (protectedDraft || _host.attachedSheet) {
        [self notice:@"新版があります。編集中の内容を保存または破棄し、保存先の操作を終えてから、設定で更新を確認してください。"];
        reply(SPUUserUpdateChoiceDismiss);
        return;
    }
    NSAlert *alert = [NSAlert new];
    alert.messageText = [NSString stringWithFormat:@"Alloc Tilt %@ に更新しますか？", version];
    alert.informativeText = @"ダウンロードして署名を検証し、アプリを再起動します。";
    [alert addButtonWithTitle:@"今すぐ更新"];
    [alert addButtonWithTitle:@"後で"].keyEquivalent = @"\033";
    [alert beginSheetModalForWindow:_host completionHandler:^(NSModalResponse choice) {
        if (choice != NSAlertFirstButtonReturn || protectedDraft) {
            reply(SPUUserUpdateChoiceDismiss);
            return;
        }
        self.accepted = YES;
        NSPanel *panel = [[NSPanel alloc] initWithContentRect:NSMakeRect(0,0,320,76)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        panel.title = @"更新中";
        NSTextField *label = [NSTextField labelWithString:@"更新を準備中です。完了後に再起動します。"];
        label.frame = NSMakeRect(18,25,295,25);
        [panel.contentView addSubview:label];
        self.progress = panel;
        [self.host beginSheet:panel completionHandler:nil];
        reply(SPUUserUpdateChoiceInstall);
    }];
}

- (void)showReadyToInstallAndRelaunch:(void (^)(SPUUserUpdateChoice))reply {
    reply(_accepted && !protectedDraft ? SPUUserUpdateChoiceInstall : SPUUserUpdateChoiceSkip);
}

- (void)showUpdaterError:(NSError *)error acknowledgement:(void (^)(void))ack {
    BOOL visible = _manual || _accepted;
    [self finish];
    if (visible) [self notice:@"更新できませんでした。通信とインストール先を確認し、再試行するか GitHub Releases から手動で更新してください。"];
    ack();
}

- (void)showUpdateNotFoundWithError:(NSError *)error acknowledgement:(void (^)(void))ack {
    if (_manual) [self notice:@"利用できる新版はありません。"];
    ack();
}
- (void)showUpdatePermissionRequest:(SPUUpdatePermissionRequest *)request reply:(void (^)(SUUpdatePermissionResponse *))reply {
    reply([[SUUpdatePermissionResponse alloc] initWithAutomaticUpdateChecks:NO sendSystemProfile:NO]);
}
- (void)showUserInitiatedUpdateCheckWithCancellation:(void (^)(void))cancel { _manual = YES; }
- (void)showUpdateInstalledAndRelaunched:(BOOL)relaunched acknowledgement:(void (^)(void))ack { ack(); }
- (void)dismissUpdateInstallation { [self finish]; }
- (void)showUpdateReleaseNotesWithDownloadData:(SPUDownloadData *)data {}
- (void)showUpdateReleaseNotesFailedToDownloadWithError:(NSError *)error {}
- (void)showDownloadInitiatedWithCancellation:(void (^)(void))cancel {}
- (void)showDownloadDidReceiveExpectedContentLength:(uint64_t)length {}
- (void)showDownloadDidReceiveDataOfLength:(uint64_t)length {}
- (void)showDownloadDidStartExtractingUpdate {}
- (void)showExtractionReceivedProgress:(double)progress {}
- (void)showInstallingUpdateWithApplicationTerminated:(BOOL)terminated retryTerminatingApplication:(void (^)(void))retry {
    if (!terminated && _accepted && !protectedDraft) {
        [self finish];
        [NSApp terminate:nil];
    }
}
@end

static SPUUpdater *updater;
static AllocDriver *driver;

void alloc_start_updates(void) {
    NSBundle *bundle = NSBundle.mainBundle;
    driver = [AllocDriver new];
    driver.host = NSApp.mainWindow ?: NSApp.keyWindow ?: NSApp.windows.firstObject;
    if (!driver.host) return;
    updater = [[SPUUpdater alloc] initWithHostBundle:bundle applicationBundle:bundle userDriver:driver delegate:driver];
    if ([updater startUpdater:nil]) [updater checkForUpdatesInBackground];
    else updater = nil;
}

bool alloc_check_updates(void) {
    if (!updater) {
        [driver notice:@"更新機能を開始できませんでした。GitHub Releases を確認してください。"];
        return true;
    }
    if (!updater.canCheckForUpdates || driver.host.attachedSheet) return false;
    [updater checkForUpdates];
    return true;
}
