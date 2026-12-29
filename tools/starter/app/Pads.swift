// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The controllers of the page Controls, and the signs of their buttons. A controller is a list of flat shapes with a clear outline (PadArt.swift).
// Here is what is done with it: which colours it has, and how it shows what the fingers do. There is no logo on any of them.
import SwiftUI

// MARK: What there is

enum PadKind: String, CaseIterable, Sendable { case dualsense, dualshock4, xbox, nintendo, other }

/// The buttons by their place: `south` is the lower one of the four on the right, `create` the small one left of the middle, `options` the one right of it.
enum PadButton: String, CaseIterable, Sendable { case south, east, west, north, l1, r1, l2, r2, l3, r3, up, down, left, right, create, options, touchpad, share }

/// What somebody does with the controller right now. The sticks go from -1 to 1, up and right are more than 0, as in Apple's GameController.
struct PadReading: Equatable, Sendable {
    var pressed: Set<PadButton> = []
    var l2 = 0.0, r2 = 0.0
    var left = CGPoint.zero, right = CGPoint.zero
    var light: Color?                       // of the light bar. nil: as the controller has it by itself
}

// MARK: The drawing

/// A controller from the front, 3 to 2. It fills the room it gets. `chosen`: the button that is being changed right now.
/// Nothing in it moves by itself: it shows what the fingers do, at once.
struct PadSketch: View {
    let kind: PadKind
    var reading = PadReading()
    var chosen: PadButton?

    var body: some View {
        Canvas { context, size in
            context.scaleBy(x: size.width / PadArt.size.width, y: size.height / PadArt.size.height)
            let art = PadArt[kind]
            if context.environment.colorScheme == .dark {                                       // a light rim around it all: the dark outline alone would be lost on a dark card
                for part in art.parts where part.fill != nil && part.line != nil { context.stroke(part.path, with: .style(Paint.padRim), style: Self.line(part.width + 5)) }
            }
            for part in art.parts { draw(part, in: context) }
            if let chosen, let face = art.face(chosen) {                                        // last, so that nothing lies on it
                let outline = (face.open ?? face.path).offsetBy(dx: lean(face).width, dy: lean(face).height)
                for (paint, width) in face.open == nil ? [(Paint.padLine, CGFloat(10)), (.dot, 6)] : [(.padLine, 8.5), (.dot, 5)] { context.stroke(outline, with: .style(paint), style: Self.line(width)) }
                for part in art.parts where part.button == chosen && part.word != nil && part.isOnFace { draw(part, in: context) }      // but its letters: some bumpers are narrow
            }
        }
        .aspectRatio(PadArt.size.width / PadArt.size.height, contentMode: .fit)
        .accessibilityElement().accessibilityLabel(kind.name).accessibilityAddTraits(.isImage)
    }

    private static func line(_ width: CGFloat) -> StrokeStyle { StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round) }

    private func draw(_ part: PadPart, in context: GraphicsContext) {
        let lean = lean(part), path = part.path.offsetBy(dx: lean.width, dy: lean.height), pull = part.button.map(pull) ?? 0
        if part.isFace {
            if let fill = part.fill { context.fill(path, with: .style(fill.paint)) }
            light(path, of: part, pull, .padLit, in: context)
            if let line = part.line { context.stroke(path, with: .style(line.paint), style: Self.line(part.width)) }
        } else if let word = part.word {
            func write(_ tone: PadTone, in context: GraphicsContext) {
                context.draw(Text(word.text).font(.system(size: word.size, weight: .heavy, design: .rounded)).foregroundStyle(tone.paint), at: word.at)
            }
            guard part.isOnFace, pull > 0 else { return write(word.tone, in: context) }
            let level = part.level(pull), wide = PadArt.size.width, high = PadArt.size.height       // dark where it is lit, even if that is only half of a letter
            for (tone, room) in [(word.tone, CGRect(x: 0, y: level - 2 * high, width: wide, height: 2 * high)), (.line, CGRect(x: 0, y: level, width: wide, height: 2 * high))] {
                var part = context
                part.clip(to: Path(room))
                write(tone, in: part)
            }
        } else if part.isLower, let fill = part.fill {
            context.fill(path, with: .style(fill.paint))
            light(path, of: part, pull, .padLitLow, in: context)
        } else {
            let pressed = part.isOnFace && pull >= 1                                            // the sign on a button that is lit is dark, and it has no shade
            if let fill = part.fill, !(pressed && fill == .keyshade) {
                let light = part.isLight ? reading.light.map { GraphicsContext.Shading.color($0) } : nil
                context.fill(path, with: light ?? .style(!pressed ? fill.paint : fill == .key ? .padLit : .padLine))
            }
            if let line = part.line, !(pressed && line == .dark3) { context.stroke(path, with: .style(pressed ? .padLine : line.paint), style: Self.line(part.width)) }     // a fine light edge is not seen on turquoise
        }
    }

    /// A trigger fills up from its lower edge, any other button lights up as a whole
    private func light(_ path: Path, of part: PadPart, _ pull: Double, _ paint: Paint, in context: GraphicsContext) {
        guard pull > 0 else { return }
        var inside = context
        inside.clip(to: path)
        inside.fill(Path(CGRect(x: 0, y: part.level(pull), width: PadArt.size.width, height: 2 * PadArt.size.height)), with: .style(paint))
    }

    /// How far a button is down, 0 to 1
    private func pull(_ button: PadButton) -> Double {
        if reading.pressed.contains(button) { return 1 }
        return switch button {
        case .l2: min(max(reading.l2, 0), 1)
        case .r2: min(max(reading.r2, 0), 1)
        default: 0
        }
    }

    /// A stick is drawn where it is pushed to
    private func lean(_ part: PadPart) -> CGSize {
        guard part.button == .l3 || part.button == .r3 else { return .zero }
        let at = part.button == .l3 ? reading.left : reading.right, far = max(1, hypot(at.x, at.y)), way: CGFloat = 13
        return CGSize(width: at.x / far * way, height: -at.y / far * way)
    }
}

/// A button as large as it can be seen, in the room of the whole drawing: for clicks. L2 goes around L1 on some controllers, so a rectangle would hit the wrong one.
struct PadArea: Shape {
    let kind: PadKind, button: PadButton

    func path(in rect: CGRect) -> Path {
        (PadArt[kind].area(button) ?? Path()).applying(CGAffineTransform(translationX: rect.minX, y: rect.minY).scaledBy(x: rect.width / PadArt.size.width, y: rect.height / PadArt.size.height))
    }
}

/// What a shape is made of. The drawings only say this. Which colour it is by day and by night stands in Look.swift.
enum PadTone: Sendable {
    case line, body, shade, grip, dark, dark2, dark3, dark4, deep, key, keyshade, text, grey, light, teal, pink, blue, lilac, green, red, yellow
    case sign, rest                         // only in the signs: what stands on the card itself, and the directions that are not meant

    var paint: Paint {
        switch self {
        case .line: .padLine
        case .body: .padBody
        case .shade: .padShade
        case .grip: .padGrip
        case .dark: .padDark
        case .dark2: .padDarkHigh
        case .dark3: .padDarkTop
        case .dark4: .padDarkLow
        case .deep: .padDeep
        case .key: .padKey
        case .keyshade: .padKeyShade
        case .text: .padText
        case .grey: .padGrey
        case .light: .padLight
        case .teal: .padTeal
        case .pink: .padPink
        case .blue: .padBlue
        case .lilac: .padLilac
        case .green: .padGreen
        case .red: .padRed
        case .yellow: .padYellow
        case .sign: .sticker
        case .rest: .padRest
        }
    }
}

/// One shape of a drawing: filled, with an outline, or both. `id` says what it belongs to.
struct PadPart: Sendable {
    struct Word: Sendable { let text: String, at: CGPoint, size: CGFloat, tone: PadTone }

    let id: String, fill, line: PadTone?, width: CGFloat
    var path: Path
    var word: Word?
    var isFace = false                      // the first shape of a button is what lights up
    var isOnFace = false                    // and this is a sign on it. Some have theirs beside them
    var seen = CGRect.zero                  // where it is. Of a trigger only what sticks out above the bumper
    var isLower = false                     // the lower, darker face of a trigger or a bumper. It fills up together with the whole
    var levels: [CGFloat] = []              // of a trigger: how high it is lit when it is pulled 0, 1, 2 … twentieths
    var open: Path?                         // of a trigger or a bumper: the part of it that nothing in front covers
    var button: PadButton? { PadButton(rawValue: id) }
    var isLight: Bool { id == "light" }

    /// Down to where it is lit. Without steps of its own it is lit as a whole.
    func level(_ pull: Double) -> CGFloat {
        guard levels.count > 20 else { return 0 }
        let at = min(max(pull, 0), 1) * 20, low = Int(at)
        return low >= 20 ? levels[20] : levels[low] + (levels[low + 1] - levels[low]) * (at - Double(low))
    }

    init(_ id: String, _ fill: PadTone?, _ line: PadTone?, _ width: CGFloat, _ path: String) {
        (self.id, self.path, self.fill, self.line, self.width) = (id, Path(svg: path), fill, line, width)
    }

    func turned(_ turn: CGAffineTransform) -> PadPart {
        var part = self
        part.path = path.applying(turn)
        return part
    }

    init(_ id: String, word: String, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat, _ tone: PadTone) {
        (self.id, path, fill, line, width) = (id, Path(), nil, nil, 0)
        self.word = Word(text: word, at: CGPoint(x: x, y: y), size: size, tone: tone)
    }
}

/// All shapes of one controller, from the back to the front, on 600 by 400
struct PadArt: Sendable {
    static let size = CGSize(width: 600, height: 400)
    let parts: [PadPart]
    private let faces: [PadButton: Int]

    init(_ drawn: [PadPart]) {
        var parts = drawn, faces: [PadButton: Int] = [:]
        for i in parts.indices {
            guard let button = parts[i].button else { continue }
            let box = parts[i].path.boundingRect, middle = parts[i].word?.at ?? CGPoint(x: box.midX, y: box.midY)
            if let face = faces[button] {
                parts[i].isOnFace = parts[face].path.contains(middle)
            } else {
                faces[button] = i
                (parts[i].isFace, parts[i].seen) = (true, box)
            }
        }
        for (trigger, bumper) in [(PadButton.l2, PadButton.l1), (.r2, .r1)] {
            guard let i = faces[trigger], let j = faces[bumper] else { continue }
            parts[i].seen.size.height = max(8, min(parts[i].seen.height, parts[j].seen.minY + 6 - parts[i].seen.minY))
        }
        for button in [PadButton.l1, .r1, .l2, .r2] {
            guard let i = faces[button] else { continue }
            for j in parts.indices where j != i && parts[j].button == button && parts[j].fill != nil && parts[j].word == nil { (parts[j].isLower, parts[j].seen) = (true, parts[i].seen) }
            parts[i].open = parts[(i + 1)...].reduce(parts[i].path) { left, part in part.fill == nil || part.button == button || !part.path.boundingRect.intersects(parts[i].seen) ? left : left.subtracting(part.path) }
        }
        for button in [PadButton.l2, .r2] {                                                     // pulled by a third, a third of what can be seen of it is lit
            guard let i = faces[button], let open = parts[i].open else { continue }
            let box = open.boundingRect, rows = stride(from: box.maxY - 1, to: box.minY, by: -2).map { y in (y, stride(from: box.minX, to: box.maxX, by: 3).count { open.contains(CGPoint(x: $0, y: y)) }) }
            let all = rows.reduce(0) { $0 + $1.1 }
            var levels = [box.maxY], sum = 0
            for (y, count) in rows {
                sum += count
                while levels.count < 20, sum * 20 >= levels.count * all { levels.append(y - 1) }
            }
            levels.append(box.minY - 4)
            for j in parts.indices where parts[j].button == button { parts[j].levels = levels }
        }
        (self.parts, self.faces) = (parts, faces)
    }

    func face(_ button: PadButton) -> PadPart? { faces[button].map { parts[$0] } }

    /// What can be seen of a button, and what is clicked
    func area(_ button: PadButton) -> Path? { face(button).map { $0.open ?? $0.path } }

    /// The middle of a button. Of a trigger or a bumper it is where its letters stand: the middle of the shape can lie behind the case.
    func place(_ button: PadButton) -> CGPoint? {
        guard let face = face(button) else { return nil }
        let letters = face.open == nil ? nil : parts.first { $0.button == button && $0.isOnFace && $0.word != nil }?.word?.at
        return letters ?? CGPoint(x: face.seen.midX, y: face.seen.midY)
    }

    private static let all: [PadKind: PadArt] = [.dualsense: PadArt(dualsense), .dualshock4: PadArt(dualshock4), .xbox: PadArt(xbox), .nintendo: PadArt(nintendo), .other: PadArt(other)]
    static subscript(kind: PadKind) -> PadArt { all[kind]! }
}

// MARK: Names and places

extension PadKind {
    var name: String {
        switch self {
        case .dualsense: "DualSense"
        case .dualshock4: "DualShock 4"
        case .xbox: "Xbox"
        case .nintendo: "Nintendo Pro"
        case .other: "Controller"
        }
    }

    fileprivate var isPlayStation: Bool { self == .dualsense || self == .dualshock4 }

    /// Where a button is on the drawing. nil: this controller does not have it.
    func place(_ button: PadButton) -> UnitPoint? {
        PadArt[self].place(button).map { UnitPoint(x: $0.x / PadArt.size.width, y: $0.y / PadArt.size.height) }
    }

    /// What it is called, in a sentence and for VoiceOver
    func label(_ button: PadButton) -> String {
        switch button {
        case .south where self == .other: "Lower button"
        case .east where self == .other: "Right button"
        case .west where self == .other: "Left button"
        case .north where self == .other: "Upper button"
        case .south where isPlayStation: "Cross"
        case .east where isPlayStation: "Circle"
        case .west where isPlayStation: "Square"
        case .north where isPlayStation: "Triangle"
        case .up: "D-pad up"
        case .down: "D-pad down"
        case .left: "D-pad left"
        case .right: "D-pad right"
        case .create: switch self {
            case .dualsense: "Create"
            case .dualshock4: "Share"
            case .nintendo: "Minus"
            case .xbox, .other: "View"
        }
        case .options: switch self {
            case .dualsense, .dualshock4: "Options"
            case .nintendo: "Plus"
            case .xbox, .other: "Menu"
        }
        case .touchpad: "Touchpad"
        case .share: self == .nintendo ? "Capture" : "Share"
        default: letters(button)
        }
    }

    /// What is written on it. Empty for those with a sign.
    func letters(_ button: PadButton) -> String {
        let own: [PadButton: String] = switch self {
        case .dualsense, .dualshock4, .other: [:]
        case .xbox: [.south: "A", .east: "B", .west: "X", .north: "Y", .l1: "LB", .r1: "RB", .l2: "LT", .r2: "RT", .l3: "LS", .r3: "RS"]
        case .nintendo: [.south: "B", .east: "A", .west: "Y", .north: "X", .l1: "L", .r1: "R", .l2: "ZL", .r2: "ZR"]
        }
        let usual: [PadButton: String] = [.l1: "L1", .r1: "R1", .l2: "L2", .r2: "R2", .l3: "L3", .r3: "R3"]
        return own[button] ?? usual[button] ?? ""
    }
}

// MARK: The signs of the buttons, in a list or a sentence

/// A button as a sign: it has the shape and the colours it has on the drawing. L1 is flat, L2 a shield, L3 a stick from the side with an arrow down,
/// the cross has the one direction filled. `height`: every sign is that high, and as wide as it has to be. It can be read from 22 points on.
struct PadGlyph: View {
    let kind: PadKind, button: PadButton
    var height = Look.Pads.glyph

    var body: some View { PadSign(art: PadSigns.art(kind, button), height: height).accessibilityLabel(kind.label(button)) }
}

/// The same for a stick that is moved, not pressed
struct PadStickGlyph: View {
    let side: HorizontalEdge
    var height = Look.Pads.glyph

    var body: some View { PadSign(art: PadSigns.stick(side == .leading ? "L" : "R"), height: height).accessibilityLabel(side == .leading ? "Left stick" : "Right stick") }
}

private struct PadSign: View {
    let art: PadSigns.Art, height: CGFloat

    var body: some View {
        Canvas { context, size in
            context.scaleBy(x: size.height / PadSigns.height, y: size.height / PadSigns.height)
            for part in art.parts {
                if let fill = part.fill { context.fill(part.path, with: .style(fill.paint)) }
                if let line = part.line { context.stroke(part.path, with: .style(line.paint), style: StrokeStyle(lineWidth: part.width, lineCap: .round, lineJoin: .round)) }
                if let word = part.word {                                                       // a long word is written narrow, so that its sign is no wider than the others
                    let font = word.text.count > 3 ? Font.system(size: word.size, weight: .heavy).width(.compressed) : .system(size: word.size, weight: .heavy, design: .rounded)
                    context.draw(Text(word.text).font(font).foregroundStyle(word.tone.paint), at: word.at)
                }
            }
        }
        .frame(width: height * art.width / PadSigns.height, height: height)
        .accessibilityElement().accessibilityAddTraits(.isImage)
    }
}

/// How the signs are made: the same shapes as on a controller, on a height of 30
private enum PadSigns {
    typealias Art = (width: CGFloat, parts: [PadPart])
    static let height: CGFloat = 30
    private static let line: CGFloat = 2

    static func art(_ kind: PadKind, _ button: PadButton) -> Art {
        let letters = kind.letters(button)
        switch button {
        case .l1: return bumper(letters, .identity)
        case .r1: return bumper(letters, CGAffineTransform(a: -1, b: 0, c: 0, d: 1, tx: 38, ty: 0))
        case .l2, .r2: return (30, [PadPart("", .dark2, .line, line, "M6 1.5L24 1.5C26.6 1.5 28 3 28 5.4L28 14.5C28 21.6 22.6 26.6 15 28.6C7.4 26.6 2 21.6 2 14.5L2 5.4C2 3 3.4 1.5 6 1.5Z"),
                                  PadPart("", word: letters, 15, 13.6, 13, .text)])
        case .l3, .r3: return (34, [PadPart("", .sign, nil, 0, "M11 0.8L23 0.8L17 6.8Z"),
                                  PadPart("", .dark2, .line, line, "M5.5 9L28.5 9C31 9 32.4 10.4 32.4 12.8L32.4 15.2C32.4 17.6 31 19 28.5 19L26 19L26 25.4C26 27.8 24.6 29 22.4 29L11.6 29C9.4 29 8 27.8 8 25.4L8 19L5.5 19C3 19 1.6 17.6 1.6 15.2L1.6 12.8C1.6 10.4 3 9 5.5 9Z"),
                                  PadPart("", word: letters, 17, 19, 12.5, .text)])
        case .up, .right, .down, .left: return cross(button, stones: kind == .dualsense || kind == .dualshock4)
        case .north, .east, .south, .west: return face(kind, button, letters)
        case .touchpad where kind == .dualshock4: return (38, [PadPart("", .dark2, .line, line, "M5 4.6L33 4.6C35.2 4.6 36.4 5.8 36.4 8L36.4 22.4C36.4 24.6 35.2 25.8 33 25.8L5 25.8C2.8 25.8 1.6 24.6 1.6 22.4L1.6 8C1.6 5.8 2.8 4.6 5 4.6Z"),
                                                               PadPart("", nil, .text, 2.4, "M14.6 13L19 17.2L23.4 13")])
        case .touchpad: return (38, [PadPart("", .light, .line, line, "M4.5 5L33.5 5C35.8 5 36.8 6.4 36.4 8.6L33.6 23C33.1 25.4 31.6 26.4 29.4 26.4L8.6 26.4C6.4 26.4 4.9 25.4 4.4 23L1.6 8.6C1.2 6.4 2.2 5 4.5 5Z"),
                                    PadPart("", .body, .line, line, "M7.6 5L30.4 5C32 5 32.8 6 32.5 7.6L30.3 20C30 21.6 29 22.4 27.5 22.4L10.5 22.4C9 22.4 8 21.6 7.7 20L5.5 7.6C5.2 6 6 5 7.6 5Z"),
                                    PadPart("", nil, .grey, 2.4, "M14.6 11.4L19 15.6L23.4 11.4")])
        case .create, .options, .share: return small(kind, button)
        }
    }

    static func stick(_ letter: String) -> Art {
        (30, [PadPart("", .sign, nil, 0, "M15 0L18.4 4L11.6 4ZM15 30L11.6 26L18.4 26ZM0 15L4 11.6L4 18.4ZM30 15L26 18.4L26 11.6Z"),
              PadPart("", .dark2, .line, line, circle(15, 15, 9)), PadPart("", word: letter, 15, 15, 12.5, .text)])
    }

    private static func bumper(_ letters: String, _ turn: CGAffineTransform) -> Art {
        (38, [PadPart("", .dark, .line, line, "M2 20.6C2 12.4 7.4 6.6 16 5.6C21.6 4.9 27.4 4.8 32 5.4C34.8 5.8 36 7.4 36 10L36 21.4C36 23.6 34.8 24.8 32.6 24.8L5.6 24.8C3.2 24.8 2 23.4 2 20.6Z").turned(turn),
              PadPart("", word: letters, 19.4 + (turn.a < 0 ? -0.8 : 0.8), 15.4, 13, .text)])
    }

    private static func face(_ kind: PadKind, _ button: PadButton, _ letters: String) -> Art {
        let disc = [PadPart("", .key, .line, line, circle(15, 15, 13)), PadPart("", .keyshade, nil, 0, "M4.2 19.6C7.4 28.6 22.6 28.6 25.8 19.6C21 24.4 9 24.4 4.2 19.6Z")]
        if !letters.isEmpty {
            let tones: [PadButton: PadTone] = kind == .xbox ? [.south: .green, .east: .red, .west: .blue, .north: .yellow] : [:]
            return (30, disc + [PadPart("", word: letters, 15, 15, 17, tones[button] ?? .grey)])
        }
        guard kind != .other else {                                                             // nobody knows what is written on it: the place says which one it is
            let places: [(PadButton, CGFloat, CGFloat)] = [(.north, 15, 5.8), (.west, 5.8, 15), (.east, 24.2, 15), (.south, 15, 24.2)]
            return (30, places.map { PadPart("", $0.0 == button ? .sign : .rest, .line, 1.8, circle($0.1, $0.2, 4.7)) })
        }
        let sign: (String, PadTone) = switch button {
        case .north: ("M15 8L21.4 18.9L8.6 18.9Z", .teal)
        case .east: (circle(15, 15, 5.9), .pink)
        case .south: ("M9.9 9.9L20.1 20.1M20.1 9.9L9.9 20.1", .blue)
        default: ("M9.8 9.8L20.2 9.8L20.2 20.2L9.8 20.2Z", .lilac)
        }
        return (30, disc + [PadPart("", nil, sign.1, 2.6, sign.0)])
    }

    /// The four directions, one of them filled
    private static func cross(_ button: PadButton, stones: Bool) -> Art {
        let turns: [PadButton: Double] = [.up: 0, .right: 90, .down: 180, .left: 270]
        func turned(_ part: PadPart, _ turn: Double) -> PadPart { part.turned(CGAffineTransform(translationX: 15, y: 15).rotated(by: turn * .pi / 180).translatedBy(x: -15, y: -15)) }
        if stones {
            let stone = "M12.4 1.2L17.6 1.2C19 1.2 19.8 2 19.8 3.4L19.8 7.6C19.8 8.6 19.5 9.3 18.8 10L16 12.7C15.3 13.4 14.7 13.4 14 12.7L11.2 10C10.5 9.3 10.2 8.6 10.2 7.6L10.2 3.4C10.2 2 11 1.2 12.4 1.2Z"
            return (30, turns.sorted { $0.value < $1.value }.map { turned(PadPart("", $0.key == button ? .sign : .rest, .line, 1.8, stone), $0.value) })
        }
        return (30, [PadPart("", .rest, .line, line, "M12 1.4L18 1.4C19.4 1.4 20.2 2.2 20.2 3.6L20.2 9.8L26.4 9.8C27.8 9.8 28.6 10.6 28.6 12L28.6 18C28.6 19.4 27.8 20.2 26.4 20.2L20.2 20.2L20.2 26.4C20.2 27.8 19.4 28.6 18 28.6L12 28.6C10.6 28.6 9.8 27.8 9.8 26.4L9.8 20.2L3.6 20.2C2.2 20.2 1.4 19.4 1.4 18L1.4 12C1.4 10.6 2.2 9.8 3.6 9.8L9.8 9.8L9.8 3.6C9.8 2.2 10.6 1.4 12 1.4Z"),
                     turned(PadPart("", .sign, .line, line, "M12 1.4L18 1.4C19.4 1.4 20.2 2.2 20.2 3.6L20.2 10L15 15L9.8 10L9.8 3.6C9.8 2.2 10.6 1.4 12 1.4Z"), turns[button]!)])
    }

    private static func small(_ kind: PadKind, _ button: PadButton) -> Art {
        func disc(_ sign: String) -> Art { (30, [PadPart("", .key, .line, line, circle(15, 15, 13)), PadPart("", nil, .grey, 2.2, sign)]) }
        func label(_ word: String, _ width: CGFloat) -> Art { (width, [PadPart("", .key, .line, line, pill(width / 2, 15, width / 2 - 1.4, 9.6, round: 6)), PadPart("", word: word, width / 2, 15, 11, .grey)]) }
        let menu = "M9.6 10.4L20.4 10.4M9.6 15L20.4 15M9.6 19.6L20.4 19.6", view = "M12.6 13.2L21.4 13.2L21.4 20.4L12.6 20.4ZM8.8 16.6L8.8 9.4L17.6 9.4"
        switch (button, kind) {
        case (.create, .dualsense): return (24, [PadPart("", nil, .sign, 2.4, "M12 1.6L12 6M5.6 3.2L7.6 7M18.4 3.2L16.4 7"), PadPart("", .key, .line, line, pill(12, 19.6, 5, 9))])
        case (.options, .dualsense): return (24, [PadPart("", nil, .sign, 2, "M6 1.4L18 1.4M6 4.6L18 4.6M6 7.8L18 7.8"), PadPart("", .key, .line, line, pill(12, 20.2, 5, 8.4))])
        case (.create, .dualshock4): return label("SHARE", 36)
        case (.options, .dualshock4): return label("OPTIONS", 43)
        case (.create, .nintendo): return disc("M9.4 15L20.6 15")
        case (.options, .nintendo): return disc("M9.4 15L20.6 15M15 9.4L15 20.6")
        case (.share, .nintendo): return (30, [PadPart("", .key, .line, line, "M6.6 2.6L23.4 2.6C26 2.6 27.4 4 27.4 6.6L27.4 23.4C27.4 26 26 27.4 23.4 27.4L6.6 27.4C4 27.4 2.6 26 2.6 23.4L2.6 6.6C2.6 4 4 2.6 6.6 2.6Z"),
                                              PadPart("", .grey, nil, 0, circle(15, 15, 5.4))])
        case (.share, _): return (36, [PadPart("", .key, .line, line, pill(18, 15, 16.6, 11)), PadPart("", nil, .grey, 2.1, "M18 15.6L18 8.4M14.8 11.2L18 8.2L21.2 11.2M11.6 13.6L11.6 20.4L24.4 20.4L24.4 13.6")])
        case (.create, _): return disc(view)
        default: return disc(menu)
        }
    }

    private static func circle(_ x: CGFloat, _ y: CGFloat, _ radius: CGFloat) -> String { "M\(x - radius) \(y)a\(radius) \(radius) 0 1 1 \(2 * radius) 0a\(radius) \(radius) 0 1 1 \(-2 * radius) 0Z" }
    /// Round at its ends, or only at its corners. `wide` and `high`: from its middle
    private static func pill(_ x: CGFloat, _ y: CGFloat, _ wide: CGFloat, _ high: CGFloat, round: CGFloat = .infinity) -> String {
        let r = min(wide, high, round)
        return "M\(x - wide + r) \(y - high)H\(x + wide - r)a\(r) \(r) 0 0 1 \(r) \(r)V\(y + high - r)a\(r) \(r) 0 0 1 \(-r) \(r)H\(x - wide + r)a\(r) \(r) 0 0 1 \(-r) \(-r)V\(y - high + r)a\(r) \(r) 0 0 1 \(r) \(-r)Z"
    }
}

// MARK: Paths

extension Path {
    /// The text of a path in an SVG file: M, L, H, V, C, S, Q, T, A and Z, large (from the corner of the drawing) and small (from where the last one ended).
    /// It ends where something cannot be read.
    init(svg text: String) {
        self.init()
        var words = SVGWords(text), command: UInt8 = 0, at = CGPoint.zero, start = CGPoint.zero, bend: CGPoint?, bow: CGPoint?
        while let letter = words.command(after: command) {
            command = letter
            let small = letter >= 97, base = small ? at : .zero
            func point() -> CGPoint? {
                guard let x = words.number(), let y = words.number() else { return nil }
                return CGPoint(x: base.x + x, y: base.y + y)
            }
            /// The last curve goes on smoothly: its second handle in a mirror
            func mirrored(_ handle: CGPoint?) -> CGPoint { handle.map { CGPoint(x: 2 * at.x - $0.x, y: 2 * at.y - $0.y) } ?? at }
            var (nextBend, nextBow): (CGPoint?, CGPoint?) = (nil, nil)
            switch letter & 0xDF {
            case UInt8(ascii: "M"):
                guard let to = point() else { return }
                move(to: to)
                (at, start, command) = (to, to, small ? UInt8(ascii: "l") : UInt8(ascii: "L"))              // more points after it are lines
            case UInt8(ascii: "L"):
                guard let to = point() else { return }
                addLine(to: to)
                at = to
            case UInt8(ascii: "H"):
                guard let x = words.number() else { return }
                at.x = base.x + x
                addLine(to: at)
            case UInt8(ascii: "V"):
                guard let y = words.number() else { return }
                at.y = base.y + y
                addLine(to: at)
            case UInt8(ascii: "C"):
                guard let first = point(), let second = point(), let to = point() else { return }
                addCurve(to: to, control1: first, control2: second)
                (at, nextBend) = (to, second)
            case UInt8(ascii: "S"):
                guard let second = point(), let to = point() else { return }
                addCurve(to: to, control1: mirrored(bend), control2: second)
                (at, nextBend) = (to, second)
            case UInt8(ascii: "Q"):
                guard let handle = point(), let to = point() else { return }
                addQuadCurve(to: to, control: handle)
                (at, nextBow) = (to, handle)
            case UInt8(ascii: "T"):
                guard let to = point() else { return }
                let handle = mirrored(bow)
                addQuadCurve(to: to, control: handle)
                (at, nextBow) = (to, handle)
            case UInt8(ascii: "A"):
                guard let rx = words.number(), let ry = words.number(), let turn = words.number(), let large = words.flag(), let sweep = words.flag(), let to = point() else { return }
                addArc(from: at, to: to, radii: CGSize(width: abs(rx), height: abs(ry)), turn: turn * .pi / 180, large: large, sweep: sweep)
                at = to
            case UInt8(ascii: "Z"):
                closeSubpath()
                at = start
            default: return
            }
            (bend, bow) = (nextBend, nextBow)
        }
    }

    /// A piece of an ellipse between two points, as SVG describes it, made of curves of at most a quarter each.
    private mutating func addArc(from: CGPoint, to: CGPoint, radii: CGSize, turn: CGFloat, large: Bool, sweep: Bool) {
        guard from != to else { return }
        guard radii.width > 0, radii.height > 0 else { return addLine(to: to) }
        let (c, s) = (cos(turn), sin(turn)), half = CGPoint(x: (from.x - to.x) / 2, y: (from.y - to.y) / 2)
        let x = c * half.x + s * half.y, y = -s * half.x + c * half.y                          // the first point, seen from the middle between both
        let grow = max(1, (x * x / (radii.width * radii.width) + y * y / (radii.height * radii.height)).squareRoot())       // too small to reach: as large as it has to be
        let (a, b) = (radii.width * grow, radii.height * grow)
        let below = a * a * y * y + b * b * x * x, share = (max(0, a * a * b * b - below) / below).squareRoot() * (large == sweep ? -1 : 1)
        let middle = CGPoint(x: share * a * y / b, y: -share * b * x / a)
        let first = atan2((y - middle.y) / b, (x - middle.x) / a), last = atan2((-y - middle.y) / b, (-x - middle.x) / a)
        var way = last - first
        if sweep, way < 0 { way += 2 * .pi } else if !sweep, way > 0 { way -= 2 * .pi }
        let place = CGAffineTransform(a: a * c, b: a * s, c: -b * s, d: b * c, tx: c * middle.x - s * middle.y + (from.x + to.x) / 2, ty: s * middle.x + c * middle.y + (from.y + to.y) / 2)
        let pieces = max(1, Int((abs(way) / (.pi / 2) - 1e-6).rounded(.up))), step = way / CGFloat(pieces), handle = 4 / 3 * tan(step / 4)
        for i in 0..<pieces {
            let (one, two) = (first + CGFloat(i) * step, first + CGFloat(i + 1) * step)
            addCurve(to: i == pieces - 1 ? to : CGPoint(x: cos(two), y: sin(two)).applying(place),
                     control1: CGPoint(x: cos(one) - handle * sin(one), y: sin(one) + handle * cos(one)).applying(place),
                     control2: CGPoint(x: cos(two) + handle * sin(two), y: sin(two) - handle * cos(two)).applying(place))
        }
    }
}

/// Reads the letters and numbers of such a text. Numbers may stand without a space between them: "1-2" and ".5.5" are two each.
private struct SVGWords {
    private let bytes: [UInt8]
    private var i = 0
    init(_ text: String) { bytes = Array(text.utf8) }

    private mutating func skip() { while i < bytes.count, bytes[i] <= 32 || bytes[i] == UInt8(ascii: ",") { i += 1 } }
    private func isDigit(_ at: Int) -> Bool { at < bytes.count && 48...57 ~= bytes[at] }

    /// The next letter. If there is a number instead, the last command goes on.
    mutating func command(after last: UInt8) -> UInt8? {
        skip()
        guard i < bytes.count else { return nil }
        guard 65...90 ~= bytes[i] || 97...122 ~= bytes[i] else { return last & 0xDF == UInt8(ascii: "Z") || last == 0 ? nil : last }
        defer { i += 1 }
        return bytes[i]
    }

    mutating func number() -> CGFloat? {
        skip()
        let start = i
        if i < bytes.count, bytes[i] == UInt8(ascii: "-") || bytes[i] == UInt8(ascii: "+") { i += 1 }
        while isDigit(i) { i += 1 }
        if i < bytes.count, bytes[i] == UInt8(ascii: ".") { i += 1 }
        while isDigit(i) { i += 1 }
        if i < bytes.count, bytes[i] | 32 == UInt8(ascii: "e") {
            let signed = i + 1 < bytes.count && (bytes[i + 1] == UInt8(ascii: "-") || bytes[i + 1] == UInt8(ascii: "+"))
            if isDigit(i + (signed ? 2 : 1)) {
                i += signed ? 2 : 1
                while isDigit(i) { i += 1 }
            }
        }
        return Double(String(decoding: bytes[start..<i], as: UTF8.self)).map { CGFloat($0) }
    }

    /// The two marks of an arc are one digit each, and nothing has to stand between them.
    mutating func flag() -> Bool? {
        skip()
        guard i < bytes.count, 48...49 ~= bytes[i] else { return nil }
        defer { i += 1 }
        return bytes[i] == 49
    }
}
