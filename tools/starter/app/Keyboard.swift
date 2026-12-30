// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The keyboard and the mouse of this Mac in the words of the core (kern/tasten.py): what macOS calls a key, what stands on it, where it lies, and which one was pressed just now.
// Nothing in here has a look. What draws it is elsewhere.
import AppKit
import Carbon.HIToolbox
import Synchronization

/// The keys of a Mac by the names of the core, which go by the place on a US keyboard.
enum Keyboard {
    private static let signs: [Int: String] = [
        kVK_ANSI_A: "A", kVK_ANSI_B: "B", kVK_ANSI_C: "C", kVK_ANSI_D: "D", kVK_ANSI_E: "E", kVK_ANSI_F: "F", kVK_ANSI_G: "G", kVK_ANSI_H: "H", kVK_ANSI_I: "I", kVK_ANSI_J: "J",
        kVK_ANSI_K: "K", kVK_ANSI_L: "L", kVK_ANSI_M: "M", kVK_ANSI_N: "N", kVK_ANSI_O: "O", kVK_ANSI_P: "P", kVK_ANSI_Q: "Q", kVK_ANSI_R: "R", kVK_ANSI_S: "S", kVK_ANSI_T: "T",
        kVK_ANSI_U: "U", kVK_ANSI_V: "V", kVK_ANSI_W: "W", kVK_ANSI_X: "X", kVK_ANSI_Y: "Y", kVK_ANSI_Z: "Z", kVK_ANSI_0: "0", kVK_ANSI_1: "1", kVK_ANSI_2: "2", kVK_ANSI_3: "3",
        kVK_ANSI_4: "4", kVK_ANSI_5: "5", kVK_ANSI_6: "6", kVK_ANSI_7: "7", kVK_ANSI_8: "8", kVK_ANSI_9: "9", kVK_ANSI_Minus: "Minus", kVK_ANSI_Equal: "Equal",
        kVK_ANSI_LeftBracket: "BracketLeft", kVK_ANSI_RightBracket: "BracketRight", kVK_ANSI_Backslash: "Backslash", kVK_ANSI_Semicolon: "Semicolon", kVK_ANSI_Quote: "Quote",
        kVK_ANSI_Comma: "Comma", kVK_ANSI_Period: "Period", kVK_ANSI_Slash: "Slash"]
    private static let others: [Int: String] = [
        kVK_Space: "Space", kVK_Return: "Enter", kVK_Tab: "Tab", kVK_Delete: "Backspace", kVK_Escape: "Escape", kVK_UpArrow: "ArrowUp", kVK_DownArrow: "ArrowDown", kVK_LeftArrow: "ArrowLeft",
        kVK_RightArrow: "ArrowRight", kVK_Help: "Insert", kVK_ForwardDelete: "Delete", kVK_Home: "Home", kVK_End: "End", kVK_PageUp: "PageUp", kVK_PageDown: "PageDown",
        kVK_F1: "F1", kVK_F2: "F2", kVK_F3: "F3", kVK_F4: "F4", kVK_F5: "F5", kVK_F6: "F6", kVK_F7: "F7", kVK_F8: "F8", kVK_F9: "F9", kVK_F10: "F10", kVK_F11: "F11", kVK_F12: "F12",
        kVK_F13: "F13", kVK_F14: "F14", kVK_F15: "F15", kVK_F16: "F16", kVK_F17: "F17", kVK_F18: "F18", kVK_F19: "F19", kVK_ANSI_Keypad0: "Num0", kVK_ANSI_Keypad1: "Num1",
        kVK_ANSI_Keypad2: "Num2", kVK_ANSI_Keypad3: "Num3", kVK_ANSI_Keypad4: "Num4", kVK_ANSI_Keypad5: "Num5", kVK_ANSI_Keypad6: "Num6", kVK_ANSI_Keypad7: "Num7", kVK_ANSI_Keypad8: "Num8",
        kVK_ANSI_Keypad9: "Num9", kVK_ANSI_KeypadPlus: "NumAdd", kVK_ANSI_KeypadMinus: "NumSubtract", kVK_ANSI_KeypadMultiply: "NumMultiply", kVK_ANSI_KeypadDivide: "NumDivide",
        kVK_ANSI_KeypadDecimal: "NumDecimal", kVK_ANSI_KeypadEnter: "NumEnter"]
    /// Shift and the like say in the flags of an event whether they are down, each side with a bit of its own
    private static let holding: [Int: (name: String, bit: Int32)] = [
        kVK_Shift: ("LeftShift", NX_DEVICELSHIFTKEYMASK), kVK_RightShift: ("RightShift", NX_DEVICERSHIFTKEYMASK), kVK_Control: ("LeftControl", NX_DEVICELCTLKEYMASK),
        kVK_RightControl: ("RightControl", NX_DEVICERCTLKEYMASK), kVK_Command: ("LeftAlt", NX_DEVICELCMDKEYMASK), kVK_RightCommand: ("RightAlt", NX_DEVICERCMDKEYMASK),
        kVK_Option: ("Option", NX_DEVICELALTKEYMASK), kVK_RightOption: ("Option", NX_DEVICERALTKEYMASK)]

    /// The key left of the 1 and the one beside the left Shift. On a keyboard as in Europe macOS has their numbers the other way round, and Wine turns that back.
    private static func corners(iso: Bool) -> [Int: String] {
        iso ? [kVK_ISO_Section: "Backquote", kVK_ANSI_Grave: "IntlBackslash"] : [kVK_ANSI_Grave: "Backquote", kVK_ISO_Section: "IntlBackslash"]
    }

    static var isISO: Bool { Int(KBGetLayoutType(Int16(LMGetKbdType()))) == kKeyboardISO }

    /// What stands on these goes by the keyboard the Mac is set to
    static func lettered(iso: Bool) -> [Int: String] { signs.merging(corners(iso: iso)) { $1 } }

    /// nil: The game never hears of this key.
    static func name(of code: UInt16, iso: Bool = isISO) -> String? { others[Int(code)] ?? lettered(iso: iso)[Int(code)] }

    /// Shift and the like, whether it went down or up
    static func name(ofHeld code: UInt16) -> String? { holding[Int(code)]?.name }

    /// The key that has just gone down, nil when it went up, or for fn. Of Caps Lock macOS only tells that it was switched.
    static func held(_ event: NSEvent) -> String? {
        if Int(event.keyCode) == kVK_CapsLock { return "CapsLock" }
        guard let key = holding[Int(event.keyCode)], event.modifierFlags.rawValue & UInt(key.bit) != 0 else { return nil }
        return key.name
    }
}

/// What stands on the keys of this Mac, for the core: {"Z": "Y", …} on a German keyboard. macOS tells it only the main thread, and the core is asked from others.
enum Letters {
    private static let kept = Mutex("{}")
    @Sendable static func now() -> String { kept.withLock { $0 } }
    /// The same to draw them
    static var signs: [String: String] { (try? JSONDecoder().decode([String: String].self, from: Data(now().utf8))) ?? [:] }

    @MainActor static func look() {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(), let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return }
        let layout = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data, coder = JSONEncoder()
        coder.outputFormatting = .sortedKeys
        if let line = try? coder.encode(named(layout, iso: Keyboard.isISO, kind: UInt32(LMGetKbdType()))) { kept.withLock { $0 = String(decoding: line, as: UTF8.self) } }
    }

    static func named(_ layout: Data, iso: Bool, kind: UInt32) -> [String: String] {
        layout.withUnsafeBytes { bytes in
            guard let table = bytes.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self) else { return [:] }
            return Keyboard.lettered(iso: iso).reduce(into: [:]) { all, key in
                var dead: UInt32 = 0, count = 0, signs = [UniChar](repeating: 0, count: 4)
                guard UCKeyTranslate(table, UInt16(key.key), UInt16(kUCKeyActionDisplay), 0, kind, OptionBits(kUCKeyTranslateNoDeadKeysMask), &dead, signs.count, &count, &signs) == noErr, count > 0 else { return }
                let sign = String(utf16CodeUnits: signs, count: count), large = sign.uppercased()
                all[key.value] = large.count == sign.count ? large : sign       // ß has no large one
            }
        }
    }
}

/// Where the keys lie, to draw a keyboard: that of a MacBook, in rows. One is the way from a letter to the next one, and every row is as wide as the others.
/// fn is not there, the game never hears of it. In its place each arrow is a whole key, so that there is room to write on it.
struct KeyPlan {
    struct Key: Identifiable, Hashable {
        let id: String                  // as the core calls it, or what else lies there: "Option", "RightOption", "TouchID", which do nothing in the game
        let x, y, width: Double
        var height = 1.0
        var notch = 0.0                 // the Return of Europe is as much narrower below, on its left side
    }
    static let width = 14.5
    let keys: [Key]
    let rows: Int

    /// `top`: with Esc and F1 to F12. Without them Esc lies left of the 1, as many draw it, and the key that is there is missing.
    init(iso: Bool, top: Bool = true) {
        typealias Row = [(String, Double)]
        func plain(_ names: String...) -> Row { names.flatMap { $0.split(separator: " ") }.map { (String($0), 1) } }
        let first: Row = [("Escape", 1.5)] + (1...12).map { ("F\($0)", 1) } + [("TouchID", 1)]
        let digits = plain(top ? "Backquote" : "Escape", "1 2 3 4 5 6 7 8 9 0 Minus Equal") + [("Backspace", 1.5)]
        let upper = [("Tab", 1.5)] + plain("Q W E R T Y U I O P BracketLeft BracketRight") + (iso ? [("Enter", 1)] : plain("Backslash"))
        let middle = [("CapsLock", 1.75)] + plain("A S D F G H J K L Semicolon Quote") + (iso ? plain("Backslash") : [("Enter", 1.75)])
        let lower = [("LeftShift", iso ? 1.25 : 2.25)] + plain(iso ? "IntlBackslash" : "", "Z X C V B N M Comma Period Slash") + [("RightShift", 2.25)]
        let last = plain("LeftControl Option") + [("LeftAlt", 1.25), ("Space", 5), ("RightAlt", 1.25)] + plain("RightOption ArrowLeft ArrowUp ArrowDown ArrowRight")
        let all = (top ? [first] : []) + [digits, upper, middle, lower, last]
        rows = all.count
        keys = all.enumerated().flatMap { y, row in
            var x = 0.0
            return row.map { name, width in
                defer { x += width }
                return name == "Enter" && iso ? Key(id: name, x: x, y: Double(y), width: width, height: 2, notch: 0.25) : Key(id: name, x: x, y: Double(y), width: width)
            }
        }
    }
}

/// Which keys are down right now, as long as the keyboard is on the page. It only looks on: every key still does what it does.
@MainActor @Observable
final class KeyWatcher {
    private(set) var down: Set<String> = []
    @ObservationIgnored private var watch: Any?
    @ObservationIgnored private var away: NSObjectProtocol?

    func begin() {
        guard watch == nil else { return }
        watch = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp, .flagsChanged]) { [weak self] event in
            MainActor.assumeIsolated { self?.hear(event) }
            return event
        }
        away = NotificationCenter.default.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { [weak self] _ in MainActor.assumeIsolated { self?.down = [] } }
    }

    func end() {
        if let watch { NSEvent.removeMonitor(watch) }
        if let away { NotificationCenter.default.removeObserver(away) }
        (watch, away, down) = (nil, nil, [])
    }

    func hear(_ event: NSEvent) {
        switch event.type {
        case .keyDown: if let name = Keyboard.name(of: event.keyCode) { down.insert(name) }
        case .keyUp: if let name = Keyboard.name(of: event.keyCode) { down.remove(name) }
        default:
            guard let name = Keyboard.name(ofHeld: event.keyCode) else { return }
            if Keyboard.held(event) == name, name != "CapsLock" { down.insert(name) } else { down.remove(name) }
        }
    }
}

/// Waits for the next key, button of the mouse or turn of its wheel, wherever in the app it comes. Only while somebody chooses one: otherwise it does not listen.
@MainActor
final class KeyCatcher {
    /// `unknown`: The game never hears of this one. `cancel`: Esc.
    enum Caught: Equatable { case key(String), unknown, cancel }
    private var watch: Any?
    private var rolled: CGFloat = 0
    private var tell: ((Caught) -> Void)?
    var listening: Bool { watch != nil }

    /// Tells every one it hears until `stop`: One that is refused is not the end.
    func listen(_ tell: @escaping (Caught) -> Void) {
        (self.tell, rolled) = (tell, 0)
        guard watch == nil else { return }
        watch = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged, .leftMouseDown, .rightMouseDown, .otherMouseDown, .scrollWheel]) { [weak self] event in
            nonisolated(unsafe) let event = event           // this is the main thread, macOS only does not say so
            return MainActor.assumeIsolated { self?.hear(event) == true } ? nil : event
        }
    }

    func stop() {
        if let watch { NSEvent.removeMonitor(watch) }
        (watch, tell) = (nil, nil)
    }

    /// Returns true if it was meant for this, and nothing else gets it then.
    func hear(_ event: NSEvent) -> Bool {
        guard let tell else { return false }
        func take(_ name: String?) { tell(name.map(Caught.key) ?? .unknown) }
        switch event.type {
        case .keyDown:
            if event.modifierFlags.contains(.command) { return false }         // ⌘Q quits as ever
            if event.isARepeat { return true }                                  // of the key that has begun this
            if Int(event.keyCode) == kVK_Escape { tell(.cancel) } else { take(Keyboard.name(of: event.keyCode)) }
        case .flagsChanged:
            if let name = Keyboard.held(event) { take(name) }
            return false                                                        // macOS goes on counting which of them are down
        case .leftMouseDown: take("MouseLeft")
        case .rightMouseDown: take("MouseRight")
        case .otherMouseDown: take([2: "MouseMiddle", 3: "Mouse4", 4: "Mouse5"][event.buttonNumber])
        case .scrollWheel:
            guard event.momentumPhase.isEmpty else { return true }              // a swipe from before runs out
            rolled += event.isDirectionInvertedFromDevice ? -event.scrollingDeltaY : event.scrollingDeltaY
            guard abs(rolled) >= (event.hasPreciseScrollingDeltas ? 20 : 0.1) else { return true }      // a finger that trembles
            let up = rolled > 0
            rolled = 0
            take(up ? "WheelUp" : "WheelDown")
        default: return false
        }
        return true
    }
}
