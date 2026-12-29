// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The controller with a line for each of its buttons: what it does in the game, and the way from there to the button. Every way follows from where the button is on the drawing.
// They are level or upright with round bends, and none crosses another one. The D-pad and the four buttons on the right have one way for all four of them.
// A click on a line, or on the button in the drawing, opens a field to give it something else to do.
import SwiftUI

/// Where the lines stand, and how the ways go. Without any view, so that a test can look at it.
struct PadPlan {
    struct Way { let spots: [PadSpot], points: [CGPoint]; var dot = true; var stub = false }
    struct Frame { let middle: CGPoint, radius: CGFloat, spots: [PadSpot] }

    let kind: PadKind
    let size: CGSize                // of all of it
    let words: CGFloat              // how wide a line is
    private(set) var picture: CGRect            // where the drawing is
    let left, right: [PadSpot]
    let step: CGFloat               // from line to line
    private(set) var ways: [Way] = []
    private(set) var frames: [Frame] = []

    private static let small: [PadSpot] = [.button(.touchpad), .button(.create), .button(.share), .button(.options)]
    private static let cross: [PadSpot] = [.button(.up), .button(.left), .button(.right), .button(.down)], four: [PadSpot] = [.button(.north), .button(.west), .button(.east), .button(.south)]

    /// `lines`: the least number of lines one side has. `air`: how much of the height is above and below the drawing
    init(_ kind: PadKind, _ spots: [PadSpot], size: CGSize, words: ClosedRange<CGFloat>, gap: CGFloat, lines: Int = 9) {
        (left, right) = Self.sides(spots, on: kind)
        let rows = max(lines, left.count, right.count), high = size.height * 0.885, room = max(0, size.width - 2 * (words.lowerBound + gap)), wide = min(high * 1.5, room)
        (self.kind, self.size, step) = (kind, size, size.height / CGFloat(rows))
        self.words = min(words.upperBound, max(words.lowerBound, (size.width - wide) / 2 - gap))
        picture = CGRect(x: (size.width - wide) / 2, y: size.height * 0.02 + (high - wide / 1.5) / 2, width: wide, height: wide / 1.5)
        // The lines of the small buttons go past above the shoulder buttons. Where those are as high, the drawing goes down a little
        let low = above(max(1, [left, right].map { $0.count { Self.small.contains($0) } }.max()!) - 1) + 9 * wide / 520 - ([.l2, .r2].compactMap(box).map(\.minY).min() ?? .infinity)
        if low > 0 { picture.origin.y += min(low, size.height - picture.maxY) }
        for onRight in [false, true] { lay(onRight ? right : left, onRight: onRight) }
    }

    /// What stands on the left and what on the right. Where a stick is above the D-pad, its lines are too. The small buttons come first, and of those the one that is farthest away.
    static func sides(_ spots: [PadSpot], on kind: PadKind) -> (left: [PadSpot], right: [PadSpot]) {
        let stick: [PadSpot] = [.leftStick, .button(.l3)], isHigh = (kind.place(.l3)?.y ?? 1) < (kind.place(.up)?.y ?? 0) + 0.1
        // One more line on the left would push those of a high stick below the D-pad
        let others: Set<PadSpot> = isHigh ? [.button(.share), .button(.options)] : [.button(.options)]
        let small = Self.small.filter { !others.contains($0) }.sorted { x($0, kind) > x($1, kind) }
        let left = small + [.button(.l2), .button(.l1)] + (isHigh ? stick + cross : cross + stick), right = Self.small.filter(others.contains).sorted { x($0, kind) < x($1, kind) } + [.button(.r2), .button(.r1)] + four + [.rightStick, .button(.r3)]
        return (left.filter(spots.contains), right.filter(spots.contains))
    }
    private static func x(_ spot: PadSpot, _ kind: PadKind) -> CGFloat { if case .button(let button) = spot { kind.place(button)?.x ?? 0 } else { 0 } }

    func level(_ row: Int) -> CGFloat { (CGFloat(row) + 0.5) * step }
    /// How high the line of a small button goes past the shoulder buttons: the first one level, a second one close below it
    private func above(_ row: Int) -> CGFloat { level(0) + CGFloat(row) * 10 * picture.width / 520 }

    /// Where a button is, as large as it is drawn
    func box(_ button: PadButton) -> CGRect? {
        PadArt[kind].face(button).map { face in
            let seen = PadArt[kind].area(button)?.boundingRect ?? face.seen, scale = picture.width / PadArt.size.width
            return CGRect(x: picture.minX + seen.minX * scale, y: picture.minY + seen.minY * scale, width: seen.width * scale, height: seen.height * scale)
        }
    }

    /// Where a way ends on L1 or L2: as near as possible to the height of its line, and where nothing lies on the button. `but`: there other ways go past
    private func height(of button: PadButton, at x: CGFloat, near y: CGFloat, box: CGRect, but others: [CGFloat]) -> CGFloat {
        let scale = picture.width / PadArt.size.width, art = PadArt[kind]
        func isSeen(_ y: CGFloat, by edge: CGFloat = 5) -> Bool { [-edge, 0, edge].allSatisfy { by in art.top(at: CGPoint(x: (x - picture.minX) / scale, y: (y - picture.minY) / scale + by)) == button } }
        let isFree = !others.contains { abs($0 - y) < 9 * scale }
        if isSeen(y), isFree { return y }
        let seen = [5.0, 2, 0].lazy.map { edge in stride(from: box.minY, through: box.maxY, by: scale / 2).filter { isSeen($0, by: edge) } }.first { !$0.isEmpty } ?? []
        let all = seen.filter { abs($0 - y) > 11 * scale }      // a step smaller than that looks like a mistake
        for far in [9.0, 4] {               // on this side of all of them, so that none is crossed
            if let end = all.filter({ end in !others.contains { min(end, y) - far * scale < $0 && $0 < max(end, y) } }).min(by: { abs($0 - y) < abs($1 - y) }) { return end }
        }
        return isFree && isSeen(y, by: 2) ? y : (all.isEmpty ? seen : all).min { abs($0 - y) < abs($1 - y) } ?? box.midY
    }

    /// Everything as on the left. On the right it is the same in a mirror.
    private mutating func lay(_ list: [PadSpot], onRight: Bool) {
        let unit = picture.width / 520, start = words, bracket = start + 13 * unit
        func seen(_ button: PadButton) -> CGRect? { box(button).map { onRight ? CGRect(x: size.width - $0.maxX, y: $0.minY, width: $0.width, height: $0.height) : $0 } }
        func edge(_ part: CGFloat) -> CGFloat { picture.minX + part * picture.width }
        var new: [Way] = []
        func add(_ spot: PadSpot, _ first: [CGPoint], _ points: CGPoint...) { new.append(Way(spots: [spot], points: first + points)) }
        func at(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x, y: y) }

        for (row, spot) in list.enumerated() {
            let y = level(row), from = at(start, y)
            switch spot {
            case .button(let button) where [.l1, .l2, .r1, .r2].contains(button):
                guard let box = seen(button) else { continue }
                // On its outer side, and level if the line is as high as the button. Else the upper one turns first where it goes up, so the two do not cross
                let x = box.midX - box.width * 0.27, end = height(of: button, at: onRight ? size.width - x : x, near: y, box: box, but: list.prefix { $0 != .button(.l2) && $0 != .button(.r2) }.indices.map(level))
                let turn = edge([.l2, .r2].contains(button) == (end < y) ? 0.05 : 0.08)
                if end == y { add(spot, [from], at(x, y)) } else { add(spot, [from], at(turn, y), at(turn, end), at(x, end)) }
            case .button(let button) where [.touchpad, .create, .share, .options].contains(button):
                guard let box = seen(button) else { continue }
                let over = above(row), way = row == 0 ? [from] : [from, at(edge(0.03), y), at(edge(0.03), over)]
                if button == .touchpad {
                    add(spot, way, at(box.midX - box.width * 0.31, over), at(box.midX - box.width * 0.31, box.midY - box.height * 0.17))
                } else if button == .share {            // what lies above it is not a button of the game: past that, and in from the side
                    add(spot, way, at(box.minX - 14 * unit, over), at(box.minX - 14 * unit, box.midY), at(box.minX, box.midY))
                } else if kind == .dualsense {          // beside the touchpad there is no room from above: it comes to its inner side
                    add(spot, way, at(box.maxX + 9 * unit, over), at(box.maxX + 9 * unit, box.midY), at(box.maxX, box.midY))
                } else {
                    add(spot, way, at(box.midX, over), at(box.midX, box.minY))
                }
            case .leftStick, .rightStick, .button(.l3), .button(.r3):
                guard let box = seen(onRight ? .r3 : .l3) else { continue }
                let press = spot == .button(.l3) || spot == .button(.r3), other = list.firstIndex { $0 != spot && [.leftStick, .rightStick, .button(.l3), .button(.r3)].contains($0) } ?? row
                if abs(y - box.midY) < box.height * 0.22 {
                    add(spot, [from], at(press ? box.midX : box.minX + box.width * 0.1, y))
                } else {
                    let isFar = abs(y - box.midY) > abs(level(other) - box.midY), x = box.midX + (isFar ? 7 : -9) * unit, side: CGFloat = y > box.midY ? 1 : -1
                    add(spot, [from], at(x, y), at(x, box.midY + side * (press ? 3 * unit : box.height * 0.33)))
                }
            default: break
            }
        }

        let group = onRight ? Self.four : Self.cross
        if let first = list.firstIndex(of: group[0]), group.allSatisfy(list.contains) {
            let boxes = group.compactMap { if case .button(let button) = $0 { seen(button) } else { nil } }, all = boxes.dropFirst().reduce(boxes.first ?? .zero) { $0.union($1) }
            let radius = all.width / 2 + 13 * unit, top = level(first), bottom = level(first + 3), end = at(all.midX - radius * 0.875, all.midY)
            let out = min(bottom - 8 * unit, max(top + 8 * unit, end.y)), turn = edge(0.055)
            for (i, spot) in group.enumerated() { new.append(Way(spots: [spot], points: [at(start, level(first + i)), at(bracket, level(first + i)), at(bracket, out)], dot: false, stub: true)) }
            new.append(Way(spots: group, points: abs(out - end.y) < 3 ? [at(bracket, end.y), end] : [at(bracket, out), at(turn, out), at(turn, end.y), end], dot: false))
            frames.append(Frame(middle: onRight ? at(size.width - all.midX, all.midY) : at(all.midX, all.midY), radius: radius, spots: group))
        }
        ways += onRight ? new.map { way in Way(spots: way.spots, points: way.points.map { at(size.width - $0.x, $0.y) }, dot: way.dot, stub: way.stub) } : new
    }

    /// Through all points, with round bends
    static func path(_ points: [CGPoint], bend: CGFloat) -> Path {
        Path { path in
            guard let first = points.first, let last = points.last else { return }
            path.move(to: first)
            for i in points.indices.dropFirst().dropLast() {
                let (a, b, c) = (points[i - 1], points[i], points[i + 1])
                func near(_ other: CGPoint) -> CGPoint {
                    let far = hypot(other.x - b.x, other.y - b.y), part = far > 0 ? min(bend, far / 2) / far : 0
                    return CGPoint(x: b.x + (other.x - b.x) * part, y: b.y + (other.y - b.y) * part)
                }
                path.addLine(to: near(a))
                path.addQuadCurve(to: near(c), control: b)
            }
            path.addLine(to: last)
        }
    }

    func path(of frame: Frame) -> Path {
        let half = frame.radius * 0.74
        return Path(roundedRect: CGRect(x: -half, y: -half, width: 2 * half, height: 2 * half), cornerRadius: frame.radius * 0.42)
            .applying(CGAffineTransform(translationX: frame.middle.x, y: frame.middle.y).rotated(by: .pi / 4))
    }
}

extension PadArt {
    /// The button one sees there
    func top(at point: CGPoint) -> PadButton? { parts.last { $0.fill != nil && $0.path.contains(point) }?.button }
}

struct PadBoard: View {
    @Environment(Starter.self) private var starter
    @Environment(\.isLow) private var low
    @Environment(\.isTold) private var told
    let kind: PadKind
    let controls: Controls
    let width: CGFloat              // of all of it

    var body: some View {
        let m = Look.Controls.self, spots = controls.spots(kind), tight = told && (controls.status?.blocked != "" || !controls.missing(kind).isEmpty)      // then a line below it says why (ControlsPage.swift)
        let size = CGSize(width: width, height: 9 * (tight ? m.stepTight : told ? m.stepTold : low ? m.stepLow : m.step))
        let plan = PadPlan(kind, spots, size: size, words: m.narrow...m.widest, gap: m.way)
        ZStack(alignment: .topLeading) {
            PadSketch(kind: kind, reading: controls.hub.reading.lit(by: controls.light(kind)), chosen: chosen).frame(width: plan.picture.width, height: plan.picture.height)
                .offset(x: plan.picture.minX, y: plan.picture.minY)
            Canvas { context, _ in draw(plan, in: context) }.allowsHitTesting(false).accessibilityHidden(true)
            ForEach(PadButton.allCases, id: \.self) { button in         // the buttons of the drawing can be clicked too
                if let box = plan.box(button), !controls.isLocked {
                    let spot = PadSpot.button(button), isHigh = [.l1, .l2, .r1, .r2].contains(button)          // one behind the other: only what one sees of them counts
                    Button { controls.choosing = spot } label: {
                        if isHigh { Color.clear.frame(width: plan.picture.width, height: plan.picture.height).contentShape(PadArea(kind: kind, button: button)) } else {
                            Color.clear.frame(width: max(m.hit, box.width), height: max(m.hit, box.height)).contentShape(.rect)
                        }
                    }
                        .buttonStyle(Single(style: Bare())).focusable(false).accessibilityHidden(spots.contains(spot)).accessibilityLabel(kind.label(button))
                        .popover(isPresented: open(spot, here: !spots.contains(spot)), arrowEdge: .bottom) { field(spot) }
                        .position(x: isHigh ? plan.picture.midX : box.midX, y: isHigh ? plan.picture.midY : box.midY)
                }
            }
            column(plan.left, onRight: false, in: plan)
            column(plan.right, onRight: true, in: plan).offset(x: width - plan.words)
        }
        .frame(width: width, height: size.height)
    }

    private struct Bare: ButtonStyle { func makeBody(configuration: Configuration) -> some View { configuration.label } }

    private var chosen: PadButton? { if case .button(let button) = controls.choosing { button } else { nil } }

    private func draw(_ plan: PadPlan, in context: GraphicsContext) {
        let m = Look.Controls.self, unit = plan.picture.width / 520
        func isStrong(_ way: PadPlan.Way) -> Bool { way.spots.contains { isPressed($0) || controls.choosing == $0 } }
        for way in plan.ways.filter({ !isStrong($0) }) + plan.ways.filter(isStrong) {
            let strong = isStrong(way)
            context.stroke(PadPlan.path(way.points, bend: m.units.bend * unit), with: .style(strong ? Paint.on : .padWay), style: StrokeStyle(lineWidth: strong ? m.lineStrong : m.line, lineCap: .round))
        }
        for frame in plan.frames { context.stroke(plan.path(of: frame), with: .style(Paint.padGroup), lineWidth: m.frame) }
        for way in plan.ways where way.dot {
            guard let end = way.points.last else { continue }
            let dot = Path(ellipseIn: CGRect(x: end.x - m.dot / 2, y: end.y - m.dot / 2, width: m.dot, height: m.dot))
            context.stroke(dot, with: .style(Paint.padDotEdge), lineWidth: m.line * 2)
            context.fill(dot, with: .style(isStrong(way) ? Paint.on : .dot))
        }
    }

    private func column(_ list: [PadSpot], onRight: Bool, in plan: PadPlan) -> some View {
        VStack(spacing: 0) {
            ForEach(list, id: \.self) { spot in
                PadLine(kind: kind, spot: spot, controls: controls, pressed: isPressed(spot), onRight: onRight)
                    .frame(width: plan.words, height: plan.step - Look.Controls.between).frame(height: plan.step)
                    .popover(isPresented: open(spot, here: true), arrowEdge: onRight ? .leading : .trailing) { field(spot) }
            }
        }
    }

    private func field(_ spot: PadSpot) -> some View { PadField(kind: kind, spot: spot, controls: controls).environment(starter).look(on: .popover) }

    /// The field hangs on the line of the button, or on the drawing if it has none
    private func open(_ spot: PadSpot, here: Bool) -> Binding<Bool> { Binding { here && controls.choosing == spot } set: { if !$0, controls.choosing == spot { controls.choosing = nil } } }

    private func isPressed(_ spot: PadSpot) -> Bool {
        let now = controls.hub.reading
        return switch spot {
        case .button(.l2): now.l2 > 0.05
        case .button(.r2): now.r2 > 0.05
        case .button(let button): now.pressed.contains(button)
        case .paddle(let number): controls.hub.paddles.contains(number)
        case .leftStick: hypot(now.left.x, now.left.y) > 0.25
        case .rightStick: hypot(now.right.x, now.right.y) > 0.25
        }
    }
}

private extension PadReading {
    func lit(by light: String) -> PadReading {
        var now = self
        now.light = light == "off" ? Color(Paint.padOff) : Color(hex: light)
        return now
    }
}

/// The sign of a button, also of one on the back
struct SpotSign: View {
    let kind: PadKind
    let spot: PadSpot
    var height = Look.Pads.glyph

    var body: some View {
        switch spot {
        case .button(let button): ViewThatFits(in: .horizontal) { ForEach([1, 0.8, 0.6], id: \.self) { PadGlyph(kind: kind, button: button, height: height * $0) } }     // "OPTIONS" is wide
        case .leftStick: PadStickGlyph(side: .leading, height: height)
        case .rightStick: PadStickGlyph(side: .trailing, height: height)
        case .paddle(let number): Text("\(number)").lettering(.label).foregroundStyle(.onMain).frame(width: height * 0.8, height: height).background(.main, in: Look.pill)
        }
    }
}

/// One line: the sign of the button and what it does. Turquoise while it is pressed, pink with an arrow back when it was changed.
private struct PadLine: View {
    let kind: PadKind
    let spot: PadSpot
    let controls: Controls
    let pressed, onRight: Bool

    var body: some View {
        let m = Look.Controls.self, act = controls.act(spot, on: kind), changed = controls.changed(spot, on: kind), own = changed && spot.id != nil, name = kind.name(spot)
        ZStack(alignment: onRight ? .trailing : .leading) {
            Button { if spot.id != nil, !controls.isLocked { controls.choosing = spot } } label: {
                HStack(spacing: m.gap) {
                    if onRight { sign }
                    ActWords(act: act).frame(maxWidth: .infinity, alignment: .leading).padding(onRight ? .trailing : .leading, own ? m.back + m.tagGap : 0)
                    if !onRight { sign }
                }
                .padding(.horizontal, m.side).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .buttonStyle(Single(style: PadFace(pressed: pressed || controls.choosing == spot, changed: changed)))
            .accessibilityLabel(name).accessibilityValue([act.spoken, changed ? "changed" : ""].filter { !$0.isEmpty }.joined(separator: ", "))
            .accessibilityHint(spot.id == nil || controls.isLocked ? "" : "Changes what it does")
            if own {
                Button { controls.reset(spot, on: kind) } label: { Image(systemName: "arrow.counterclockwise").lettering(m.backSign).foregroundStyle(.dot).frame(width: m.back, height: m.back).contentShape(.circle) }
                    .buttonStyle(.textLink(underlined: false)).help("As it was at first").accessibilityLabel("\(name): as it was at first").disabled(controls.isLocked)
                    .padding(.horizontal, m.side - 2.pt)
            }
        }
    }

    private var sign: some View { SpotSign(kind: kind, spot: spot).frame(width: Look.Controls.sign).accessibilityHidden(true) }
}

extension Status.Controller.Act {
    var spoken: String { [tap, hold.isEmpty ? "" : "hold: \(hold)", twice.isEmpty ? "" : "twice: \(twice)"].filter { !$0.isEmpty }.joined(separator: ", ") }
}

/// Large what a press does, small below it what holding does or two presses. One that only does something held says so in front.
struct ActWords: View {
    let act: Status.Controller.Act

    var body: some View {
        let lines = [("", act.tap), ("hold", act.hold), ("twice", act.twice)].filter { !$0.1.isEmpty }
        VStack(alignment: .leading, spacing: 0) {
            if lines.isEmpty { Text("Nothing here").lettering(Look.Controls.small).foregroundStyle(.textSoft) }
            if let first = lines.first { line(first, large: true) }
            if lines.count > 1 { HStack(spacing: Look.Controls.gap) { ForEach(lines.dropFirst(), id: \.0) { line($0, large: false) } } }
        }
    }

    private func line(_ line: (String, String), large: Bool) -> some View {
        let m = Look.Controls.self
        return HStack(spacing: m.tagGap) {
            if !line.0.isEmpty {
                Text(line.0).lettering(m.tag).foregroundStyle(large ? .good : .tagText).padding(.horizontal, m.tagSide).background(large ? .tagStrong : .tag, in: Look.corner(m.tagRadius)).fixedSize()
            }
            Text(line.1).lettering(large ? m.words : m.small).foregroundStyle(large ? .text : .textSoft).lineLimit(1).minimumScaleFactor(0.8)
        }
    }
}

struct PadFace: ButtonStyle {
    let pressed, changed: Bool

    func makeBody(configuration: Configuration) -> some View { Face(pressed: pressed, changed: changed, down: configuration.isPressed, label: configuration.label) }

    private struct Face<Label: View>: View {
        @Held private var over = false
        let pressed, changed, down: Bool
        let label: Label

        var body: some View {
            let radius = Look.Controls.radius, shape = Look.corner(radius)
            label.background(pressed ? .chosen : changed ? .changed : down || over ? .hover : .padLineGround, in: shape)
                .overlay { shape.strokeBorder(pressed ? .on : changed ? .dot : .line, lineWidth: pressed || changed ? Look.chosenLine : Look.line) }
                .modifier(FocusRing(radius: radius)).contentShape(shape).onHover { over = $0 }
        }
    }
}

// MARK: The field

/// "What should ○ do?"
struct PadField: View {
    let kind: PadKind
    let spot: PadSpot
    @Bindable var controls: Controls

    var body: some View {
        let m = Look.Controls.self, now = controls.game(spot, on: kind, field: true), place = controls.asked?.title ?? "", all = controls.choices(for: spot, on: kind), half = (all.count + 1) / 2
        VStack(alignment: .leading, spacing: m.fieldGap) {
            HStack(spacing: Look.Card.gap) {
                Text("What should").lettering(.heading)
                SpotSign(kind: kind, spot: spot).accessibilityHidden(true)
                Text("do?").lettering(.heading)
                Spacer(minLength: 0)
                Text(place).lettering(.small).foregroundStyle(.textSoft)
            }
            .accessibilityElement(children: .ignore).accessibilityLabel("What should \(kind.name(spot)) do? \(place)").accessibilityAddTraits(.isHeader)
            Segments(title: "Where it counts", values: [.init("both", "Everywhere"), .init("foot", "Only on foot"), .init("car", "Only in vehicles")], selected: controls.reach.rawValue) { controls.reach = .init(rawValue: $0) ?? .both }
            HStack(alignment: .top, spacing: m.fieldGap) {
                ForEach([Array(all.prefix(half)), Array(all.dropFirst(half))], id: \.first?.game) { part in
                    VStack(spacing: m.between) { ForEach(part, id: \.game) { choice($0, now: now) } }
                }
            }
            Caption(controls.hub.pad(kind) == nil ? "The button that does it now gets what this one did." : "Or press the button on your controller that does it now. The two swap.")
        }
        .padding(Look.Popover.inside).frame(width: m.field)
    }

    private func choice(_ choice: (game: String, act: Status.Controller.Act), now: String) -> some View {
        let m = Look.Controls.self, isNow = choice.game == now, owner = isNow ? spot : controls.owner(of: choice.game, on: kind, but: spot)
        let swap = owner.map { isNow || now.isEmpty ? "" : "\(kind.name($0)) and \(kind.name(spot)) swap" } ?? ""
        return Button { controls.give(spot, choice.game, on: kind) } label: {
            HStack(spacing: m.gap) {
                Group { if let owner { SpotSign(kind: kind, spot: owner, height: m.choiceSign) } }.frame(width: m.sign).accessibilityHidden(true)
                Text(choice.act.first).lettering(m.words).lineLimit(1).minimumScaleFactor(0.8).frame(maxWidth: .infinity, alignment: .leading)
                if isNow { Image(systemName: "checkmark").lettering(Look.Pill.sign) }
            }
            .padding(.horizontal, m.side).frame(height: m.choice)
        }
        .buttonStyle(Single(style: PadFace(pressed: isNow, changed: false)))
        .help(swap).accessibilityLabel(choice.act.first).accessibilityHint(swap).accessibilityAddTraits(isNow ? .isSelected : [])
    }
}
