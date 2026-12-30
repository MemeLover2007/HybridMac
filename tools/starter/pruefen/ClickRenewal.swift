// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The window makes room for the one an update or "Go back" has put in its place (Renewal.swift), and never at the wrong moment. Click.swift calls this, in a run of its own.
// The apps are folders with an Info.plist. "open" is a stand-in that writes down what it should open, and nothing here quits.
import AppKit

extension Click {
    /// How often the window would have quit
    @MainActor private final class Quits { var count = 0 }

    @MainActor static func renewal(_ core: Core, check: (String, Bool) -> Void, wait: @MainActor (String, () -> Bool) async -> Void) async throws {
        let files = FileManager.default, d = core.repo.deletingLastPathComponent(), mine = "aaaaaaaaaaaa", new = "bbbbbbbbbbbb"
        let apps = d.appending(path: "Programs"), app = apps.appending(path: "HybridMac.app"), home = d.appending(path: "home of the window"), opened = d.appending(path: "opened")
        for folder in ["Programs", "bin", "home of the window/Library/Application Support/WinMac-Hybrid"] { try files.createDirectory(at: d.appending(path: folder), withIntermediateDirectories: true) }
        func script(_ code: Int) throws {
            let file = d.appending(path: "bin/open")
            try "#!/bin/sh\necho \"$@\" >> '\(opened.path)'\nexit \(code)\n".write(to: file, atomically: true, encoding: .utf8)
            try files.setAttributes([.posixPermissions: 0o755], ofItemAtPath: file.path)
        }
        try script(0)
        let quits = Quits()
        var outside = Outside()
        (outside.home, outside.programs, outside.applications) = (home, d.appending(path: "bin"), apps)
        outside.quit = { quits.count += 1 }
        let note = NewWindow.Note.file(outside)
        func calls() -> [String] { ((try? String(contentsOf: opened, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init) }
        /// An app with this source, or none
        func lay(_ source: String?, at place: URL? = nil, id: String = "local.winmac-hybrid.starter", of repo: String? = nil, runs: Bool = true) throws {
            let place = place ?? app, inside = place.appending(path: "Contents/MacOS")
            try? files.removeItem(at: place)
            try files.createDirectory(at: inside, withIntermediateDirectories: true)
            files.createFile(atPath: inside.appending(path: "HybridMac").path, contents: Data(), attributes: [.posixPermissions: runs ? 0o755 : 0o644])
            var info = ["CFBundleIdentifier": id, "WinMacRepo": repo ?? core.repo.path]
            info["HybridMacSource"] = source
            try PropertyListEncoder().encode(info).write(to: place.appending(path: "Contents/Info.plist"))
        }
        /// The window as it was opened before the update
        func window() async -> Starter {
            let starter = Starter(core: core, installer: Installer(outside))
            starter.own = NewWindow.Own(place: app, source: mine)
            await starter.load()
            return starter
        }
        /// What the core says from now on
        func say(running: Bool = false, _ popups: [String] = []) throws {
            let all = popups.map { ["id": $0, "title": $0, "text": "", "points": [String](), "wait": 0, "buttons": [["id": "ok", "title": "OK", "main": true, "go": ""]]] as [String: Any] }
            try JSONSerialization.data(withJSONObject: ["popups": all, "answers": [String](), "deaf": false, "running": running, "checks": 0, "slow": false] as [String: Any]).write(to: d.appending(path: "popups.json"))
        }
        func rest(_ starter: Starter) async throws {        // nothing happens
            starter.showPopup()
            try await Task.sleep(for: .milliseconds(200))
        }

        // When there is one
        try say(["update"])
        try lay(mine)
        var starter = await window()
        check("its own app lies there: everything as before", starter.status != nil && starter.newer == nil && starter.due?.id == "update")
        for (what, change) in [("somebody else's app", { try lay(new, id: "com.example.app") }), ("that of another folder", { try lay(new, of: "/nowhere/WinMac-Hybrid") }), ("one that cannot run", { try lay(new, runs: false) }),
                               ("nothing", { try files.removeItem(at: app) })] as [(String, () throws -> Void)] {
            try change()
            await starter.load()
            check("\(what) in its place does not count", starter.newer == nil && starter.due?.id == "update")
        }
        try lay(new, at: core.repo.appending(path: "aus/HybridMac.app"))
        await starter.load()
        check("if nothing lies there any more, it finds where the new one went", starter.newer?.place.lastPathComponent == "HybridMac.app" && starter.newer?.place.path.contains("/aus/") == true)
        try files.removeItem(at: core.repo.appending(path: "aus"))
        starter.own.source = ""
        try lay(new)
        await starter.load()
        check("one that was not built from a folder stays", starter.newer == nil)

        // When it makes room
        starter = await window()
        check("another app lies there: it is time, and no popup comes before that", starter.newer == NewWindow(place: app, source: new) && starter.renews && starter.due == nil)
        setenv("WINMAC_HYBRID_PFADE", core.paths!, 1)
        await starter.load()
        check("a preview stays: its note would lie in the real folder", starter.newer == nil && !starter.renews)
        unsetenv("WINMAC_HYBRID_PFADE")
        await starter.load()
        check("and without that it is time again", starter.renews)
        func closed(_ what: String, _ begin: () -> Void, _ end: () -> Void) async throws {
            begin()
            try await rest(starter)
            check("not with \(what)", !starter.renews && starter.popup?.id != "update" && calls().isEmpty && quits.count == 0)
            end()
            check("but after that", starter.renews)
        }
        try await closed("a message", { starter.notice = .init(title: "a", text: "b") }, { starter.notice = nil })
        try await closed("a question", { starter.question = Message(art: "question", text: "?") }, { starter.question = nil })
        try await closed("the question about new shaders", { starter.switchTo = Message(art: "confirm", text: "?") }, { starter.switchTo = nil })
        try await closed("the list of versions", { starter.goingBack = Versions(now: "a", chosen: "b", missing: "", versions: []) }, { starter.goingBack = nil })
        try await closed("the keys", { starter.showingKeys = true }, { starter.showingKeys = false })
        try await closed("a popup", { starter.popup = .init(id: "x", title: "", text: "", points: [], advice: nil, wait: 0, buttons: []) }, { starter.popup = nil })
        try say(running: true)
        await starter.load()
        try await rest(starter)
        check("not while the game runs, wherever it was started", starter.newer != nil && !starter.renews && calls().isEmpty)
        try say()
        let hung = URL(filePath: core.paths!).deletingLastPathComponent().appending(path: "Mac-Neustart-noetig.json")
        try "{}".write(to: hung, atomically: true, encoding: .utf8)
        await starter.load()
        try await rest(starter)
        check("not after the graphics chip has hung: the Mac has to be restarted first", starter.status?.blocked.isEmpty == false && !starter.renews && calls().isEmpty)
        try files.removeItem(at: hung)
        await starter.load()
        starter.goBack(to: "2026-12-28-3")
        await wait("an update or \"Make native\" works") { starter.busy && starter.progress != nil }
        try await rest(starter)
        check("not while that works", !starter.renews && calls().isEmpty)
        starter.stop()
        await wait("it ends") { !starter.busy }
        check("then it is time", starter.renews && starter.notice == nil)
        starter.showPopup()
        check("once is enough", starter.renewed && !starter.renews)
        starter.showPopup()
        starter.play()
        check("and nothing starts any more", starter.busy && starter.work == .none)
        await wait("the new one opens, and this one quits") { quits.count == 1 }
        check("at its place, although this one runs from there", calls() == ["-n \(app.path)"])
        check("and the note says to which", NewWindow.Note.read(outside)?.source == new)

        // Never in a circle
        starter = await window()
        try await rest(starter)
        check("not twice to the same one, whatever opened", starter.newer == nil && calls().count == 1 && quits.count == 1)
        try lay("cccccccccccc")
        await starter.load()
        check("but to the next one", starter.renews)
        try lay(nil)
        await starter.load()
        check("and to one from before, which does not say its source", starter.renews && starter.newer?.source == "")
        try script(1)
        starter.showPopup()
        await wait("if it does not open, it says what helps") { starter.notice?.text.contains("⌘Q, then open it again") == true }
        starter.notice = nil
        await starter.load()
        try await rest(starter)
        check("and does not try again, and everything works as before", !starter.busy && !starter.renews && calls().count == 2 && quits.count == 1)
        try script(0)
        try files.removeItem(at: note)
        try files.createDirectory(at: note.appending(path: "in the way"), withIntermediateDirectories: true)
        starter = await window()
        starter.showPopup()
        await wait("without a note it stays") { starter.notice != nil }
        check("because it would not know next time", calls().count == 2 && quits.count == 1)
        try files.removeItem(at: note)

        // What somebody reads
        starter = await window()
        starter.use(version: "x", agreed: true)
        await wait("after an update") { !starter.busy && starter.justUpdated }
        check("it goes at once: the new one says what is new", starter.renews && starter.notice == nil)
        starter = await window()
        starter.goBack(to: "2026-12-28-1")
        await wait("after \"Go back\" the last words come first") { starter.notice?.text == "You are back on version 1." }
        check("the older window does not know them", !starter.renews)
        starter.notice = nil
        check("and then it goes", starter.renews)
        try lay(mine)
        starter = await window()
        starter.goBack(to: "2026-12-28-1")
        await wait("with the same window") { !starter.busy && starter.justUpdated }
        check("they stand in the strip as before", starter.notice == nil && !starter.renews && starter.messages.last?.text == "You are back on version 1.")

        // In the new window: first why, then "Make native"
        let mac = URL(filePath: core.paths!).deletingLastPathComponent().deletingLastPathComponent()
        try files.copyItem(at: d.appending(path: "werkstatt.py"), to: mac.appending(path: "werkstatt.py"))
        try "{}".write(to: mac.appending(path: "hybrid/warm/WERKSTATT.json"), atomically: true, encoding: .utf8)
        try JSONSerialization.data(withJSONObject: ["stand": ["noetig": true, "warum": "Why.", "fassung": "f1", "gesamt": 9, "text": "t"] as [String: Any], "alles": [String](), "danach": [String: Any]()] as [String: Any])
            .write(to: mac.appending(path: "werkstatt.json"))
        try say(["updated", "update"])
        starter = await window()
        await starter.loadShaders()
        check("it says first why it opened anew", starter.mustPrepare && starter.due?.id == "updated")
        starter.showPopup()
        starter.answer(starter.popup!, with: starter.popup!.buttons[0])
        await wait("that is read") { !starter.replying }
        check("then that new shaders are needed, and then the rest", starter.due?.id == "native-f1")
    }
}
