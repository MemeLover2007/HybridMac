// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The keyboard and the mouse on the page Controls: what every key does where somebody is in the game, and a field to give it something else to do.
// What the keys do comes from the core (kern/tasten.py). How they are drawn is in KeyboardSketch.swift.
import SwiftUI

extension Controls {
    typealias Action = Status.Keys.Change.Row

    /// Every action that has a key where somebody is: those of the place, and those that are the same everywhere
    var actions: [Action] { starter.keyChange?.groups.filter { $0.id == "both" || $0.id == (here?.place ?? "foot") }.flatMap(\.rows).filter { words($0) != nil } ?? [] }

    /// What it does there. On foot and in a car as the list of the keys has it, elsewhere as the button of the game that it presses. nil: nothing at all
    func words(_ action: Action) -> (long: String, short: String)? {
        guard !["foot", "car"].contains(situation), let acts = status?.actions[situation], let button = action.button, !button.isEmpty, !button.hasSuffix("Stick"),
              !["both.confirm", "both.cancel"].contains(action.id) else { return (action.text, action.short) }
        return acts[button].flatMap { $0.first.isEmpty ? nil : ($0.first, $0.first) }
    }

    /// The keys that a MacBook does not have, as far as they do something: they have a line of their own
    func others(_ plan: KeyPlan) -> [Action.ID: [Status.Keys.Change.Key]] {
        let drawn = Set(plan.keys.map(\.id)).union(KeyboardSketch.mouse)
        return Dictionary(uniqueKeysWithValues: actions.map { ($0.id, $0.keys.filter { !drawn.contains($0.id) }) }).filter { !$0.value.isEmpty }
    }

    var caps: [String: KeyCap] {
        var caps: [String: KeyCap] = [:]
        for action in actions {
            guard let words = words(action) else { continue }
            for key in action.keys { caps[key.id] = KeyCap(foot: words.short, car: words.short, state: action.changed ? .changed : .used) }
        }
        if let key { caps[key, default: KeyCap()].state = .chosen }
        return caps
    }
}

extension KeyboardSketch {
    static let mouse: Set<String> = ["MouseLeft", "MouseRight", "MouseMiddle", "Mouse4", "Mouse5", "WheelUp", "WheelDown"]
    /// These stay with macOS.
    static let silent: Set<String> = ["Option", "RightOption", "TouchID"]

    /// Of a key that does nothing, so the core has not said its name. The others are called like their sign: "4", "F7"
    static func name(_ key: String) -> String {
        ["Minus": "-", "Equal": "=", "BracketLeft": "[", "BracketRight": "]", "Backslash": "\\", "Semicolon": ";", "Quote": "'", "Comma": ",", "Period": ".", "Slash": "/", "Backquote": "`", "IntlBackslash": "<",
         "CapsLock": "Caps Lock", "LeftAlt": "⌘", "RightAlt": "right ⌘", "LeftShift": "Shift", "RightShift": "right Shift", "LeftControl": "Control", "ArrowUp": "↑", "ArrowDown": "↓", "ArrowLeft": "←", "ArrowRight": "→",
         "RightOption": "Option", "TouchID": "Touch ID", "MouseLeft": "Left click", "MouseRight": "Right click", "MouseMiddle": "Wheel click", "Mouse4": "Mouse 4", "Mouse5": "Mouse 5",
         "WheelUp": "Wheel up", "WheelDown": "Wheel down"][key] ?? key
    }
}

struct KeysBoard: View {
    @Environment(Starter.self) private var starter
    @Environment(\.isTold) private var isTold
    @Held private var pressed = KeyWatcher()
    let controls: Controls
    let width: CGFloat

    var body: some View {
        let plan = KeyPlan(iso: Keyboard.isISO), change = starter.keyChange, others = controls.others(plan), free = change?.blocked == "" && !controls.keys.working
        VStack(alignment: .leading, spacing: Look.Controls.gaps) {
            KeyboardSketch(plan: plan, letters: Letters.signs, caps: controls.caps, pressed: pressed.down, tight: isTold && telling, choose: free ? { controls.key = $0 } : nil)
                .overlay(alignment: .topLeading) { ForEach([controls.key].compactMap(\.self), id: \.self) { field($0, at: box($0, in: plan)) } }
            if !others.isEmpty {
                Flow(gap: Look.Controls.gap, lines: Look.Controls.between) {
                    Text("Not on this drawing").lettering(.small).foregroundStyle(.textSoft).frame(height: Look.Keys.height)
                    ForEach(controls.actions.filter { others[$0.id] != nil }) { action in
                        ForEach(others[action.id] ?? [], id: \.id) { key in
                            Button { controls.key = key.id } label: {
                                HStack(spacing: Look.Controls.tagGap) {
                                    Key(name: key.name)
                                    Text(controls.words(action)?.long ?? "").lettering(.key)
                                }
                            }
                            .buttonStyle(.textLink(underlined: false)).disabled(!free).accessibilityLabel("\(key.spoken): \(action.text)")
                        }
                    }
                }
            }
            if telling { told.frame(maxWidth: .infinity) }
        }
        .frame(width: width)
        .onAppear { if !controls.hub.drawn { pressed.begin() } }.onDisappear { pressed.end() }
    }

    /// Below a message the line under the keyboard is only there when it has something to say that nobody knows yet
    private var telling: Bool { !isTold || controls.keys.said != .nothing || starter.keyChange?.blocked != "" }

    /// What an action has just lost, or what went wrong. Otherwise why nothing can be changed here, or when a change counts
    private var told: some View {
        let change = starter.keyChange
        return switch controls.keys.said {
        case .lost(let text), .trouble(let text), .refused(let text), .choosing(let text): Text(verbatim: text).lines(.strong).foregroundStyle(.text)
        case .nothing: Text(verbatim: change.map { $0.blocked.isEmpty ? "Click a key to give it something else to do. \($0.note)" : $0.blocked } ?? "").lines(.small).foregroundStyle(.textSoft)
        }
    }

    /// Where a key lies on the drawing. The buttons of the mouse share one place, the mouse
    private func box(_ key: String, in plan: KeyPlan) -> CGRect {
        let m = Look.Board.self, high = !isTold ? m.key : telling ? m.keyTight : m.keyTold, first = plan.rows > 5 ? m.low : high, wide = width - m.mouse - m.beside, one = (wide + m.gap) / KeyPlan.width
        guard let at = plan.keys.first(where: { $0.id == key }) else { return KeyboardSketch.mouse.contains(key) ? CGRect(x: width - m.mouse, y: 0, width: m.mouse, height: first) : CGRect(x: width / 2, y: 0, width: 1, height: 1) }
        return CGRect(x: at.x * one, y: at.y == 0 ? 0 : first + m.gap + (at.y - 1) * (high + m.gap), width: at.width * one - m.gap, height: at.y == 0 ? first : at.height * (high + m.gap) - m.gap)
    }

    private func field(_ key: String, at box: CGRect) -> some View {
        Color.clear.frame(width: box.width, height: box.height).allowsHitTesting(false)
            .popover(isPresented: Binding { controls.key == key } set: { if !$0, controls.key == key { controls.key = nil } }, arrowEdge: .bottom) {
                KeyField(key: key, controls: controls).environment(starter).look(on: .popover)
            }
            .position(x: box.midX, y: box.midY)
    }
}

/// "What should W do?"
struct KeyField: View {
    @Environment(Starter.self) private var starter
    let key: String
    let controls: Controls

    var body: some View {
        let m = Look.Controls.self, all = controls.actions, now = all.first { $0.keys.contains { $0.id == key } }, place = controls.here?.title ?? "On foot", stays = KeyboardSketch.silent.contains(key) ? "This key never reaches the game." : starter.keyChange?.refused[key]
        let known = now?.keys.first { $0.id == key }, name = known?.name ?? Letters.signs[key] ?? KeyboardSketch.name(key), third = (all.count + 2) / 3
        VStack(alignment: .leading, spacing: m.fieldGap) {
            HStack(spacing: Look.Card.gap) {
                Text("What should").lettering(.heading)
                Key(name: name)
                Text("do?").lettering(.heading)
                Spacer(minLength: 0)
                Text(place).lettering(.small).foregroundStyle(.textSoft)
            }
            .accessibilityElement(children: .ignore).accessibilityLabel("What should \(known?.spoken ?? name) do? \(place)").accessibilityAddTraits(.isHeader)
            if let stays { Caption(stays) } else {
                HStack(alignment: .top, spacing: m.fieldGap) {
                    ForEach(0..<3, id: \.self) { column in
                        VStack(spacing: m.between) { ForEach(all.dropFirst(column * third).prefix(third)) { choice($0, isNow: $0.id == now?.id) } }.frame(maxWidth: .infinity)
                    }
                }
                HStack(spacing: Look.Card.gap) {
                    Caption("The two swap: what it did before gets the other key.")
                    Spacer(minLength: 0)
                    Button("Nothing") { done { controls.keys.take(key, from: now?.id ?? "") } }.disabled(now == nil || known?.stays == true)
                }
            }
        }
        .padding(Look.Popover.inside).frame(width: m.keyField)
    }

    private func choice(_ action: Controls.Action, isNow: Bool) -> some View {
        let m = Look.Controls.self, words = controls.words(action)?.long ?? action.text
        return Button { done { controls.keys.give(key, to: action.id) } } label: {
            HStack(spacing: m.gap) {
                Text(words).lettering(m.words).lineLimit(1).minimumScaleFactor(0.75).frame(maxWidth: .infinity, alignment: .leading)
                if isNow { Image(systemName: "checkmark").lettering(Look.Pill.sign) } else {
                    Text(action.keys.map(\.name).first ?? "").lettering(m.small).foregroundStyle(.textSoft).lineLimit(1)
                }
            }
            .padding(.horizontal, m.side).frame(height: m.keyChoice)
        }
        .buttonStyle(Single(style: PadFace(pressed: isNow, changed: false))).disabled(isNow)
        .accessibilityLabel(words).accessibilityValue(isNow ? "it does this now" : action.keys.map(\.spoken).joined(separator: ", ")).accessibilityAddTraits(isNow ? .isSelected : [])
    }

    private func done(_ change: () -> Void) {
        controls.key = nil
        change()
    }
}

// MARK: The cards below

struct KeysCard: View {
    @Environment(Starter.self) private var starter
    let controls: Controls

    var body: some View {
        let change = starter.keyChange, own = change?.own ?? 0
        Card(title: "Keys") {} content: {
            Caption(own == 0 ? "All keys are as they were at first." : own == 1 ? "One action has other keys than at first." : "\(own) actions have other keys than at first.")
            Flow {
                Button("All keys…") { starter.changeKeys() }.disabled(change?.blocked != "")
                Button("Undo") { controls.keys.undo() }.disabled(controls.keys.earlier.isEmpty)
            }
            Caption("An action can have up to \(change?.most ?? 3) keys. Add them under “All keys…”.")
        }
    }
}

/// How the mouse moves the camera. A version of the game's program that does not know one of the sliders yet has no line for it.
struct MouseCard: View {
    @Environment(Starter.self) private var starter
    let options: [Status.Option]
    private var isPlaying: Bool { if case .playing = starter.work { true } else { false } }

    var body: some View {
        Card(title: "Mouse") { Explained(options: options) } content: {
            Grid(alignment: .leading, horizontalSpacing: Look.Card.beside, verticalSpacing: Look.Card.part) {
                ForEach(options) { option in
                    GridRow {
                        Text(option.title).lettering(.label).fixedSize()
                        Percent(option: option, longest: .infinity)
                    }
                    .disabled(!option.applies)
                }
            }
            Caption(!options.contains(where: \.applies) ? "The mouse is off beside your controller. Its switch is under “Play with”." : isPlaying ? "Counts from the next start on. In the game that is running, the F10 menu changes the look speed." : "1× is as it was at first. The look speed is in the game's F10 menu too.")
        }
    }
}
