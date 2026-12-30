// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The drawn controllers and the drawn keyboard, without a window: every button is where it belongs and shows what the fingers do. Click.swift calls this, in a run of its own.
import SwiftUI

extension Click {
    /// A view as it would be on the screen, and the colour somewhere in it
    @MainActor private struct Drawn {
        let picture: NSBitmapImageRep, size: CGSize

        init(_ view: some View, _ size: CGSize, dark: Bool = false) {
            let host = NSHostingView(rootView: view.frame(width: size.width, height: size.height))
            let window = NSWindow(contentRect: CGRect(origin: .zero, size: size), styleMask: .borderless, backing: .buffered, defer: false)
            (window.isReleasedWhenClosed, window.colorSpace, window.appearance) = (false, .sRGB, NSAppearance(named: dark ? .darkAqua : .aqua))
            window.contentView = host
            RunLoop.main.run(until: .now + 0.1)
            host.layoutSubtreeIfNeeded()
            picture = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
            host.cacheDisplay(in: host.bounds, to: picture)
            self.size = size
        }

        func at(_ x: CGFloat, _ y: CGFloat) -> [Int] {
            let color = picture.colorAt(x: Int(x / size.width * CGFloat(picture.pixelsWide)), y: Int(y / size.height * CGFloat(picture.pixelsHigh)))
            return color.map { [$0.redComponent, $0.greenComponent, $0.blueComponent].map { Int(($0 * 255).rounded()) } } ?? []
        }
    }

    @MainActor static func pads(check: (String, Bool) -> Void) {
        func near(_ one: [Int], _ paint: Paint) -> Bool {
            let color = paint.resolve(in: EnvironmentValues()), other = [color.red, color.green, color.blue].map { Int(($0 * 255).rounded()) }
            return one.count == 3 && zip(one, other).allSatisfy { abs($0 - $1) < 14 }
        }

        // The reader of paths, against what SwiftUI makes of the same shape
        func box(_ text: String) -> [CGFloat] {
            let box = Path(svg: text).boundingRect
            return [box.minX, box.minY, box.width, box.height].map { (side: CGFloat) in (side * 10).rounded() / 10 }
        }
        check("large and small letters of a path say the same", box("M10 10L30 10L30 40H10Z") == [10, 10, 20, 30] && box("m10,10l20 0v30h-20z") == [10, 10, 20, 30] && box("M10 10 30 10 30 40 10 40z") == [10, 10, 20, 30])
        check("numbers need nothing between them", box("M-1-2L.5.5L1e1-2") == [-1, -2, 11, 2.5])
        let ring = Path(svg: "M40 50a10 10 0 1120 0a10 10 0 11-20 0Z"), circle = Path(ellipseIn: CGRect(x: 40, y: 40, width: 20, height: 20))
        // `contains` itself is only right to a thirtieth of a circle
        check("an arc is round", (0..<24).allSatisfy { let a = Double($0) / 12 * .pi; return ring.contains(CGPoint(x: 50 + 9.6 * cos(a), y: 50 + 9.6 * sin(a))) && !ring.contains(CGPoint(x: 50 + 10.4 * cos(a), y: 50 + 10.4 * sin(a))) }
              && ring.boundingRect.insetBy(dx: -0.01, dy: -0.01).contains(circle.boundingRect.insetBy(dx: 0.01, dy: 0.01)))
        check("an arc that is too small grows", box("M0 0A1 1 0 0 1 20 0") == [0, -10, 20, 10])
        check("a curve goes on smoothly", Path(svg: "M0 0C0 10 10 10 10 0S20-10 20 0").currentPoint == CGPoint(x: 20, y: 0) && box("M0 0C0 10 10 10 10 0S20-10 20 0") == [0, -7.5, 20, 15] && box("M0 0Q5 10 10 0T20 0") == [0, -5, 20, 10])
        check("what cannot be read ends a path and nothing else", Path(svg: "M1 1L5 5 what").currentPoint == CGPoint(x: 5, y: 5) && Path(svg: "").isEmpty && Path(svg: "7").isEmpty)

        // Every controller has its buttons, each in a place of its own
        for kind in PadKind.allCases {
            let missing: Set<PadButton> = switch kind {
            case .dualsense, .dualshock4: [.share]
            case .xbox, .nintendo: [.touchpad]
            case .other: [.touchpad, .share]
            }
            let places = PadButton.allCases.compactMap { button in kind.place(button).map { (button, CGPoint(x: $0.x * 600, y: $0.y * 400)) } }
            check("\(kind.name) has the buttons it has", Set(places.map(\.0)) == Set(PadButton.allCases).subtracting(missing))
            check("\(kind.name): no two buttons are in the same place", places.allSatisfy { one in places.allSatisfy { $0.0 == one.0 || hypot($0.1.x - one.1.x, $0.1.y - one.1.y) > 15 } })
            check("\(kind.name): every button has a name", Set(places.map { kind.label($0.0) }).count == places.count && !places.contains { kind.label($0.0).isEmpty })
            let at = Dictionary(uniqueKeysWithValues: places)
            check("\(kind.name): what is right is right", at[.up]!.y < at[.down]!.y && at[.left]!.x < at[.right]!.x && at[.north]!.y < at[.south]!.y && at[.west]!.x < at[.east]!.x && at[.l2]!.y < at[.l1]!.y
                  && [(PadButton.l1, PadButton.r1), (.l2, .r2)].allSatisfy { abs(at[$0]!.x + at[$1]!.x - 600) < 2 && at[$0]!.y == at[$1]!.y })

            // What the fingers do can be seen
            let south = PadArt[kind].face(.south)!.seen, size = PadArt.size
            let still = Drawn(PadSketch(kind: kind), size), held = Drawn(PadSketch(kind: kind, reading: PadReading(pressed: [.south], r2: 0.5), chosen: .north), size)
            let beside = (south.midX + south.width * 0.37, south.midY)
            check("\(kind.name): a button that is held lights up", !near(still.at(beside.0, beside.1), .padLit) && near(held.at(beside.0, beside.1), .padLit))
            /// How much of the trigger looks different from one that is not pulled
            let open = PadArt[kind].area(.r2)!, around = open.boundingRect
            let spots = stride(from: around.minX, to: around.maxX, by: 1.5).flatMap { x in stride(from: around.minY, to: around.maxY, by: 1.5).map { CGPoint(x: x, y: $0) } }.filter { open.contains($0) }
            func lit(_ pull: Double) -> Int {
                let drawn = Drawn(PadSketch(kind: kind, reading: PadReading(r2: pull)), size)
                return spots.count { spot in zip(drawn.at(spot.x, spot.y), still.at(spot.x, spot.y)).contains { abs($0 - $1) > 20 } }
            }
            let full = Double(lit(1))
            check("\(kind.name): a trigger is as full as it is pulled", lit(0) == 0 && full > 500 && [0.25, 0.5, 0.75].allSatisfy { abs(Double(lit($0)) / full - $0) < 0.13 })
            let north = PadArt[kind].face(.north)!.seen
            check("\(kind.name): the one that is being changed has a pink ring", near(held.at(north.minX, north.midY), .dot) && !near(still.at(north.minX, north.midY), .dot))
            // The ring goes around what can be seen of a trigger or a bumper, never across the case in front of it
            for button in [PadButton.l1, .r1, .l2, .r2] {
                let i = PadArt[kind].parts.firstIndex { $0.button == button && $0.isFace }!, open = PadArt[kind].parts[i].open!, box = open.boundingRect
                let points = stride(from: box.minX, to: box.maxX, by: 3).flatMap { x in stride(from: box.minY, to: box.maxY, by: 3).map { CGPoint(x: x, y: $0) } }.filter { open.contains($0) }
                let covered = points.filter { point in PadArt[kind].parts[(i + 1)...].contains { $0.fill != nil && $0.button != button && $0.path.contains(point) } }
                let others = [PadButton.l1, .r1, .l2, .r2].filter { $0 != button }.compactMap { PadArt[kind].area($0) }
                check("\(kind.name): a click on \(kind.label(button)) hits nothing else", points.count { point in others.contains { $0.contains(point) } } * 50 < points.count)
                check("\(kind.name): \(kind.label(button)) is looked for where it can be seen", PadArt[kind].face(button)!.seen == box)
                check("\(kind.name): the ring around \(kind.label(button)) stays on it", points.count > 60 && covered.count * 50 < points.count && open.contains(at[button]!))
            }
        }
        for kind in [PadKind.dualsense, .dualshock4] {
            let light = PadArt[kind].parts.first(where: \.isLight)!.path.boundingRect, size = PadArt.size
            let at = kind == .dualsense ? (light.midX, light.maxY - 5) : (light.midX, light.midY)
            check("\(kind.name): the light bar has the chosen colour", near(Drawn(PadSketch(kind: kind), size).at(at.0, at.1), .padLight)
                  && Drawn(PadSketch(kind: kind, reading: PadReading(light: Color(red: 1, green: 0, blue: 0))), size).at(at.0, at.1).first ?? 0 > 200)
        }

        // The words on the small buttons of the DualShock are long. Their signs still fit where all the others do, and no letter touches the edge
        for button in [PadButton.create, .options] {
            let sign = PadGlyph(kind: .dualshock4, button: button, height: 60), size = NSHostingView(rootView: sign.fixedSize()).fittingSize, drawn = Drawn(sign, size)
            check("the sign \(PadKind.dualshock4.label(button)) is narrow, and its word stays inside",
                  size.width <= 90 && [6.5, size.width - 6.5].allSatisfy { x in stride(from: CGFloat(24), through: 36, by: 2).allSatisfy { near(drawn.at(x, $0), .padKey) } })
        }

        // The keyboard: every key can be told apart by day and by night, and what is held lights up
        for iso in [false, true] {
            let plan = KeyPlan(iso: iso), view = KeyboardSketch(plan: plan, caps: ["W": KeyCap(foot: "Walk forward", car: "Gas", state: .used)], pressed: ["D"])
            let size = CGSize(width: 1080, height: NSHostingController(rootView: view).sizeThatFits(in: CGSize(width: 1080, height: 2000)).height), one = (1080 - 180 + 5) / KeyPlan.width
            let drawn = Drawn(view.background(.card), size), d = plan.keys.first { $0.id == "D" }!
            check("the keyboard is as high as its rows, and a key that is held lights up", (320...350).contains(size.height) && near(drawn.at((d.x + d.width * 0.8) * one, 38 + 5 + (d.y - 1) * 59 + 14), .padLit))
        }
    }
}
