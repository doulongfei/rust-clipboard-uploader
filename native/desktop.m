#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#include <stdbool.h>

// Only this local document can talk to the controller. Files enter via AppKit,
// never via an arbitrary path supplied by JavaScript.
static void (*receive)(const char *);
static void sendMessage(NSDictionary *message) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:message options:0 error:nil];
    if (data) receive([[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding].UTF8String);
}
static void selected(NSArray<NSURL *> *urls) {
    for (NSURL *url in urls) {
        if (url.isFileURL && url.path)
            sendMessage(@{@"action":@"file", @"path":url.path});
    }
}

// Opaque record IDs only. Rust validates the saved origin and supplies image bytes.
// WebKit may cancel a task at any time. Stop and completion serialize on the main queue.
@interface RCUImages : NSObject <WKURLSchemeHandler>
@end
static NSMutableDictionary<NSNumber *, id<WKURLSchemeTask>> *images;
static uint64_t nextImage;
@implementation RCUImages
- (void)webView:(WKWebView *)view startURLSchemeTask:(id<WKURLSchemeTask>)task {
    NSURL *url = task.request.URL;
    NSNumber *ticket = @(++nextImage);
    @synchronized (images) { images[ticket] = task; }
    sendMessage(@{@"action":@"image", @"id":url.lastPathComponent ?: @"",
                  @"ticket":ticket, @"full":@([url.host isEqual:@"full"])});
}
- (void)webView:(WKWebView *)view stopURLSchemeTask:(id<WKURLSchemeTask>)task {
    @synchronized (images) {
        [images removeObjectsForKeys:[images allKeysForObject:task]];
    }
}
@end

bool rcu_image_pending(uint64_t ticket) {
    @autoreleasepool {
        @synchronized (images) { return images[@(ticket)] != nil; }
    }
}
void rcu_image_finish(uint64_t ticket, const void *bytes, size_t length, const char *mime) {
    @autoreleasepool {
        NSData *data = length ? [NSData dataWithBytes:bytes length:length] : nil;
        NSString *type = [NSString stringWithUTF8String:mime];
        dispatch_async(dispatch_get_main_queue(), ^{
            id<WKURLSchemeTask> task;
            @synchronized (images) {
                task = images[@(ticket)];
                if (!data) [images removeObjectForKey:@(ticket)];
            }
            if (!task) return;
            if (!data) {
                [task didFailWithError:[NSError errorWithDomain:NSURLErrorDomain
                    code:NSURLErrorCannotLoadFromNetwork userInfo:nil]];
                return;
            }
            NSHTTPURLResponse *response = [[NSHTTPURLResponse alloc]
                initWithURL:task.request.URL statusCode:200 HTTPVersion:@"HTTP/1.1"
                headerFields:@{@"Content-Type":type, @"Cache-Control":@"no-store",
                               @"Content-Length":@(data.length).stringValue}];
            [task didReceiveResponse:response];
            if (!rcu_image_pending(ticket)) return;
            [task didReceiveData:data];
            @synchronized (images) {
                if (!images[@(ticket)]) return;
                [images removeObjectForKey:@(ticket)];
            }
            [task didFinish];
        });
    }
}

@interface RCUView : WKWebView <WKNavigationDelegate, WKScriptMessageHandler>
- (void)start;
- (void)fail;
@property(nonatomic,copy) NSString *documentHTML;
@property(nonatomic) BOOL loaded;
@property(nonatomic) BOOL retried;
@end
static RCUView *desktop;

@implementation RCUView
- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
 decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    BOOL local = action.targetFrame.isMainFrame &&
        [action.request.URL.absoluteString isEqualToString:@"about:blank"];
    decide(local ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (void)userContentController:(WKUserContentController *)controller
      didReceiveScriptMessage:(WKScriptMessage *)message {
    if (message.webView != self || !message.frameInfo.isMainFrame ||
        ![message.body isKindOfClass:NSDictionary.class]) return;
    NSDictionary *body = message.body;
    NSString *action = body[@"action"];
    if (![action isKindOfClass:NSString.class] || [action isEqual:@"file"] || [action isEqual:@"image"] ||
        [action isEqual:@"credential"] || [action isEqual:@"fallback"]) return;
    if ([action isEqual:@"ready"]) self.loaded = YES;
    sendMessage(body);
}
- (void)fail {
    if (desktop != self) return;
    [self.configuration.userContentController removeScriptMessageHandlerForName:@"clipboard"];
    [self removeFromSuperview];
    desktop = nil;
    sendMessage(@{@"action":@"fallback"});
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view {
    if (self.retried) { [self fail]; return; }
    self.retried = YES;
    [self start];
}
- (void)start {
    self.loaded = NO;
    [self loadHTMLString:self.documentHTML baseURL:nil];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 15 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        if (!self.loaded) [self fail];
    });
}
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    // Accessory apps may have no Edit menu.
    if ((event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) == NSEventModifierFlagCommand) {
        NSString *name = @{@"c":@"copy:",@"x":@"cut:",@"v":@"paste:",@"a":@"selectAll:",@"z":@"undo:"}[event.charactersIgnoringModifiers.lowercaseString ?: @""];
        if (name && [NSApp sendAction:NSSelectorFromString(name) to:nil from:self]) return YES;
    }
    return [super performKeyEquivalent:event];
}
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    if ([sender.draggingPasteboard availableTypeFromArray:@[NSPasteboardTypeFileURL]]) {
        [self evaluateJavaScript:@"window.dragFiles(true)" completionHandler:nil];
        return NSDragOperationCopy;
    }
    return NSDragOperationNone;
}
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)sender {
    return [sender.draggingPasteboard availableTypeFromArray:@[NSPasteboardTypeFileURL]]
        ? NSDragOperationCopy : NSDragOperationNone;
}
- (void)draggingExited:(id<NSDraggingInfo>)sender {
    [self evaluateJavaScript:@"window.dragFiles(false)" completionHandler:nil];
}
- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)sender { return YES; }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    [self draggingExited:sender];
    NSArray *urls = [sender.draggingPasteboard readObjectsForClasses:@[NSURL.class]
        options:@{NSPasteboardURLReadingFileURLsOnlyKey:@YES}];
    selected(urls);
    return urls.count > 0;
}
@end

bool rcu_web_install(const char *html, void (*callback)(const char *)) {
    NSWindow *root = nil;
    for (NSWindow *window in NSApp.windows) {
        if ((window.styleMask & NSWindowStyleMaskTitled) && window.contentView &&
            [window.title containsString:@"剪贴板上传工具"]) { root = window; break; }
    }
    if (!root) return false;
    receive = callback;
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    images = [NSMutableDictionary new];
    [config setURLSchemeHandler:[RCUImages new] forURLScheme:@"rcu-preview"];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    desktop = [[RCUView alloc] initWithFrame:root.contentView.bounds configuration:config];
    desktop.navigationDelegate = desktop;
    desktop.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    desktop.documentHTML = [NSString stringWithUTF8String:html];
    [desktop.configuration.userContentController addScriptMessageHandler:desktop name:@"clipboard"];
    [root.contentView addSubview:desktop positioned:NSWindowAbove relativeTo:nil];
    [desktop registerForDraggedTypes:@[NSPasteboardTypeFileURL]];
    [desktop start];
    return desktop != nil;
}

void rcu_web_publish(const char *json) {
    // Pass data as a named argument, never as executable JavaScript.
    [desktop callAsyncJavaScript:@"window.receive(JSON.parse(packet))"
        arguments:@{@"packet":[NSString stringWithUTF8String:json]}
        inFrame:nil inContentWorld:WKContentWorld.pageWorld
        completionHandler:^(id value, NSError *error) {
            (void)value;
            if (error && desktop.loaded) [desktop fail];
        }];
}
void rcu_web_pick(bool directory) {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseDirectories = directory;
    panel.canChooseFiles = !directory;
    panel.allowsMultipleSelection = !directory;
    if (!directory) panel.allowedContentTypes = @[UTTypePNG, UTTypeJPEG, UTTypeTIFF, UTTypeWebP];
    [panel beginSheetModalForWindow:desktop.window completionHandler:^(NSModalResponse result) {
        if (result != NSModalResponseOK) return;
        if (directory) sendMessage(@{@"action":@"directory", @"path":panel.URL.path});
        else selected(panel.URLs);
    }];
}
void rcu_web_token(const char *host) {
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"关联钥匙串凭证";
    alert.informativeText = [NSString stringWithFormat:@"目标：%@\n保存设置后才写入登录钥匙串。", [NSString stringWithUTF8String:host]];
    NSSecureTextField *token = [[NSSecureTextField alloc] initWithFrame:NSMakeRect(0,0,340,26)];
    token.placeholderString = @"访问令牌";
    alert.accessoryView = token;
    [alert addButtonWithTitle:@"关联"];
    [alert addButtonWithTitle:@"取消"];
    alert.window.initialFirstResponder = token;
    [alert beginSheetModalForWindow:desktop.window completionHandler:^(NSModalResponse result) {
        if (result == NSAlertFirstButtonReturn && token.stringValue.length)
            sendMessage(@{@"action":@"credential", @"value":token.stringValue});
        token.stringValue = @"";
    }];
}
