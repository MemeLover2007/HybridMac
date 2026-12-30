// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// What the page Controls is about: which controller is shown, what each of its buttons does in the game right now, and how that is changed. Every word about the game and
// every setting comes from the core. How it looks is in ControlsPage.swift and PadBoard.swift.
import SwiftUI

extension Status {
    /// All that can be set on a controller. A core of an earlier version does not have it.
    struct Controller: Decodable, Sendable {
        /// What a button of the game does somewhere: when it is pressed, held, or pressed twice
        struct Act: Decodable, Sendable, Hashable {
            var tap = "", hold = "", twice = ""
            init(_ tap: String = "") { self.tap = tap }
            init(from decoder: Decoder) throws {
                let box = try decoder.container(keyedBy: Keys.self)
                func text(_ key: Keys) throws -> String { try box.decodeIfPresent(String.self, forKey: key) ?? "" }
                (tap, hold, twice) = (try text(.tap), try text(.hold), try text(.twice))
            }
            private enum Keys: CodingKey { case tap, hold, twice }
            var first: String { [tap, hold, twice].first { !$0.isEmpty } ?? "" }
        }
        /// `place`: which buttons count there, those on foot or those in a car
        struct Situation: Decodable, Sendable, Identifiable { let id, title, place: String }
        struct Scheme: Decodable, Sendable, Identifiable { let id, name: String }
        struct Button: Decodable, Sendable { let foot, car, factory: String; var menu: String?; let changed: Bool }        // `menu`: in the menus and on the map
        struct Sides<Value: Decodable & Sendable>: Decodable, Sendable { let left, right: Value }
        struct Kind: Decodable, Sendable {
            let buttons: [String: Button]
            let swap, invert: Bool
            let dead: Sides<Double?>
            var rest: [Double]?, reach: [Double]?       // from the calibration: where the sticks rest, and how far they get
            let vibration: Int
            let resist: Sides<Int>
            var rumble: Bool?, trigger: Bool?
            let light: String
            let changed: Int
            var missing: [String: [String]]?         // the buttons of the game that nobody can press, on foot and in a car
        }
        let blocked, note, scheme: String
        var own: [String]?          // the kinds of controllers on which anything at all was changed
        let schemes: [Scheme]
        let situations: [Situation]
        let actions: [String: [String: Act]]
        let kinds: [String: Kind]
    }
}

/// A place on a controller that does something: a button, one of the paddles on the back, or a stick that is moved
enum PadSpot: Hashable, Sendable {
    case button(PadButton), paddle(Int), leftStick, rightStick

    /// As the core calls it. nil: a stick has nothing that could be put elsewhere.
    var id: String? {
        switch self {
        case .button(let button): button.rawValue.prefix(1).uppercased() + button.rawValue.dropFirst()
        case .paddle(let number): "Paddle\(number)"
        case .leftStick, .rightStick: nil
        }
    }
}

extension PadKind {
    var hasTriggers: Bool { self == .dualsense }
    var hasLight: Bool { self == .dualsense || self == .dualshock4 }
    var hasPaddles: Bool { self == .xbox }

    func name(_ spot: PadSpot) -> String {
        switch spot {
        case .button(let button): label(button)
        case .paddle(let number): "Back button \(number)"
        case .leftStick: "Left stick"
        case .rightStick: "Right stick"
        }
    }
}

@MainActor @Observable
final class Controls {
    enum Shown: Hashable { case pad(PadKind), keys }
    /// Where a change counts
    enum Reach: String { case both, foot, car }
    /// The page has two parts, for all of it is higher than a window: what the buttons do, and what can be set and tried.
    enum Part: String { case buttons, settings }

    var picked: Shown?                      // somebody wants to see this one. nil: the one that is connected
    var part = Part.buttons {
        didSet {
            (choosing, key) = (nil, nil)
            stopCalibrating()
        }
    }
    var situation = "foot" { didSet { (choosing, key) = (nil, nil) } }
    var choosing: PadSpot? {
        didSet {
            if choosing == nil { reach = .both } else { begun = shown }
            listen()
        }
    }
    var reach = Reach.both
    private(set) var waiting: [String: String] = [:]        // set here, and the core does not know it yet
    var calibration: Calibration?
    var key: String? {                      // whose field is open
        didSet {
            guard key != nil else { return }
            begun = shown
            keys.quiet()
        }
    }
    @ObservationIgnored private(set) lazy var keys = KeyEditor(starter)
    @ObservationIgnored unowned let starter: Starter
    @ObservationIgnored private var saving: Task<Void, Never>?
    @ObservationIgnored private var asking: Task<Void, Never>?
    @ObservationIgnored private var lastLight: [PadKind: String] = [:]
    @ObservationIgnored private var begun: Shown?           // what the open field is about

    init(_ starter: Starter) {
        self.starter = starter
        starter.hub.changed = { [weak self] in self?.look($0) }
    }

    /// Other controllers are connected now. One that has just come is the one to see. What was begun with another one ends: the next stick that moves is not the one that was meant.
    private func look(_ new: PadKind?) {
        if new != nil { picked = nil }
        if let calibration, hub.pad(calibration.kind)?.id != calibration.pad || shown != .pad(calibration.kind) { stopCalibrating() }
        if choosing != nil || key != nil, shown != begun { (choosing, key) = (nil, nil) }
    }

    var status: Status.Controller? { starter.status?.controller }
    var isLocked: Bool { status?.blocked != "" }
    var hub: PadHub { starter.hub }

    var shown: Shown {
        if let picked { return picked }
        if starter.status?.option("controller").map({ starter.value($0).name }) == Starter.keyboard { return .keys }
        return .pad(hub.newest ?? .dualsense)
    }
    var here: Status.Controller.Situation? { status?.situations.first { $0.id == situation } }
    /// What the field asks about: where a change counts only in vehicles, it shows what the buttons do in one.
    var asked: Status.Controller.Situation? { choosing == nil || reach == .both || here?.place == reach.rawValue ? here : status?.situations.first { $0.place == reach.rawValue } }

    // MARK: What a button does

    func settings(_ kind: PadKind) -> Status.Controller.Kind? { status?.kinds[kind.rawValue] }
    private func button(_ spot: PadSpot, on kind: PadKind) -> Status.Controller.Button? { spot.id.flatMap { settings(kind)?.buttons[$0] } }

    /// The button of the game that this one is now, "" for none. `field`: where the open field asks about it
    func game(_ spot: PadSpot, on kind: PadKind, field: Bool = false) -> String { game(spot, on: kind, in: (field ? asked : here)?.place == "car" ? .car : .foot) }
    /// The same in one place. `both`: in the menus and on the map, where nobody is on foot or in a car
    private func game(_ spot: PadSpot, on kind: PadKind, in place: Reach) -> String {
        guard let button = button(spot, on: kind) else { return "" }
        return switch place {
        case .both: button.menu ?? button.foot
        case .foot: button.foot
        case .car: button.car
        }
    }

    func act(_ spot: PadSpot, on kind: PadKind) -> Status.Controller.Act {
        let acts = status?.actions[situation] ?? [:], swap = settings(kind)?.swap == true
        return switch spot {
        case .button, .paddle: acts[game(spot, on: kind)] ?? .init()
        case .leftStick: acts[swap ? "RightStick" : "LeftStick"] ?? .init()
        case .rightStick: acts[swap ? "LeftStick" : "RightStick"] ?? .init()
        }
    }

    func changed(_ spot: PadSpot, on kind: PadKind) -> Bool { spot.id == nil ? settings(kind)?.swap == true : button(spot, on: kind)?.changed == true }

    /// What this controller has a line for. Of two that do the same the small one has none: a click on the drawing changes it, and then it gets one.
    func spots(_ kind: PadKind) -> [PadSpot] {
        PadButton.allCases.filter { button in
            guard kind.place(button) != nil else { return false }
            return switch button {
            case .create: kind.place(.touchpad) == nil || changed(.button(.create), on: kind) || game(.button(.create), on: kind) != game(.button(.touchpad), on: kind)
            case .share: !game(.button(.share), on: kind).isEmpty
            default: true
            }
        }.map(PadSpot.button) + [.leftStick, .rightStick]
    }

    /// Everything a button can do there, in the order of the game's buttons. One that does nothing by itself can also go back to that.
    func choices(for spot: PadSpot, on kind: PadKind) -> [(game: String, act: Status.Controller.Act)] {
        let acts = status?.actions[asked?.id ?? ""] ?? [:], nothing = Status.Controller.Act("Nothing")
        return ["A", "B", "X", "Y", "LB", "RB", "LT", "RT", "LS", "RS", "Up", "Down", "Left", "Right", "View", "Menu"].compactMap { name in acts[name].flatMap { $0.first.isEmpty ? nil : (name, $0) } }
            + (button(spot, on: kind)?.factory == "" ? [("", nothing)] : [])
    }

    /// The button that does this now. It gets what the other one did.
    func owner(of game: String, on kind: PadKind, but spot: PadSpot) -> PadSpot? { owner(of: game, on: kind, but: spot, in: asked?.place == "car" ? .car : .foot) }
    private func owner(of game: String, on kind: PadKind, but spot: PadSpot, in place: Reach) -> PadSpot? {
        let small: Set<PadSpot> = [.button(.create), .button(.share)], all = PadButton.allCases.filter { kind.place($0) != nil }.map(PadSpot.button)
        return (all.filter { !small.contains($0) } + all.filter(small.contains)).first { $0 != spot && self.game($0, on: kind, in: place) == game }
    }

    /// What no button does any more. A warning: without it somebody may not get further in the game.
    func missing(_ kind: PadKind) -> [String] {
        let acts = status?.actions[situation] ?? [:]
        return settings(kind)?.missing?[here?.place ?? "foot"]?.compactMap { acts[$0]?.first } ?? []
    }

    // MARK: Changing it

    /// While the field is open, a press on the controller says which button should swap with this one.
    private func listen() {
        hub.pressed = choosing.map { spot in { [weak self] other in
            guard let self, case .pad(let kind) = shown, other != spot, !game(other, on: kind, field: true).isEmpty else { return }
            give(spot, game(other, on: kind, field: true), on: kind)
        } }
    }

    func give(_ spot: PadSpot, _ new: String, on kind: PadKind) {
        let places = reach == .both ? Self.everywhere : [reach]
        choosing = nil
        ask { [self] in swapped(spot, new, in: places, on: kind) }
    }

    /// As it was at first, everywhere, and whoever has its action gives it back
    func reset(_ spot: PadSpot, on kind: PadKind) {
        guard let factory = button(spot, on: kind)?.factory else { return }
        ask { [self] in swapped(spot, factory, in: Self.everywhere, on: kind) }
    }

    private static let everywhere = [Reach.both, .foot, .car]

    /// What to tell the core so that this button does `new` in these places. Wherever another one did that, it gets what this one did there: the two may have
    /// something else to do on foot than in a car, and nothing must be lost in either.
    private func swapped(_ spot: PadSpot, _ new: String, in places: [Reach], on kind: PadKind) -> [String] {
        var now: [PadSpot: [Reach: String]] = [:]
        for place in places {
            let old = game(spot, on: kind, in: place)
            guard old != new else { continue }
            now[spot, default: [:]][place] = new
            if !new.isEmpty, !old.isEmpty, let other = owner(of: new, on: kind, but: spot, in: place) { now[other, default: [:]][place] = old }
        }
        return now.sorted { $0.key.id ?? "" < $1.key.id ?? "" }.flatMap { spot, new in
            Self.everywhere.flatMap { ["--pad", "\(kind.rawValue).\($0.rawValue).\(spot.id ?? "")=\(new[$0] ?? game(spot, on: kind, in: $0))"] }       // the core keeps of it what is not as at first
        }
    }

    /// Anything at all, also a slider or a calibration
    func isOwn(_ kind: PadKind) -> Bool { status?.own?.contains(kind.rawValue) ?? ((settings(kind)?.changed ?? 0) > 0) }

    func resetAll(_ kind: PadKind) {
        forget(on: kind)
        (lastLight[kind], calibration, hub.moved) = (nil, nil, nil)
        hub.shine(nil, on: kind)
        ask { ["--pad-reset", kind.rawValue] }
    }
    func set(scheme: String) { ask { ["--f10", "control_scheme=\(scheme)"] } }

    /// The letters of a Nintendo controller are the other way round than those of the game. By itself the place counts.
    static let printed: [(spot: PadSpot, game: String)] = [(.button(.south), "B"), (.button(.east), "A"), (.button(.west), "Y"), (.button(.north), "X")]
    var asPrinted: Bool { Self.printed.allSatisfy { game($0.spot, on: .nintendo) == $0.game } }
    func set(asPrinted: Bool) { ask { Self.printed.flatMap { ["--pad", "nintendo.both.\($0.spot.id!)=factory"] + (asPrinted ? ["--pad", "nintendo.both.\($0.spot.id!)=\($0.game)"] : []) } } }

    /// A slider sends many values: shown at once, and the core gets the last one.
    func set(_ key: String, _ value: String, on kind: PadKind) {
        waiting["\(kind.rawValue).\(key)"] = value
        saving?.cancel()
        saving = Task {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            next { [self] in
                let sent = waiting
                guard !sent.isEmpty else { return }
                await starter.load(sent.sorted { $0.key < $1.key }.flatMap { ["--pad", "\($0.key)=\($0.value)"] })
                waiting = waiting.filter { sent[$0.key] != $0.value }
            }
        }
    }
    /// What the core does not know yet and does not have to know any more
    private func forget(_ keys: [String]? = nil, on kind: PadKind) {
        waiting = waiting.filter { entry in !(keys.map { $0.contains { entry.key == "\(kind.rawValue).\($0)" } } ?? entry.key.hasPrefix(kind.rawValue + ".")) }
    }

    /// One after the other: the core reads what is written down, changes it and writes it again. Of two at once the later one would bring back what the first one has just changed.
    private func next(_ step: @escaping @MainActor () async -> Void) {
        let before = asking
        asking = Task {
            await before?.value
            await step()
        }
    }
    /// `words`: asked for when it is their turn, so they go by what is true then
    private func ask(_ words: @escaping @MainActor () -> [String]) {
        next { [self] in
            let words = words()
            if !words.isEmpty { await starter.load(words) }
        }
    }

    // MARK: The settings of a controller, with what was set a moment ago

    private func now(_ key: String, on kind: PadKind) -> String? { waiting["\(kind.rawValue).\(key)"] }
    func number(_ key: String, _ kept: Int, on kind: PadKind) -> Int { now(key, on: kind).flatMap(Int.init) ?? kept }
    func isOn(_ key: String, _ kept: Bool?, on kind: PadKind) -> Bool { now(key, on: kind).map { ["on", "1"].contains($0) } ?? kept ?? true }
    func deadZone(_ kind: PadKind) -> Double? { now("dead.left", on: kind).map(Double.init) ?? settings(kind)?.dead.left }
    func light(_ kind: PadKind) -> String { now("light", on: kind) ?? settings(kind)?.light ?? "auto" }

    func set(light: String, on kind: PadKind) {
        if light == "off" { lastLight[kind] = self.light(kind) }
        set("light", light, on: kind)
        hub.shine(light == "off" ? (0, 0, 0) : Self.rgb(light), on: kind)          // automatic: it gets back the one it had
    }
    func lightBack(on kind: PadKind) { set(light: lastLight[kind] ?? "auto", on: kind) }

    /// "#2F6BFF"
    nonisolated static func rgb(_ text: String) -> (Double, Double, Double)? {
        guard text.count == 7, text.hasPrefix("#"), let value = UInt32(text.dropFirst(), radix: 16) else { return nil }
        return (Double(value >> 16 & 255) / 255, Double(value >> 8 & 255) / 255, Double(value & 255) / 255)
    }

    // MARK: Sticks that are worn out

    func calibrate(_ kind: PadKind) {
        let calibration = Calibration(of: kind, hub.pad(kind)?.id)
        self.calibration = calibration
        hub.moved = { [weak self] now in
            guard let self, self.calibration === calibration, calibration.heard(now) else { return }
            stopCalibrating()
            set("rest", calibration.rest.map { String(format: "%.3f", $0) }.joined(separator: ","), on: kind)
            set("reach", calibration.reach.map { String(format: "%.3f", $0) }.joined(separator: ","), on: kind)
        }
        Task {                                  // whoever has let go does not move anything any more, so time has to tell
            repeat {
                let before = hub.reading
                try? await Task.sleep(for: .seconds(1))
                if self.calibration === calibration, !hub.isBehind { calibration.rested(at: hub.reading, before: before) }
            } while self.calibration === calibration && calibration.isResting
        }
    }

    func stopCalibrating() { (calibration, hub.moved) = (nil, nil) }

    private static let ofSticks = ["rest", "reach", "dead.left", "dead.right"]
    func hasOwnSticks(_ kind: PadKind) -> Bool {
        guard let now = settings(kind) else { return false }
        return now.rest?.contains { $0 != 0 } == true || now.reach?.contains { $0 != 1 } == true || now.dead.left != nil || now.dead.right != nil
    }
    /// As if nobody had calibrated them or moved the slider. What the buttons do stays.
    func resetSticks(_ kind: PadKind) {
        forget(Self.ofSticks, on: kind)
        ask { Self.ofSticks.flatMap { ["--pad", "\(kind.rawValue).\($0)=factory"] } }
    }
}

/// First both sticks are let go, that is where they rest. Then each goes once around, that is how far it gets.
@MainActor @Observable
final class Calibration {
    static let parts = 16                   // of a whole turn
    let kind: PadKind, pad: PadHub.Pad.ID?
    private(set) var isResting = true
    private(set) var far = [[Double]](repeating: [Double](repeating: 0, count: parts), count: 2)       // left and right: how far it got in each direction
    @ObservationIgnored private(set) var rest = [Double](repeating: 0, count: 4)

    init(of kind: PadKind = .dualsense, _ pad: PadHub.Pad.ID? = nil) { (self.kind, self.pad) = (kind, pad) }

    /// No stick rests further out than that, and none that was let go is somewhere else a second later: then somebody still holds it, and it goes on waiting.
    static let most = 0.3, still = 0.05
    func rested(at now: PadReading, before: PadReading) {
        func axes(_ reading: PadReading) -> [Double] { [reading.left.x, reading.left.y, reading.right.x, reading.right.y].map { Double($0) } }
        let here = axes(now)
        if here.allSatisfy({ abs($0) <= Self.most }), zip(here, axes(before)).allSatisfy({ abs($0 - $1) <= Self.still }) { (rest, isResting) = (here, false) }
    }

    /// true: both were around
    func heard(_ now: PadReading) -> Bool {
        guard !isResting else { return false }
        for (side, at) in [now.left, now.right].enumerated() {
            let x = Double(at.x) - rest[2 * side], y = Double(at.y) - rest[2 * side + 1], way = hypot(x, y)
            guard way > 0.4 else { continue }
            let part = Int(((atan2(y, x) / (2 * .pi) + 1).truncatingRemainder(dividingBy: 1) * Double(Self.parts)).rounded(.down)) % Self.parts
            far[side][part] = max(far[side][part], way)
        }
        return far.allSatisfy { $0.allSatisfy { $0 > 0 } }
    }

    /// Where it gets least far it should still be all the way
    var reach: [Double] { far.map { min(1, max(0.5, $0.min() ?? 1)) } }
}

extension Color {
    init?(hex: String) {
        guard let (r, g, b) = Controls.rgb(hex) else { return nil }
        self.init(.sRGB, red: r, green: g, blue: b)
    }
}
