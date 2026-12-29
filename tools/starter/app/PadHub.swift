// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The controllers that are connected right now, by Apple's GameController: which ones, what the fingers do on them, and the few things that can be tried on them at once.
// It only listens while the page Controls is open and this app is in front. The game never notices anything of it: that hears its controller by itself.
import CoreHaptics
import GameController
import SwiftUI

@MainActor @Observable
final class PadHub {
    struct Pad: Identifiable, Equatable {
        let id: ObjectIdentifier, kind: PadKind
        var battery: Int?                   // percent, nil: it does not say so
        var charging = false
    }

    private(set) var pads: [Pad] = []
    private(set) var reading = PadReading()             // of the one that is shown
    private(set) var paddles: Set<Int> = []             // on its back, 1 to 4
    private(set) var newest: PadKind?                   // the one that was connected last
    private(set) var feeling: Feel?                     // what is being tried right now
    enum Feel { case triggers, vibration }

    @ObservationIgnored private var devices: [ObjectIdentifier: GCController] = [:]
    @ObservationIgnored private var watch: [NSObjectProtocol] = []
    @ObservationIgnored private var shown: PadKind?
    @ObservationIgnored private var ending: Task<Void, Never>?
    @ObservationIgnored private var engine: CHHapticEngine?
    @ObservationIgnored var pressed: ((PadSpot) -> Void)?       // for whoever waits for a button
    @ObservationIgnored var moved: ((PadReading) -> Void)?      // and for whoever looks at the sticks

    let drawn: Bool

    init() { drawn = false }
    /// For pictures (pruefen/Picture.swift) and tests: nothing is connected, and nothing listens
    init(drawn pads: [Pad], reading: PadReading = PadReading()) { (drawn, self.pads, self.reading, newest) = (true, pads, reading, pads.last?.kind) }

    func pad(_ kind: PadKind) -> Pad? { pads.last { $0.kind == kind } }

    /// Once, when the app opens. Controllers that are there already are announced as if they had just come.
    func begin() {
        guard watch.isEmpty else { return }
        for name in [Notification.Name.GCControllerDidConnect, .GCControllerDidDisconnect] {
            watch.append(NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in MainActor.assumeIsolated { self?.look() } })
        }
        look()
    }

    private func look() {
        let now = GCController.controllers().filter { $0.extendedGamepad != nil }, before = Set(devices.keys)
        devices = Dictionary(now.map { (ObjectIdentifier($0), $0) }) { $1 }
        pads = now.map { Pad(id: ObjectIdentifier($0), kind: Self.kind(of: $0), battery: $0.battery.map { Int(($0.batteryLevel * 100).rounded()) }, charging: $0.battery?.batteryState == .charging) }
        newest = pads.last { !before.contains($0.id) }?.kind ?? newest.flatMap { pad($0)?.kind } ?? pads.last?.kind
        listen(to: shown)
    }

    /// The same questions in the same order as in dualsense.m (ds_kind_of): the game goes by the settings for what that says.
    static func kind(of controller: GCController) -> PadKind {
        switch controller.extendedGamepad {
        case is GCDualSenseGamepad: .dualsense
        case is GCDualShockGamepad: .dualshock4
        case is GCXboxGamepad: .xbox
        default: kind(controller.productCategory)
        }
    }

    static func kind(_ category: String) -> PadKind {
        let category = category.lowercased()
        for (word, kind) in [("dualsense", PadKind.dualsense), ("dualshock", .dualshock4), ("xbox", .xbox)] where category.hasPrefix(word) { return kind }
        return ["nintendo", "switch", "joy-con", "joycon"].contains { category.contains($0) } ? .nintendo : .other
    }

    // MARK: What the fingers do

    /// Hears only the one that is on the page. nil: none, the page is closed.
    func listen(to kind: PadKind?) {
        shown = kind
        guard !drawn else { return }
        for device in devices.values { device.extendedGamepad?.valueChangedHandler = nil }
        (reading, paddles) = (PadReading(), [])
        guard let kind, let pad = pad(kind), let gamepad = devices[pad.id]?.extendedGamepad else { return }
        gamepad.valueChangedHandler = { [weak self] gamepad, _ in
            MainActor.assumeIsolated { self?.heard(Self.read(gamepad), paddles: Self.paddles(gamepad)) }
        }
        reading = Self.read(gamepad)
    }

    func heard(_ now: PadReading, paddles: Set<Int> = []) {
        let new = now.pressed.subtracting(reading.pressed), behind = paddles.subtracting(self.paddles)
        (reading, self.paddles) = (now, paddles)
        moved?(now)
        if let button = PadButton.allCases.first(where: new.contains) { pressed?(.button(button)) } else if let paddle = behind.min() { pressed?(.paddle(paddle)) }
    }

    func hasPaddles(_ kind: PadKind) -> Bool { pad(kind).map { devices[$0.id]?.extendedGamepad?.buttons[GCInputXboxPaddleOne] != nil } ?? false }

    private static func paddles(_ g: GCExtendedGamepad) -> Set<Int> {
        Set([GCInputXboxPaddleOne, GCInputXboxPaddleTwo, GCInputXboxPaddleThree, GCInputXboxPaddleFour].enumerated().filter { g.buttons[$0.element]?.isPressed == true }.map { $0.offset + 1 })
    }

    private static func read(_ g: GCExtendedGamepad) -> PadReading {
        var now = PadReading()
        let sony = (g as? GCDualSenseGamepad)?.touchpadButton ?? (g as? GCDualShockGamepad)?.touchpadButton
        let buttons: [(PadButton, GCControllerButtonInput?)] = [
            (.south, g.buttonA), (.east, g.buttonB), (.west, g.buttonX), (.north, g.buttonY), (.l1, g.leftShoulder), (.r1, g.rightShoulder), (.l3, g.leftThumbstickButton),
            (.r3, g.rightThumbstickButton), (.up, g.dpad.up), (.down, g.dpad.down), (.left, g.dpad.left), (.right, g.dpad.right), (.create, g.buttonOptions), (.options, g.buttonMenu),
            (.touchpad, sony), (.share, g.buttons[GCInputButtonShare])]
        now.pressed = Set(buttons.filter { $0.1?.isPressed == true }.map(\.0))
        (now.l2, now.r2) = (Double(g.leftTrigger.value), Double(g.rightTrigger.value))
        if now.l2 > 0.5 { now.pressed.insert(.l2) }
        if now.r2 > 0.5 { now.pressed.insert(.r2) }
        now.left = CGPoint(x: Double(g.leftThumbstick.xAxis.value), y: Double(g.leftThumbstick.yAxis.value))
        now.right = CGPoint(x: Double(g.rightThumbstick.xAxis.value), y: Double(g.rightThumbstick.yAxis.value))
        return now
    }

    // MARK: To try

    /// The same as in the game: a point to push past on the right one, as when shooting, and a brake that pushes back on the left one. It goes by itself.
    func feel(triggers strength: Int, on kind: PadKind) {
        guard let pad = pad(kind), let gamepad = devices[pad.id]?.extendedGamepad as? GCDualSenseGamepad else { return }
        let force = Float(min(100, max(0, strength))) / 100
        gamepad.rightTrigger.setModeWeaponWithStartPosition(0.45, endPosition: 0.7, resistiveStrength: force)
        gamepad.leftTrigger.setModeFeedbackWithStartPosition(0.6, resistiveStrength: force)
        feels(.triggers) {
            gamepad.rightTrigger.setModeOff()
            gamepad.leftTrigger.setModeOff()
        }
    }

    func feel(vibration strength: Int, on kind: PadKind) {
        guard let pad = pad(kind), let engine = devices[pad.id]?.haptics?.createEngine(withLocality: .default) else { return }
        let force = CHHapticEventParameter(parameterID: .hapticIntensity, value: Float(min(100, max(0, strength))) / 100)
        guard (try? engine.start()) != nil, let pattern = try? CHHapticPattern(events: [CHHapticEvent(eventType: .hapticContinuous, parameters: [force], relativeTime: 0, duration: 0.6)], parameters: []),
              (try? engine.makePlayer(with: pattern).start(atTime: CHHapticTimeImmediate)) != nil else { return }
        self.engine = engine                // without anybody who keeps it, it ends at once
        feels(.vibration, for: .seconds(1)) { engine.stop() }
    }

    private func feels(_ what: Feel, for time: Duration = .seconds(4), then end: @escaping @MainActor () -> Void) {
        ending?.cancel()
        feeling = what
        ending = Task {
            try? await Task.sleep(for: time)
            end()                           // also when something else is tried meanwhile: nothing ever stays on
            if !Task.isCancelled { feeling = nil }
        }
    }

    /// nil: as macOS has it
    func shine(_ rgb: (Double, Double, Double)?, on kind: PadKind) {
        guard let rgb, let pad = pad(kind) else { return }
        devices[pad.id]?.light?.color = GCColor(red: Float(rgb.0), green: Float(rgb.1), blue: Float(rgb.2))
    }
}
