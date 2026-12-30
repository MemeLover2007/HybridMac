// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The keyboard and the mouse of the page Controls, flat and with a clear outline like the controllers in Pads.swift. Where the keys lie comes from
// KeyPlan (Keyboard.swift), what stands on them and what they do from whoever shows it.
import SwiftUI

/// What a key or a button of the mouse does. The short words of the core are made shorter here where a key has no room for them.
struct KeyCap: Equatable, Sendable {
    enum State: Sendable { case free, used, chosen, changed }
    var foot = "", car = ""                 // the same twice is written once
    var state = State.free
}

/// A keyboard with a mouse beside it, as wide as the room it gets. All names are those of the core: "W", "ArrowUp", "MouseLeft", "WheelUp".
struct KeyboardSketch: View {
    @Environment(\.isTold) private var told
    let plan: KeyPlan
    var letters: [String: String] = [:]     // what stands on a key that has a letter or a sign, by its name: "Z" is "Y" on a German keyboard
    var caps: [String: KeyCap] = [:]
    var pressed: Set<String> = []           // held down right now
    var tight = false                       // below a message, with a line under it
    var choose: ((String) -> Void)?         // without it nothing can be clicked

    var body: some View {
        let m = Look.Board.self, low = plan.rows > 5, gap = m.gap, high = tight ? m.keyTight : told ? m.keyTold : m.key, first = low ? m.low : high
        let whole = first + CGFloat(plan.rows - 1) * (high + gap)
        HStack(alignment: .top, spacing: m.beside) {
            GeometryReader { room in
                let one = (room.size.width + gap) / KeyPlan.width
                ForEach(plan.keys) { key in
                    let row = CGFloat(key.y), small = low && key.y == 0
                    KeyFace(id: key.id, sign: KeySign(key.id, letters), cap: caps[key.id] ?? KeyCap(), down: pressed.contains(key.id), small: small, side: one < 52.pt ? m.sideLow : m.side,
                            notch: key.notch * one, choose: choose)
                        .frame(width: key.width * one - gap, height: small ? first : key.height * (high + gap) - gap)
                        .offset(x: key.x * one, y: row == 0 ? 0 : first + gap + (row - 1) * (high + gap))
                }
            }
            MouseSketch(caps: caps, pressed: pressed, choose: choose).frame(width: m.mouse)
        }
        .frame(height: whole)
    }
}

// MARK: A key

/// What stands on a key: a letter, a word, or a symbol for those that have one
private struct KeySign {
    var word = "", symbol: String?
    let spoken: String

    init(_ id: String, _ letters: [String: String]) {
        let symbols = ["LeftShift": ("shift", "Shift"), "RightShift": ("shift", "Shift"), "CapsLock": ("capslock", "Caps Lock"), "LeftControl": ("control", "Control"), "RightControl": ("control", "Control"),
                       "Option": ("option", "Option"), "RightOption": ("option", "Option"), "LeftAlt": ("command", "Command"), "RightAlt": ("command", "Command"), "Backspace": ("delete.left", "Delete"),
                       "Enter": ("return", "Return"), "Tab": ("arrow.right.to.line", "Tab"), "ArrowUp": ("arrow.up", "Arrow up"), "ArrowDown": ("arrow.down", "Arrow down"),
                       "ArrowLeft": ("arrow.left", "Arrow left"), "ArrowRight": ("arrow.right", "Arrow right"), "WheelUp": ("arrow.up", "Wheel up"), "WheelDown": ("arrow.down", "Wheel down"),
                       "MouseMiddle": ("circle.circle", "Wheel, clicked")]
        let words = ["Escape": "Esc", "Space": "Space", "TouchID": "", "Minus": "-", "Equal": "=", "BracketLeft": "[", "BracketRight": "]", "Backslash": "\\", "Semicolon": ";", "Quote": "'", "Backquote": "`",
                     "Comma": ",", "Period": ".", "Slash": "/", "IntlBackslash": "<", "Mouse4": "4", "Mouse5": "5"]
        if let sign = symbols[id] {
            (symbol, spoken) = (sign.0, sign.1)
        } else {
            word = letters[id] ?? words[id] ?? id
            spoken = id.hasPrefix("Mouse") ? "Mouse button \(word)" : id == "Escape" ? "Escape" : word
        }
    }
}

extension KeyCap {
    /// What it does in words that fit on a key: an arrow instead of left and right, of two things the first one, and so on. The space before an arrow does not break the line.
    static func tight(_ words: String) -> String {
        let own = ["Walk forward": "Walk\u{a0}↑", "Walk back": "Walk\u{a0}↓", "Walk slowly": "Slow", "Steer gently": "Slow", "Look behind": "Behind", "Weapon wheel": "Weapons", "Driving keys": "Driving",
                   "Put weapon away": "Weapon away", "Set off explosives": "Blow up", "Open the phone": "Phone", "Other character": "Switch", "Swim faster": "Faster"]
        let first = String(words.prefix { $0 != "," })
        return own[first] ?? [("Camera", "Cam"), (" left", "\u{a0}←"), (" right", "\u{a0}→"), (" up", "\u{a0}↑"), (" down", "\u{a0}↓")].reduce(first) { $0.replacing($1.0, with: $1.1) }
    }
    fileprivate var face: Paint {
        switch state {
        case .free: .hover
        case .used: .popover
        case .chosen: .chosen
        case .changed: .capChanged
        }
    }
    fileprivate var line: Paint {
        switch state {
        case .free: .line
        case .used: .capLine
        case .chosen: .on
        case .changed: .dot
        }
    }
    fileprivate func spoken(_ name: String) -> String {
        let does = foot == car ? foot : [foot.isEmpty ? "" : "\(foot) on foot", car.isEmpty ? "" : "\(car) in a car"].filter { !$0.isEmpty }.joined(separator: ", ")
        return "\(name): \(does.isEmpty ? "free" : does)" + (state == .changed ? ", changed" : "")
    }
}

/// What it does, in one or two words: below each other on a key, side by side in a line of the mouse
private struct Does: View {
    let cap: KeyCap, lit: Bool
    var align = HorizontalAlignment.leading, beside = false, low = false            // `low`: there is room for one line only

    var body: some View {
        let foot = KeyCap.tight(cap.foot), car = KeyCap.tight(cap.car)
        let row = beside ? AnyLayout(HStackLayout(spacing: Look.Board.side)) : AnyLayout(VStackLayout(alignment: align, spacing: 0))
        row {
            if !foot.isEmpty { Text(foot).foregroundStyle(lit ? .padLine : foot == car ? .text : .onFoot).lineLimit(foot == car && !low && !beside && foot.contains(" ") ? 2 : 1) }
            if !car.isEmpty, car != foot { Text(car).foregroundStyle(lit ? .padLine : .inCar).lineLimit(1) }
        }
        .lettering(.does).multilineTextAlignment(align == .leading ? .leading : .center).minimumScaleFactor(0.7)
    }
}

/// It can be clicked if somebody wants to know. Otherwise it is a picture.
private struct Clicked<Label: View>: View {
    let id, spoken: String, choose: ((String) -> Void)?
    @ViewBuilder let label: Label

    var body: some View {
        if let choose {
            Button { choose(id) } label: { label.contentShape(.rect) }.buttonStyle(.plain).accessibilityLabel(spoken)
        } else {
            label.accessibilityElement().accessibilityLabel(spoken)
        }
    }
}

private struct KeyFace: View {
    let id: String, sign: KeySign, cap: KeyCap, down, small: Bool, side, notch: CGFloat
    let choose: ((String) -> Void)?

    var body: some View {
        let m = Look.Board.self, depth = m.depth, thick = cap.state == .chosen || cap.state == .changed ? Look.focusLine : Look.line
        let shape = KeyShape(radius: m.radius, notch: notch, inset: thick / 2), lines = small && KeyCap.tight(cap.foot) != KeyCap.tight(cap.car) ? AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: m.next)) : AnyLayout(VStackLayout(alignment: .leading, spacing: 0))
        Clicked(id: id, spoken: cap.spoken(sign.spoken), choose: choose) {
            lines {
                Group {
                    if let symbol = sign.symbol { Image(systemName: symbol).lettering(m.sign).frame(height: 15.pt) } else { Text(sign.word).lettering(.cap).fixedSize() }
                }
                .foregroundStyle(down ? .padLine : cap.state == .free ? .field : .textSoft)
                Does(cap: cap, lit: down, low: small)
            }
            .padding(.leading, side).padding(.trailing, side / 2).padding(.top, small ? m.top / 2 : m.top)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background {
                ZStack {
                    shape.fill(cap.line).offset(y: down ? 0 : depth)
                    shape.stroke(cap.line, lineWidth: thick).offset(y: down ? 0 : depth)
                    shape.fill(down ? .padLit : cap.face)
                    shape.stroke(cap.line, lineWidth: thick)
                }
                .padding(.bottom, depth)
            }
            .offset(y: down ? depth : 0)
        }
    }
}

/// A key with round corners. The Return key of Europe is narrower in its lower half.
private struct KeyShape: Shape {
    let radius, notch, inset: CGFloat

    func path(in rect: CGRect) -> Path {
        let r = radius - inset, box = rect.insetBy(dx: inset, dy: inset)
        guard notch > 0 else { return Path(roundedRect: box, cornerRadius: r, style: .circular) }
        let step = box.minY + box.height / 2 - radius / 2, left = box.minX + notch
        return Path { path in
            path.move(to: CGPoint(x: box.midX, y: box.minY))
            for (corner, next) in [(CGPoint(x: box.maxX, y: box.minY), CGPoint(x: box.maxX, y: box.midY)), (CGPoint(x: box.maxX, y: box.maxY), CGPoint(x: box.midX, y: box.maxY)),
                                   (CGPoint(x: left, y: box.maxY), CGPoint(x: left, y: step + r)), (CGPoint(x: left, y: step), CGPoint(x: box.minX + notch / 2, y: step)),
                                   (CGPoint(x: box.minX, y: step), CGPoint(x: box.minX, y: box.midY / 2)), (CGPoint(x: box.minX, y: box.minY), CGPoint(x: box.midX, y: box.minY))] {
                path.addArc(tangent1End: corner, tangent2End: next, radius: min(r, corner.x == left && corner.y == step || corner.x == box.minX && corner.y == step ? notch / 2 : r))
            }
            path.closeSubpath()
        }
    }
}

// MARK: The mouse

private struct MouseSketch: View {
    let caps: [String: KeyCap], pressed: Set<String>
    let choose: ((String) -> Void)?

    var body: some View {
        let m = Look.Board.self, thick = Look.focusLine, wheel = m.wheel, sideButton = CGSize(width: 9, height: 34).pt
        GeometryReader { room in
            let shape = MouseShape(inset: thick / 2), width = room.size.width, top = (room.size.height * 0.36).rounded()
            let high = (room.size.height - top - m.above - m.back) / 5 - m.next                     // five lines, and below them it gets round
            ZStack(alignment: .top) {
                ForEach([("Mouse5", 0.0), ("Mouse4", 1.0)], id: \.0) { id, i in                    // the two at its side stick out a little
                    let cap = caps[id] ?? KeyCap()
                    Look.corner(4.pt).fill(pressed.contains(id) ? .padLit : cap.state == .free ? .track : cap.face).stroke(.capLine, lineWidth: Look.chosenLine)
                        .frame(width: sideButton.width, height: sideButton.height).position(x: 1.pt, y: top + 14.pt + sideButton.height / 2 + i * (sideButton.height + 3.pt))
                }
                shape.fill(.popover)
                ForEach([("MouseLeft", false), ("MouseRight", true)], id: \.0) { id, right in
                    let cap = caps[id] ?? KeyCap(), down = pressed.contains(id), half = Path(CGRect(x: right ? width / 2 : 0, y: 0, width: width / 2, height: top))
                    Clicked(id: id, spoken: cap.spoken(right ? "Right mouse button" : "Left mouse button"), choose: choose) {
                        Color.clear.overlay { Does(cap: cap, lit: down, align: .center).padding(.horizontal, m.side).padding(right ? .leading : .trailing, wheel.width / 2).offset(y: 4.pt) }
                    }
                    .frame(width: width / 2, height: top)
                    .background { shape.path(in: CGRect(origin: .zero, size: room.size)).intersection(half).offsetBy(dx: right ? -width / 2 : 0, dy: 0).fill(down ? .padLit : cap.state == .used ? .popover : cap.face) }
                    .position(x: width * (right ? 0.75 : 0.25), y: top / 2)
                }
                Path { path in
                    path.addLines([CGPoint(x: width / 2, y: thick), CGPoint(x: width / 2, y: top)])
                    path.addLines([CGPoint(x: thick, y: top), CGPoint(x: width - thick, y: top)])
                }
                .stroke(.capLine, lineWidth: Look.chosenLine)
                shape.stroke(.capLine, lineWidth: thick)
                let turned = pressed.contains("MouseMiddle") || pressed.contains("WheelUp") || pressed.contains("WheelDown")
                Look.pill.fill(turned ? .padLit : .padDarkHigh).stroke(.capLine, lineWidth: Look.chosenLine).frame(width: wheel.width, height: wheel.height).padding(.top, (top - wheel.height) / 2)
                    .overlay(alignment: .top) {
                        VStack(spacing: 5.pt) { ForEach(0..<4, id: \.self) { _ in Look.pill.fill(turned ? .padLine : .padText).opacity(0.7).frame(width: wheel.width * 0.45, height: 2.pt) } }.padding(.top, (top - wheel.height) / 2 + 12.pt)
                    }
                VStack(spacing: m.next) {
                    ForEach(["WheelUp", "WheelDown", "MouseMiddle", "Mouse4", "Mouse5"], id: \.self) { id in
                        MouseRow(id: id, sign: KeySign(id, [:]), cap: caps[id] ?? KeyCap(), down: pressed.contains(id), choose: choose).frame(height: high)
                    }
                }
                .padding(.horizontal, m.rowSide).padding(.top, top + m.above)
            }
        }
    }
}

/// What the wheel and the buttons at the side do
private struct MouseRow: View {
    let id: String, sign: KeySign, cap: KeyCap, down: Bool
    let choose: ((String) -> Void)?

    var body: some View {
        let m = Look.Board.self, shape = Look.corner(m.radius - 1.pt), marked = cap.state == .chosen || cap.state == .changed
        Clicked(id: id, spoken: cap.spoken(sign.spoken), choose: choose) {
            HStack(spacing: m.side) {
                Group {
                    if let symbol = sign.symbol { Image(systemName: symbol).lettering(m.sign) } else { Text(sign.word).lettering(.cap) }
                }
                .foregroundStyle(down ? .padLine : cap.state == .free ? .field : .textSoft).frame(width: 15.pt)
                Does(cap: cap, lit: down, beside: true)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, m.side).frame(maxHeight: .infinity)
            .background { shape.fill(down ? .padLit : cap.face).stroke(cap.state == .used ? .ring : cap.line, lineWidth: marked ? Look.focusLine : Look.line) }
        }
    }
}

/// Seen from above: round at the front, rounder at the back
private struct MouseShape: Shape {
    let inset: CGFloat

    func path(in rect: CGRect) -> Path {
        let box = rect.insetBy(dx: inset, dy: inset), front = box.width * 0.42, back = box.width * 0.5
        return Path(roundedRect: box, cornerRadii: RectangleCornerRadii(topLeading: front, bottomLeading: back, bottomTrailing: back, topTrailing: front), style: .continuous)
    }
}
