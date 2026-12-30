// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// After an update that needs new shaders the game waits for "Make native", without a window. Click.swift calls this, in a run of its own. What the workshop says stands in
// werkstatt.json, and a stand-in for it reads that (WERKSTATT in bausteine.py). Everything between it and the window is the real one.
import SwiftUI

extension Click {
    @MainActor static func native(_ starter: Starter, act: (String) throws -> Void, check: (String, Bool) -> Void, wait: @MainActor (String, () -> Bool) async -> Void) async throws {
        let fine = starter.status!, why = "Before you play, this Mac has to make new shaders. It takes about 3 min on this Mac."
        typealias Said = [String: Any]
        /// What the core says about the shaders
        func shaders(_ more: Said) throws -> Shaders {
            let all = (["ok": true, "done": false, "running": false, "ready": 9, "total": 9, "text": "t"] as Said).merging(more) { $1 }
            return try JSONDecoder().decode(Shaders.self, from: JSONSerialization.data(withJSONObject: all))
        }
        func button(_ starter: Starter) -> NSMenuItem? { Lines(PlayButton(), starter).all.first { !$0.title.isEmpty } }
        func height(_ starter: Starter) -> CGSize { NSHostingController(rootView: PlayButton().environment(starter)).sizeThatFits(in: CGSize(width: 1000, height: 200)) }

        // What it shows. The part that is missing may be a small one, only those for hair, or all
        let part = try shaders(["small": true, "ready": 0, "must": true, "why": why]), hair = try shaders(["faster": true, "must": true, "why": why]), all = try shaders(["must": true, "why": why])
        let full = try shaders(["must": true, "why": why, "fix": "space"]), setup = try shaders(["must": true, "why": why, "fix": "setup"])
        let anyway = try shaders(["faster": true, "must": false, "why": "You can play without it."]), older = try shaders(["faster": true]), first = try shaders([:]), ready = try shaders(["done": true, "must": false, "why": ""])
        let original = fine.but(choice: fine.choice.merging(["version": .name("original")]) { $1 })
        func view(_ shaders: Shaders, _ work: Starter.Work = .none, _ status: Status? = nil, said: [Message] = [], update: Message? = nil) -> Starter {
            Starter(status: status ?? fine, shaders: shaders, work: work, messages: said, update: update)
        }
        for (name, one) in [("a small part", part), ("hair", hair), ("everything", all), ("something Setup can put right", setup)] {
            let one = view(one)
            check("\(name): the big button makes the shaders", button(one)?.title == "Make native" && button(one)?.isEnabled == true)
            check("\(name): why stands above every page", PageName.allCases.allSatisfy { one.topic(on: $0) == .locked } && one.obstacle.isEmpty)
            check("\(name): the tab says so too, and the first steps do not come back", one.news(on: .shaders) == "Make native is needed" && !StepsCard.needed(fine, one.shaders))
            check("\(name): no way leads past it through the benchmark", Lines(PerformancePage(), one).texts.contains("Please click \"Make native\" first.")
                && Lines(PerformancePage(), one).all.first { $0.title == "Benchmark…" }?.isEnabled == false)
        }
        check("no card says that everything is ready", [part, hair].allSatisfy { $0.count == "All but a few of 9 ready for this graphics chip" } && all.count == "9 of 9 ready for this graphics chip" && older.count == all.count)
        for (name, one) in [("after two errors of ours", anyway), ("only faster", older), ("the first time", first), ("ready", ready)] {
            check("\(name): the big button starts the game", button(view(one))?.title == "Start game" && button(view(one))?.isEnabled == true && !view(one).mustPrepare)
            check("\(name): so does the benchmark", !Lines(PerformancePage(), view(one)).texts.contains("Please click \"Make native\" first."))
        }
        check("after two errors of ours it says why it starts", PageName.allCases.allSatisfy { view(anyway).topic(on: $0) == .anyway } && !StepsCard.needed(fine, anyway)
            && anyway.count.hasPrefix("All but a few") && view(anyway).news(on: .shaders) == "Make native is needed")
        check("the first time the steps recommend it as before", StepsCard.needed(fine, first) && view(first).topic(on: .game) == nil)
        check("on a full disk the button waits, and the strip says for what", button(view(full))?.title == "Make native" && button(view(full))?.isEnabled == false && view(full).noRoom && view(full).topic(on: .game) == .locked
            && Lines(ShadersPage(), view(full)).all.filter { ["Make native", "Prewarm"].contains($0.title) }.map(\.isEnabled) == [false, false])
        check("beside the original WinMac the card says it", Lines(ShadersPage(), view(full, .none, original)).texts.contains(why) && !Lines(ShadersPage(), view(full)).texts.contains(why))
        check("the original WinMac has shaders of its own", button(view(all, .none, original))?.title == "Start game" && [all, anyway].allSatisfy { view($0, .none, original).topic(on: .game) == nil })
        let lacking = fine.but(start: .init(ok: false, reason: "A file is missing: wine."))
        check("whatever keeps the game from starting comes first", view(all, .none, lacking).topic(on: .game) == .locked && view(all, .none, lacking).obstacle == "A file is missing: wine." && button(view(all, .none, lacking))?.isEnabled == false)
        let done = Message(art: "done", text: "Version x is in use now. Please quit and reopen HybridMac.")
        check("right after an update its own last words stay", view(all, said: [done], update: done).topic(on: .game) == .last && view(all, said: [done]).topic(on: .game) == .locked
            && view(all, said: [done, Message(text: "x")], update: done).topic(on: .game) == .locked)
        // The same place, and as high. It can only be a little wider, and is never cut off
        let working = view(all, .shaders), high = [view(ready), view(all), view(full), working].map(height)
        check("the button keeps its size \(high)", Set(high.map(\.height)).count == 1 && high.dropFirst().allSatisfy { abs($0.width - high[0].width) < 24 }
            && NSHostingController(rootView: PlayButton().environment(working)).sizeThatFits(in: CGSize(width: 60, height: 200)) == high[3])
        check("while it works a double-click cannot stop it", button(working)?.title == "Make native" && button(working)?.isEnabled == false && PageName.allCases.map(working.topic) == [.working, .working, .working, nil, .working, .working])

        // What it does. From here on the core says it
        let mac = URL(filePath: starter.core!.paths!).deletingLastPathComponent().deletingLastPathComponent(), stand = mac.appending(path: "werkstatt.json")
        let there = mac.appending(path: "hybrid/warm/WERKSTATT.json"), kept = mac.appending(path: "zustand/native-gezeigt")
        try FileManager.default.copyItem(at: starter.core!.repo.deletingLastPathComponent().appending(path: "werkstatt.py"), to: mac.appending(path: "werkstatt.py"))
        try "{}".write(to: there, atomically: true, encoding: .utf8)
        let good: Said = ["bereit": true, "fertig": 9, "gesamt": 9, "text": ""], building: Said = ["art": "progress", "text": "Building", "fertig": 1, "gesamt": 2], finished: Said = ["art": "done", "text": "Shaders ready."]
        /// The workshop says this from now on, and that when somebody clicks "Make native"
        func say(_ more: Said = [:], _ lines: [Any], then: Said? = nil) throws {
            let now = (["noetig": true, "warum": why, "fassung": "f1", "gesamt": 9, "text": "t"] as Said).merging(more) { $1 }
            try JSONSerialization.data(withJSONObject: ["stand": now, "alles": lines, "danach": then ?? good] as Said).write(to: stand, options: .atomic)
        }
        func asks() -> Bool { starter.due?.id.hasPrefix("native-") == true }       // this Mac has other popups too
        func titles() -> [String] { [button(starter)?.title ?? "-", button(starter)?.isEnabled == true ? "on" : "off"] }
        (starter.page, starter.answered) = (.game, [:])
        try act("gut")
        try say([:], [building, finished])
        await starter.loadShaders()
        check("the window knows it from the core", starter.mustPrepare && starter.shaders?.why == why && titles() == ["Make native", "on"])
        starter.play()
        starter.play(benchmark: "x")
        try await Task.sleep(for: .milliseconds(300))
        check("no key and no benchmark starts the game", !starter.busy && starter.messages.allSatisfy { $0.art != "running" })

        // The popup of a new version
        check("a popup says it first of all", starter.due?.id == "native-f1" && starter.due?.title == "Your Mac needs new shaders" && starter.due?.text == why && starter.due?.buttons.map(\.title) == ["Make native", "Not now"])
        starter.showPopup()
        starter.answer(starter.popup!, with: starter.popup!.buttons[1])
        await wait("Not now closes it") { !starter.replying && starter.popup == nil && (try? String(contentsOf: kept, encoding: .utf8)) == "native-f1" }
        check("nothing else happens, and the game still waits", !starter.busy && starter.page == .game && !asks() && titles() == ["Make native", "on"])
        starter.answered = [:]
        await starter.loadShaders()
        check("the core does not ask twice for one version", starter.mustPrepare && starter.shaders?.popups?.list.isEmpty == true && !asks())
        try say(["fassung": "f2"], [building, "warten"])
        await starter.loadShaders()
        starter.showPopup()
        check("but for the next one", starter.popup?.id == "native-f2")
        starter.answer(starter.popup!, with: starter.popup!.buttons[0])
        await wait("its button begins at once, and the tab shows how far it is") { starter.work == .shaders && starter.share == 0.5 && starter.page == .shaders }
        check("then the big button only shows that it works", titles() == ["Make native", "off"])
        starter.stop()
        await wait("Pause stops it") { !starter.busy }
        check("and that is no way around it", starter.notice == nil && starter.messages.last?.art == "paused" && titles() == ["Make native", "on"] && starter.topic(on: .game) == .locked)

        // Quitting the app is a pause, too. It closes when the work has ended, so nothing goes on that nobody can see
        let closing = Closing()
        closing.starter = starter
        check("nothing works, so the app closes at once", closing.applicationShouldTerminate(.shared) == .terminateNow)
        starter.prepareShaders(all: true)
        await wait("it works again") { starter.work == .shaders && starter.share == 0.5 }
        check("quitting waits for it", closing.applicationShouldTerminate(.shared) == .terminateLater && starter.stopping)
        await wait("and it ends like with Pause") { !starter.busy && starter.messages.last?.art == "paused" }

        // Right after an update this window is still the old one. The new one asks
        try say(["fassung": "f3"], [finished])
        starter.use(version: "x", agreed: true)
        await wait("another version is in use") { !starter.busy && starter.justUpdated }
        check("its popup waits until the window was opened anew", starter.mustPrepare && starter.shaders?.popups?.list.map(\.id) == ["native-f3"] && !asks())

        // Return is for the big button. The window it stands in for this is never shown
        func enter() -> Bool {
            let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 400, height: 120), styleMask: .borderless, backing: .buffered, defer: false)
            window.contentView = NSHostingView(rootView: PlayButton().environment(starter))
            window.contentView!.layoutSubtreeIfNeeded()
            return window.performKeyEquivalent(with: NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil,
                                                                      characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)!)
        }
        try say(["fassung": "f2"], [building, finished])
        let pressed = enter()
        await wait("Return makes the shaders, not the game") { pressed && starter.work == .shaders }
        await wait("they are ready") { !starter.busy }
        check("and it is Start game again", titles() == ["Start game", "on"] && !starter.mustPrepare && starter.shaders?.done == true)
        try await Task.sleep(for: .milliseconds(300))
        check("the game does not start by itself", !starter.busy && starter.messages.map(\.art) == ["done"])

        // A full disk. As soon as there is room the button works, without opening the app anew
        try say(["fassung": "f2", "hilft": "platz", "warum": "Please free up 1.4 GB more."], [finished])
        await starter.loadShaders()
        check("with a full disk nothing begins", titles() == ["Make native", "off"] && !enter() && starter.shaders?.why == "Please free up 1.4 GB more. The game itself needs 17 GB of free space to start.")
        try say(["fassung": "f2"], [["art": "error", "text": "x"]], then: ["noetig": true, "warum": why, "fassung": "f2", "gesamt": 9, "text": "t"])
        await starter.comeBack()
        check("whoever has made room comes back and goes on", titles() == ["Make native", "on"])
        // An error of ours. The core decides how often is too often
        starter.prepareShaders(all: true)
        await wait("an error is said") { !starter.busy && starter.notice?.text == "x" }
        check("and the game still waits", titles() == ["Make native", "on"])
        starter.notice = nil
        try say(["fassung": "f2"], [["art": "error", "text": "x"]], then: ["noetig": false, "warum": "You can play without it.", "fassung": "f2", "gesamt": 9, "text": "t"])
        starter.prepareShaders(all: true)
        await wait("another one") { !starter.busy && starter.notice?.text == "x" }
        check("then it starts, and the strip says why", titles() == ["Start game", "on"] && starter.topic(on: .game) == .anyway && starter.playsAnyway == "You can play without it.")
        starter.notice = nil

        // The window does not know it yet, for example because macOS was updated while it was open: the core does
        try say(["fassung": "f2"], [finished])
        starter.play()
        await wait("the core refuses the start") { !starter.busy && starter.notice?.text == why + " Please click \"Make native\" first." }
        check("and from then on the window knows it", titles() == ["Make native", "on"] && starter.openLog == nil)
        starter.notice = nil

        for file in [mac.appending(path: "werkstatt.py"), stand, there, kept] { try FileManager.default.removeItem(at: file) }
        (starter.page, starter.answered) = (.game, [:])
        await starter.loadShaders()
        check("without all that the game starts as before", titles() == ["Start game", "on"] && starter.topic(on: .game) == .last)
    }
}
