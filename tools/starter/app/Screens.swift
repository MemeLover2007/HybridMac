// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// Which screens this Mac has. What follows from them, for the shape of the picture, is decided by the core (kern/bildformat.py).
import AppKit

enum Screens {
    /// Every one that is on, as the core reads it: "built-in 1512x982;external 3440x1440;external 1920x1080 mirrored". In points: only their form counts, and a screen
    /// that stands upright is higher than it is wide. A MacBook that is closed does not name its own. May be asked from any thread.
    @Sendable static func now() -> String {
        var ids = [CGDirectDisplayID](repeating: 0, count: 16), count: UInt32 = 0
        guard CGGetOnlineDisplayList(UInt32(ids.count), &ids, &count) == .success else { return "" }
        return ids.prefix(Int(count)).map { id in
            let size = CGDisplayBounds(id).size
            return "\(CGDisplayIsBuiltin(id) != 0 ? "built-in" : "external") \(Int(size.width))x\(Int(size.height))\(CGDisplayIsInMirrorSet(id) != 0 ? " mirrored" : "")"
        }
        .joined(separator: ";")
    }
}
