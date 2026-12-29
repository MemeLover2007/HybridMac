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
                let outline = face.path.offsetBy(dx: lean(face).width, dy: lean(face).height)
                for (paint, width) in [(Paint.padLine, CGFloat(10)), (.dot, 6)] { context.stroke(outline, with: .style(paint), style: Self.line(width)) }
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
            if pull > 0 {                                                                       // a trigger fills up from its lower edge, any other button as a whole
                var inside = context
                inside.clip(to: path)
                let seen = part.seen
                inside.fill(Path(CGRect(x: seen.minX, y: seen.maxY - seen.height * pull, width: seen.width, height: path.boundingRect.height + 26)), with: .style(Paint.padLit))
            }
            if let line = part.line { context.stroke(path, with: .style(line.paint), style: Self.line(part.width)) }
        } else if let word = part.word {
            context.draw(Text(word.text).font(.system(size: word.size, weight: .heavy, design: .rounded)).foregroundStyle((part.isOnFace && pull > 0.5 ? .line : word.tone).paint), at: word.at)
        } else {
            let pressed = part.isOnFace && pull >= 1                                            // the sign on a button that is lit is dark, and it has no shade
            if let fill = part.fill, !(pressed && fill == .keyshade) {
                let light = part.isLight ? reading.light.map { GraphicsContext.Shading.color($0) } : nil
                context.fill(path, with: light ?? .style(!pressed ? fill.paint : fill == .key ? .padLit : .padLine))
            }
            if let line = part.line { context.stroke(path, with: .style(pressed ? .padLine : line.paint), style: Self.line(part.width)) }
        }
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

/// What a shape is made of. The drawings only say this. Which colour it is by day and by night stands in Look.swift.
enum PadTone: Sendable {
    case line, body, shade, grip, dark, dark2, deep, key, keyshade, text, grey, light, teal, pink, blue, lilac, green, red, yellow

    var paint: Paint {
        switch self {
        case .line: .padLine
        case .body: .padBody
        case .shade: .padShade
        case .grip: .padGrip
        case .dark: .padDark
        case .dark2: .padDarkHigh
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
        }
    }
}

/// One shape of a drawing: filled, with an outline, or both. `id` says what it belongs to.
struct PadPart: Sendable {
    struct Word: Sendable { let text: String, at: CGPoint, size: CGFloat, tone: PadTone }

    let id: String, path: Path, fill, line: PadTone?, width: CGFloat
    var word: Word?
    var isFace = false                      // the first shape of a button is what lights up
    var isOnFace = false                    // and this is a sign on it. Some have theirs beside them
    var seen = CGRect.zero                  // where it is. Of a trigger only what sticks out above the bumper
    var button: PadButton? { PadButton(rawValue: id) }
    var isLight: Bool { id == "light" }

    init(_ id: String, _ fill: PadTone?, _ line: PadTone?, _ width: CGFloat, _ path: String) {
        (self.id, self.path, self.fill, self.line, self.width) = (id, Path(svg: path), fill, line, width)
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
        (self.parts, self.faces) = (parts, faces)
    }

    func face(_ button: PadButton) -> PadPart? { faces[button].map { parts[$0] } }

    /// The middle of a button. Of a trigger only what can be seen of it counts.
    func place(_ button: PadButton) -> CGPoint? { face(button).map { CGPoint(x: $0.seen.midX, y: $0.seen.midY) } }

    private static let all: [PadKind: PadArt] = [.dualsense: PadArt(dualsense), .dualshock4: PadArt(dualshock4), .xbox: PadArt(xbox), .nintendo: PadArt(nintendo), .other: PadArt(other)]
    static subscript(kind: PadKind) -> PadArt { all[kind]! }
}

// MARK: Names and places

extension PadKind {
    var name: String {
        switch self {
        case .dualsense: "DualSense"
        case .dualshock4: "DualShock 4"
        case .xbox: "Xbox controller"
        case .nintendo: "Switch Pro Controller"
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
