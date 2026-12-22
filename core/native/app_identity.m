#import <AppKit/AppKit.h>
#import <Security/Security.h>

// tccutil operates by identifier, not path. Require Launch Services to agree
// on a single installation and verify the signed identifier before resetting.
int cleanx_privacy_target(const char *path, const char *identifier) {
    @autoreleasepool {
        NSString *bundleID = [NSString stringWithUTF8String:identifier];
        NSURL *bundle = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path] isDirectory:YES];
        NSArray<NSURL *> *urls = [NSWorkspace.sharedWorkspace URLsForApplicationsWithBundleIdentifier:bundleID];
        if (urls.count != 1 || ![urls.firstObject.path isEqualToString:bundle.path] ||
            [NSRunningApplication runningApplicationsWithBundleIdentifier:bundleID].count != 0) {
            return 0;
        }
        // The caller allows only alphanumeric components and hyphens.
        NSString *rule = [NSString stringWithFormat:@"anchor apple generic and identifier \"%@\"", bundleID];
        SecRequirementRef requirement = NULL;
        SecStaticCodeRef code = NULL;
        OSStatus status = SecRequirementCreateWithString((__bridge CFStringRef)rule, 0, &requirement);
        if (status == errSecSuccess) {
            status = SecStaticCodeCreateWithPath((__bridge CFURLRef)bundle, 0, &code);
        }
        if (status == errSecSuccess) {
            status = SecStaticCodeCheckValidity(code, kSecCSBasicValidateOnly, requirement);
        }
        if (code) CFRelease(code);
        if (requirement) CFRelease(requirement);
        return status == errSecSuccess;
    }
}
