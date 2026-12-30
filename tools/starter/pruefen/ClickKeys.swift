// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The keys somebody puts an action on: what macOS calls them, where they lie, how one is caught, and what the core makes of it. Without a window. Click.swift calls this, in a
// run of its own. The made-up Mac has a program that knows keys of one's own, and all of the core is the real one.
import AppKit
import Carbon.HIToolbox

extension Click {
    @MainActor static func keys(_ real: Core, check: (String, Bool) -> Void, wait: @MainActor (String, () -> Bool) async -> Void) async throws {
        // What macOS calls a key
        check("the keys go by their place on a US keyboard", [0, 6, 16, 49, 36, 123, 65, 114, 105].map { Keyboard.name(of: $0, iso: false) } == ["A", "Z", "Y", "Space", "Enter", "ArrowLeft", "NumDecimal", "Insert", "F13"])
        check("the two corners change places on a keyboard of Europe", [10, 50].map { Keyboard.name(of: $0, iso: false) } == ["IntlBackslash", "Backquote"] && [10, 50].map { Keyboard.name(of: $0, iso: true) } == ["Backquote", "IntlBackslash"])
        check("a key the game never hears of has no name", Keyboard.name(of: 0x3F, iso: false) == nil && Keyboard.name(of: 72, iso: false) == nil)

        // What stands on it
        func letters(_ id: String) -> [String: String]? {
            guard let list = TISCreateInputSourceList([kTISPropertyInputSourceID as String: "com.apple.keylayout." + id] as CFDictionary, true)?.takeRetainedValue() as? [TISInputSource], let source = list.first,
                  let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return nil }
            return Letters.named(Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data, iso: Keyboard.isISO, kind: UInt32(LMGetKbdType()))
        }
        let german = letters("German"), french = letters("French"), us = letters("US")
        check("a German keyboard \(german ?? [:])", german?["Z"] == "Y" && german?["Y"] == "Z" && german?["Semicolon"] == "Ö" && german?["Minus"] == "ß" && german?["W"] == "W")
        check("a French one", french?["Q"] == "A" && french?["W"] == "Z" && french?["Semicolon"] == "M")
        check("a US one stands as the core names its keys", us?["A"] == "A" && us?["Slash"] == "/" && us?["1"] == "1" && us?.count == 48)
        Letters.look()
        check("the core gets those of this Mac \(Letters.now())", ((try? JSONDecoder().decode([String: String].self, from: Data(Letters.now().utf8)))?.count ?? 0) >= 40)

        // Where they lie
        for iso in [false, true] {
            for top in [false, true] {
                let plan = KeyPlan(iso: iso, top: top), what = "\(iso ? "Europe" : "US"), \(top ? "with" : "without") the top row"
                check("every row is as wide as the others: \(what)", plan.rows == (top ? 6 : 5) && (0..<plan.rows).allSatisfy { row in
                    let here = plan.keys.filter { $0.y == Double(row) || ($0.height == 2 && $0.y + 1 == Double(row)) }.sorted { $0.x < $1.x }
                    let edges = here.map { ($0.x + ($0.y < Double(row) ? $0.notch : 0), $0.x + $0.width) }
                    return abs(edges.last!.1 - KeyPlan.width) < 0.001 && edges[0].0 == 0 && zip(edges, edges.dropFirst()).allSatisfy { abs($0.1 - $1.0) < 0.001 }
                })
                check("no key lies there twice: \(what)", Set(plan.keys.map(\.id)).count == plan.keys.count && !plan.keys.contains { $0.id.isEmpty })
                check("every letter lies there: \(what)", Set(Keyboard.lettered(iso: iso).values).subtracting(plan.keys.map(\.id)) == Set((iso ? [] : ["IntlBackslash"]) + (top ? [] : ["Backquote"])))
            }
        }

        // How one is caught
        let catcher = KeyCatcher()
        var caught: [KeyCatcher.Caught] = []
        func key(_ code: Int, down: Bool = true, flags: UInt64 = 0, again: Bool = false) -> NSEvent {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(code), keyDown: down)!
            event.flags = CGEventFlags(rawValue: flags)
            event.setIntegerValueField(.keyboardEventAutorepeat, value: again ? 1 : 0)
            return NSEvent(cgEvent: event)!
        }
        func button(_ type: CGEventType, _ number: Int) -> NSEvent {
            let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: .zero, mouseButton: .left)!
            event.setIntegerValueField(.mouseEventButtonNumber, value: Int64(number))
            return NSEvent(cgEvent: event)!
        }
        func wheel(_ way: Int32, fine: Bool = false, natural: Bool = false, coasting: Bool = false) -> NSEvent {
            let event = CGEvent(scrollWheelEvent2Source: nil, units: fine ? .pixel : .line, wheelCount: 1, wheel1: way, wheel2: 0, wheel3: 0)!
            if natural { event.setIntegerValueField(CGEventField(rawValue: 137)!, value: 1) }
            if coasting { event.setIntegerValueField(.scrollWheelEventMomentumPhase, value: 2) }
            return NSEvent(cgEvent: event)!
        }
        /// What it says to this, and whether it kept it from the rest of the app
        func hears(_ event: NSEvent) -> ([KeyCatcher.Caught], Bool) {
            caught = []
            let kept = catcher.hear(event)
            return (caught, kept)
        }
        func says(_ event: NSEvent, _ what: KeyCatcher.Caught?, kept: Bool = true) -> Bool { hears(event) == ([what].compactMap(\.self), kept) }
        check("nobody is asked for a key, and it lets everything pass", says(key(kVK_ANSI_X), nil, kept: false) && says(button(.leftMouseDown, 0), nil, kept: false) && !catcher.listening)
        catcher.listen { caught.append($0) }
        check("it listens", catcher.listening)
        check("a key", says(key(kVK_ANSI_X), .key("X")) && says(key(kVK_Space), .key("Space")))
        check("a key that is still down from before does not count", says(key(kVK_Space, again: true), nil))
        check("Esc is the way out", says(key(kVK_Escape), .cancel))
        check("⌘Q quits as ever", says(key(kVK_ANSI_Q, flags: CGEventFlags.maskCommand.rawValue), nil, kept: false))
        let left = UInt64(NX_DEVICELSHIFTKEYMASK), right = UInt64(NX_DEVICERSHIFTKEYMASK), shift = CGEventFlags.maskShift.rawValue
        func held(_ code: Int, _ flags: UInt64) -> NSEvent { let event = key(code, flags: flags); let raw = event.cgEvent!; raw.type = .flagsChanged; return NSEvent(cgEvent: raw)! }
        check("Shift by its side", says(held(kVK_Shift, shift | left), .key("LeftShift"), kept: false) && says(held(kVK_RightShift, shift | right), .key("RightShift"), kept: false))
        check("letting go of it is nothing, even while the other one is down", says(held(kVK_Shift, 0), nil, kept: false) && says(held(kVK_Shift, shift | right), nil, kept: false))
        check("fn is not heard of", says(held(kVK_Function, CGEventFlags.maskSecondaryFn.rawValue), nil, kept: false))
        check("Command and Option are named too, so that the core can say why not", says(held(kVK_Command, CGEventFlags.maskCommand.rawValue | UInt64(NX_DEVICELCMDKEYMASK)), .key("LeftAlt"), kept: false)
              && says(held(kVK_RightOption, CGEventFlags.maskAlternate.rawValue | UInt64(NX_DEVICERALTKEYMASK)), .key("Option"), kept: false))
        check("the buttons of the mouse", says(button(.leftMouseDown, 0), .key("MouseLeft")) && says(button(.rightMouseDown, 1), .key("MouseRight"))
              && [2, 3, 4].map { hears(button(.otherMouseDown, $0)).0 } == [[.key("MouseMiddle")], [.key("Mouse4")], [.key("Mouse5")]])
        check("a sixth one does not reach the game", says(button(.otherMouseDown, 5), .unknown))
        check("the wheel", says(wheel(1), .key("WheelUp")) && says(wheel(-1), .key("WheelDown")))
        check("the wheel by what the hand does, not by what the page would", says(wheel(1, natural: true), .key("WheelDown")))
        check("a finger that trembles is nothing yet", says(wheel(6, fine: true), nil) && says(wheel(6, fine: true), nil) && says(wheel(9, fine: true), .key("WheelUp")))
        check("a swipe that runs out is nothing", says(wheel(60, fine: true, coasting: true), nil))
        catcher.stop()
        check("it has stopped", says(key(kVK_ANSI_X), nil, kept: false) && !catcher.listening)

        // What the core makes of it
        let starter = Starter(core: Core(repo: real.repo, paths: real.paths, letters: { "{}" }))
        starter.changeKeys()
        check("before the core has answered there is nothing to change", starter.changingKeys == nil)
        await starter.load()
        check("this program knows keys of one's own", starter.keyChange?.blocked == "" && starter.keyChange?.own == 0 && starter.keyChange?.groups.map(\.rows.count) == [15, 13, 13])
        starter.showingKeys = true
        starter.changeKeys()
        guard let editor = starter.changingKeys else { return check("it opens", false) }
        check("the popover goes, and nothing opens by itself meanwhile", !starter.showingKeys && !starter.free)
        func now(_ action: String) -> [String] { editor.row(action)?.keys.map(\.id) ?? ["?"] }
        func choose(_ action: String, _ slot: Int, _ event: NSEvent) async {
            editor.choose(.init(action: action, slot: slot))
            _ = editor.catcher.hear(event)
            await wait("the core has answered") { !editor.working }
        }
        func answered() async { await wait("the core has answered") { !editor.working } }
        await choose("foot.jump", 0, button(.otherMouseDown, 3))
        check("another key for Jump", now("foot.jump") == ["Mouse4"] && editor.row("foot.jump")?.changed == true && editor.waiting == nil && !editor.catcher.listening && editor.said == .nothing)
        await choose("foot.jump", 1, key(kVK_ANSI_C))
        check("one more, and it says who has lost it", now("foot.jump") == ["Mouse4", "C"] && now("foot.crouch") == ["LeftControl"] && editor.said == .lost("C was Crouch. Crouch has only Left Control now."))
        editor.undo()
        await answered()
        check("one step back, for both", now("foot.jump") == ["Mouse4"] && now("foot.crouch") == ["C", "LeftControl"] && editor.said == .nothing && editor.earlier.count == 1)
        editor.undo()
        await answered()
        check("and all the way", starter.keyChange?.own == 0 && editor.earlier.isEmpty)
        editor.undo()
        check("there is nothing more to undo", !editor.working)

        editor.choose(.init(action: "foot.hit", slot: 0))
        _ = editor.catcher.hear(key(kVK_F8))
        check("F8 does something else, so it goes on asking", editor.waiting != nil && editor.catcher.listening && !editor.working && { if case .refused(let why) = editor.said { why.hasPrefix("F8 gives the pointer back.") } else { false } }())
        _ = editor.catcher.hear(button(.otherMouseDown, 9))
        check("one the game never hears of as well", editor.waiting != nil && { if case .refused(let why) = editor.said { why.contains("does not reach the game") } else { false } }())
        _ = editor.catcher.hear(key(kVK_Escape))
        check("Esc leaves it as it was", editor.waiting == nil && editor.said == .nothing && now("foot.hit") == ["R"] && !editor.working)
        editor.choose(.init(action: "both.pause", slot: 0))
        check("Esc always pauses, nobody can change that", editor.waiting == nil)
        editor.remove(.init(action: "both.pause", slot: 0))
        check("or take it away", !editor.working)
        await choose("foot.hit", 0, key(kVK_ANSI_R))
        check("the same key again changes nothing", editor.earlier.isEmpty && now("foot.hit") == ["R"])
        await choose("foot.shoot", 1, button(.leftMouseDown, 0))
        check("a key that this action has already stands there once", now("foot.shoot") == ["MouseLeft"])
        editor.remove(.init(action: "foot.shoot", slot: 0))
        await answered()
        check("an action without a key", now("foot.shoot").isEmpty)
        editor.reset("foot.shoot")
        await answered()
        check("one action like the first time", now("foot.shoot") == ["MouseLeft", "O"] && starter.keyChange?.own == 0)
        await choose("car.horn", 0, key(kVK_ANSI_H))
        await choose("foot.hit", 0, key(kVK_ANSI_N))
        editor.reset()
        await answered()
        check("all of them like the first time, which can be undone too", starter.keyChange?.own == 0 && editor.earlier.last?["foot.hit"] == ["N"])
        editor.undo()
        await answered()
        check("both are back", now("foot.hit") == ["N"] && now("car.horn") == ["H", "LeftShift", "RightShift"])

        // It cannot be written down
        let folder = URL(filePath: real.paths!).deletingLastPathComponent().path
        func writable(_ yes: Bool) throws { try FileManager.default.setAttributes([.posixPermissions: yes ? 0o755 : 0o555], ofItemAtPath: folder) }
        let steps = editor.earlier.count
        try writable(false)
        await choose("foot.hit", 0, key(kVK_ANSI_X))
        try writable(true)
        check("then the sheet says so, not the window under it", now("foot.hit") == ["N"] && starter.notice == nil && editor.earlier.count == steps && { if case .trouble = editor.said { true } else { false } }())
        starter.changingKeys = nil
        await wait("afterwards popups may come again") { starter.free }
    }
}
