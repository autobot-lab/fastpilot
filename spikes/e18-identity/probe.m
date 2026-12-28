// Spike E18: can a plain, unsigned process on this Mac produce the device
// identity headers Apple sign-in needs, with no third-party server?
// No Apple ID, no sign-in, no provisioning request. Prints key names and value
// lengths only: the values identify this Mac and must never be logged.
//
//   clang -fobjc-arc -framework Foundation probe.m -o /tmp/probe && /tmp/probe
#import <Foundation/Foundation.h>
#import <objc/message.h>
#include <dlfcn.h>

static void show(NSString *from, NSDictionary *headers) {
  if (![headers isKindOfClass:NSDictionary.class] || headers.count == 0) {
    printf("%s: nothing\n", from.UTF8String);
    return;
  }
  for (NSString *k in [headers.allKeys sortedArrayUsingSelector:@selector(compare:)])
    printf("%s: %s = <%lu chars>\n", from.UTF8String, k.UTF8String,
           (unsigned long)[[headers[k] description] length]);
}

int main(void) {
  @autoreleasepool {
    printf("macOS %s\n", NSProcessInfo.processInfo.operatingSystemVersionString.UTF8String);

    dlopen("/System/Library/PrivateFrameworks/AOSKit.framework/AOSKit", RTLD_NOW);
    Class aos = NSClassFromString(@"AOSUtilities");
    SEL otp = NSSelectorFromString(@"retrieveOTPHeadersForDSID:");
    if ([aos respondsToSelector:otp]) {
      show(@"AOSKit", ((id(*)(id, SEL, id))objc_msgSend)(aos, otp, @"-2"));
    } else {
      printf("AOSKit: call missing\n");
    }
    for (NSString *name in @[ @"machineUDID", @"machineSerialNumber" ]) {
      SEL s = NSSelectorFromString(name);
      if ([aos respondsToSelector:s]) {
        id v = ((id(*)(id, SEL))objc_msgSend)(aos, s);
        printf("AOSKit: %s = <%lu chars>\n", name.UTF8String, (unsigned long)[[v description] length]);
      }
    }

    dlopen("/System/Library/PrivateFrameworks/AuthKit.framework/AuthKit", RTLD_NOW);
    Class device = NSClassFromString(@"AKDevice");
    id current = [device respondsToSelector:NSSelectorFromString(@"currentDevice")]
                     ? ((id(*)(id, SEL))objc_msgSend)(device, NSSelectorFromString(@"currentDevice"))
                     : nil;
    for (NSString *name in @[ @"uniqueDeviceIdentifier", @"serverFriendlyDescription", @"localUserUUID" ]) {
      SEL s = NSSelectorFromString(name);
      if ([current respondsToSelector:s]) {
        id v = ((id(*)(id, SEL))objc_msgSend)(current, s);
        printf("AuthKit AKDevice: %s = <%lu chars>\n", name.UTF8String, (unsigned long)[[v description] length]);
      }
    }

    // provisionIfNecessary = NO, so this never asks Apple for a new identity.
    Class ctl = NSClassFromString(@"AKAnisetteProvisioningController");
    SEL fetch = NSSelectorFromString(@"anisetteDataWithError:");
    if (ctl && [ctl instancesRespondToSelector:fetch]) {
      NSError *err = nil;
      id data = ((id(*)(id, SEL, NSError **))objc_msgSend)([ctl new], fetch, &err);
      printf("AuthKit anisetteDataWithError: %s%s%ld\n", data ? "data" : "nothing",
             err ? ", error " : "", err ? (long)err.code : 0L);
      for (NSString *name in @[ @"machineID", @"oneTimePassword", @"routingInfo" ]) {
        SEL s = NSSelectorFromString(name);
        if (data && [data respondsToSelector:s] && ![name isEqual:@"routingInfo"])
          printf("AuthKit: %s = <%lu chars>\n", name.UTF8String,
                 (unsigned long)[[((id(*)(id, SEL))objc_msgSend)(data, s) description] length]);
      }
    } else {
      printf("AuthKit: anisetteDataWithError: missing\n");
    }
  }
  return 0;
}
