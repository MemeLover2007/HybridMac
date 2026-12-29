// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// After an update or "Go back" another app lies where this one was started, but this one goes on: the red button only closes its window, and a click in the Dock
// shows it again. So it opens the other one and quits, as soon as nothing runs and nothing is open. The core does the same for windows that do not know this
// yet (kern/wechsel.py).
import AppKit

struct NewWindow: Equatable {
    let place: URL
    let source: String      // the checksum of its Swift files, "" in one from before 28 Dec 2026

    /// Which app this is. One that was not built from a folder has no source: it is never replaced (tests, pictures, the one that was downloaded)
    struct Own { var place = Bundle.main.bundleURL, source = Core.noted == nil ? "" : Core.source }

    /// Another app of this folder than `own`, in its place. If nothing is there any more, applications.sh has found a better place for it.
    /// Not for a preview, which has a folder of its own for everything else (WINMAC_HYBRID_PFADE): the note below lies in the real one, and the real window would believe it.
    static func find(instead own: Own, of core: Core, _ outside: Outside) -> NewWindow? {
        let places = [own.place] + [outside.applications, outside.home.appending(path: "Applications"), core.repo.appending(path: "aus")].map { $0.appending(path: "HybridMac.app") }
        guard ProcessInfo.processInfo.environment["WINMAC_HYBRID_PFADE"] == nil, !own.source.isEmpty, let place = places.first(where: outside.exists),
              let there = NSDictionary(contentsOf: place.appending(path: "Contents/Info.plist")),
              there["CFBundleIdentifier"] as? String == "local.winmac-hybrid.starter", Outside.same((there["WinMacRepo"] as? String).map { URL(filePath: $0) }, core.repo),
              FileManager.default.isExecutableFile(atPath: place.appending(path: "Contents/MacOS/HybridMac").path) else { return nil }
        let source = there["HybridMacSource"] as? String ?? ""
        return source == own.source || Note.read(outside)?.source == source ? nil : NewWindow(place: place, source: source)
    }

    /// To which window HybridMac has changed last. Never twice to the same one, so this cannot go round in a circle. The core reads it too: the new window then
    /// says what is new, and when somebody has read that, the note is gone.
    struct Note: Codable {
        var source: String
        var at = Int(Date.now.timeIntervalSince1970)

        static func file(_ outside: Outside) -> URL { outside.support.appending(path: "fenster.json") }
        static func read(_ outside: Outside) -> Note? { (try? Data(contentsOf: file(outside))).flatMap { try? JSONDecoder().decode(Note.self, from: $0) } }
        func write(_ outside: Outside) throws { try JSONEncoder().encode(self).write(to: Self.file(outside), options: .atomic) }
    }
}

extension Starter {
    /// Now is a good moment for the new window. Not after the graphics chip has hung: the Mac has to be restarted then, and after that the new one opens anyway.
    var renews: Bool { newer != nil && !renewed && free && status?.blocked.isEmpty == true }

    /// Without the note nothing changes: it could happen again and again.
    func renew() {
        guard renews, let newer else { return }
        (renewed, leaving) = (true, true)
        Task {
            await stopLooking()
            let outside = installer.outside
            if (try? NewWindow.Note(source: newer.source).write(outside)) != nil, await outside.openApp(newer.place) { return outside.quit() }
            leaving = false
            notice = Notice(title: "HybridMac has another window now", text: "It could not be opened from here. Quit HybridMac with ⌘Q, then open it again.")
        }
    }
}
