// fault-address.h: what lay at the place that the GPU could not read or write, when an order is lost with a page fault. Included by metal-bridge.sh behind error-reason.h.
//
// Metal does not tell the address. macOS writes it into a report of its own about a second later (/Library/Logs/DiagnosticReports/gpuEvent-*.ips, "bif0_fault"). So behind such an error a thread takes down which
// buffers there are, waits for the report and says whose place that is: a buffer that is there (then macOS had taken its memory away), one that was let go, and when (then somebody still used it), or neither.
// Only a buffer has an address that Metal tells. Pictures and structures for ray tracing have none, and which buffers lie in a heap nobody can ask. For those the log names the buffer ahead of the place.
//
// The report does not say which order it is about. One player's Mac wrote two within two seconds, for two orders. So only the last such order goes on looking, and no report is told twice.
//
// The GPU is told nothing. As long as no order is lost with a page fault, each buffer that is let go is written down, the title's and the bridge's own, and that is all.
static void hf_sag(const char *form, ...) __attribute__((format(printf, 1, 2)));
enum { FA_GONE = 4096, FA_SECONDS = 15, FA_ORDERS = 4 };
struct fa_piece { u64 from, size, next; };                  // next: which submission came next when it was let go. 0: it is still there
static struct fa_piece fa_gone[FA_GONE];
static _Atomic u64 fa_gone_n;
static const char *fa_reports = "/Library/Logs/DiagnosticReports";
static void fa_let_go(id<MTLBuffer> b) { fa_gone[atomic_fetch_add_explicit(&fa_gone_n, 1, memory_order_relaxed) % FA_GONE] = (struct fa_piece){ b.gpuAddress, b.length, last_serial + 1 }; }

static void fa_say(u64 order, u64 address, const struct fa_piece *p, size_t n)
{
    const struct fa_piece *in = NULL, *ahead = NULL;
    for (size_t i = 0; i < n; i++, p++) {
        if (address >= p->from && address - p->from < p->size) { if (!in || (in->next && (!p->next || p->next > in->next))) in = p; }      // one that is there, or else the last one that was
        else if (p->size && !p->next && p->from < address && (!ahead || p->from + p->size > ahead->from + ahead->size)) ahead = p;
    }
    char s[300];
    if (!in) snprintf(s, sizeof s, "in no buffer of its own that is there or was let go lately. It can be in a heap, a picture or a structure for ray tracing. The nearest buffer ahead ends %llu bytes before it", address - (ahead ? ahead->from + ahead->size : 0));
    else if (in->next) snprintf(s, sizeof s, "in a buffer of %llu bytes, %llu behind its begin, that was let go when submission %llu came next", in->size, address - in->from, in->next);
    else snprintf(s, sizeof s, "in a buffer of %llu bytes, %llu behind its begin, that is on the list of what the GPU may reach", in->size, address - in->from);
    hf_sag("[winmac-hang] order of submission %llu: its page fault was at the address 0x%llx, says macOS. That is %s\n", order, address, s);
}
static void fa_look(u64 order)                              // an order of this submission ended with a page fault. On a handler's thread
{
    static _Atomic int orders;
    static NSMutableSet *told;
    const int me = atomic_fetch_add(&orders, 1) + 1;
    if (me > FA_ORDERS) return;
    NSDate *const when = NSDate.date;
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{ WM_X86_ORDER
        struct fa_piece *p;
        size_t n = 0;
        @autoreleasepool {                                  // or what the title lets go in the meantime would stay in memory until this thread is done
            os_unfair_lock_lock(&residency_lock);
            os_unfair_lock_lock(&m4_nursery_lock);          // the newest buffers are only on the small list
            NSArray *const there = [residency.allAllocations arrayByAddingObjectsFromArray:m4_nursery_set.allAllocations ?: @[]];
            os_unfair_lock_unlock(&m4_nursery_lock);
            os_unfair_lock_unlock(&residency_lock);
            p = calloc(there.count + FA_GONE, sizeof *p);
            for (id a in p ? there : nil) if ([a conformsToProtocol:@protocol(MTLBuffer)]) p[n++] = (struct fa_piece){ ((id<MTLBuffer>)a).gpuAddress, ((id<MTLBuffer>)a).length, 0 };
        }
        if (p) memcpy(p + n, fa_gone, sizeof fa_gone);
        for (int s = 0, last = p ? FA_SECONDS : 0; s < last; s++) {
            sleep(1);
            if (me < MIN(atomic_load(&orders), FA_ORDERS)) break;           // a later one looks now
            @synchronized (NSFileManager.class) {
                told = told ?: [NSMutableSet new];
                for (NSString *name in [NSFileManager.defaultManager contentsOfDirectoryAtPath:@(fa_reports) error:nil]) {
                    NSString *const path = [@(fa_reports) stringByAppendingPathComponent:name];
                    if (![name hasPrefix:@"gpuEvent"] || [told containsObject:name] || [[NSFileManager.defaultManager attributesOfItemAtPath:path error:nil].fileModificationDate timeIntervalSinceDate:when] < -2) continue;
                    const char *at = strstr([NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil].UTF8String ?: "", "\"bif0_fault\"");
                    if (!at || !(at = strstr(at, "\"address\""))) continue;
                    fa_say(order, strtoull(at + 9 + strspn(at + 9, " :"), NULL, 10), p, n + FA_GONE);
                    [told addObject:name];
                    last = MIN(last, s + 3);                // often a second one comes right behind it
                }
            }
        }
        free(p);
    });
}
static void (*er_page_fault)(u64) = fa_look;                // error-reason.h
