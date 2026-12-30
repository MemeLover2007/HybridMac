// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// What the drawn screens show (Shapes.swift): a drive along the coast in the evening, made of the same forms as the place at the top of the window (Seaside.swift).
import SwiftUI

/// One picture of the game. Every shape shows the same place with the same middle, and as much of it up and down as in 16:9: 16:10 has less at the sides, 21:9 more. So does the game
/// (seen in it on 29 December 2026). On a MacBook, where 16:10 is higher than 16:9 and as wide, everything is larger in it.
struct Drive: View {
    let ratio: CGFloat          // its width divided by its height

    /// How much of the place is in the picture. 16:9 is 320 × 180
    static func shown(_ ratio: CGFloat) -> CGSize { CGSize(width: 180 * ratio, height: 180) }

    var body: some View {
        let shown = Self.shown(ratio)
        Canvas { context, size in
            var context = context
            context.translateBy(x: size.width / 2, y: size.height / 2)
            context.scaleBy(x: size.width / shown.width, y: size.height / shown.height)
            draw(in: context)
        }
        .accessibilityHidden(true)
    }

    private static let edge = CGSize(width: 216, height: 102)       // so far everything is drawn: a little more than any shape shows
    private static let end = CGPoint(x: 12, y: -4)                  // of the road, on the horizon
    private static let sky = [Seaside.Wave(y: 42, swings: [6, -5, 5, -6, 5, -5, 4], paint: .sky2, width: 432), Seaside.Wave(y: 66, swings: [-4, 5, -4, 5, -5, 4], paint: .sky3, width: 432),
                              Seaside.Wave(y: 83, swings: [3, -4, 4, -3, 4, -2, 3], paint: .sky4, width: 432)]
    private static let sea = [Seaside.Wave(y: 98, swings: [1, -1, 1, -1, 1, -1, 1], paint: .sea1, width: 432), Seaside.Wave(y: 117, swings: [-2, 2, -2, 2, -2, 2, -2, 2], paint: .sea2, width: 432)]

    /// A place on the ground, so much of the way from the horizon to the lower edge. There it would be at `x`
    private func ground(_ way: CGFloat, _ x: CGFloat) -> CGPoint { CGPoint(x: Self.end.x + (x - Self.end.x) * way, y: Self.end.y + (100 - Self.end.y) * way) }

    private func draw(in context: GraphicsContext) {
        let edge = Self.edge, end = Self.end, size = CGSize(width: 2 * edge.width, height: 2 * edge.height)
        var whole = context
        whole.translateBy(x: -edge.width, y: -edge.height)
        whole.fill(Path(CGRect(origin: .zero, size: size)), .dusk)
        for wave in Self.sky { whole.fill(wave.path(in: size), wave.paint) }
        context.sun(-64, -13, radius: 37)
        context.at(24, 0, 0.5) { $0.city(0, 0, width: 390) }
        for wave in Self.sea { whole.fill(wave.path(in: size), wave.paint) }
        context.box(-88, 2, 48, 2.6, .glint, radius: 1.3)
        context.box(-77, 8, 27, 2.6, .glint, radius: 1.3)
        context.box(-154, 17, 24, 2.4, .glintSea, radius: 1.2)
        context.box(-196, 27, 30, 2.4, .glintSea, radius: 1.2)
        context.at(-143, 4, 0.8) { $0.sail() }

        // the ground: beach, road and lawn, all of them running towards the same point
        context.bay(from: CGPoint(x: -edge.width, y: 52), to: end, over: CGPoint(x: -70, y: 17), down: edge.height, .foam)
        context.bay(from: CGPoint(x: -edge.width, y: 58), to: end, over: CGPoint(x: -72, y: 20), down: edge.height, .sand)
        context.area([end, CGPoint(x: edge.width, y: end.y), CGPoint(x: edge.width, y: edge.height), ground(1.03, 110)], .lawn)
        func strip(_ left: CGFloat, _ right: CGFloat, _ paint: Paint) { context.area([end, ground(1.03, left), ground(1.03, right)], paint) }
        strip(110, 150, .pavement)
        strip(-160, 112, .onRoad)
        strip(-151, 104, .road)
        for i in 0..<14 {
            let near = 1.04 / (1 + 0.52 * CGFloat(i)), far = 1.04 / (1.27 + 0.52 * CGFloat(i))
            context.area([ground(near, -34), ground(near, -25), ground(far, -25), ground(far, -34)], .roadDash)
        }

        // houses and palms, from far to near. The lawn covers the foot of a house, which has round corners
        func house(_ x: CGFloat, _ y: CGFloat, _ scale: CGFloat, _ width: CGFloat, draw: (GraphicsContext) -> Void) {
            context.at(x, y, scale, draw: draw)
            context.box(x - 6 * scale, y - 6 * scale, (width + 12) * scale, 7 * scale, .lawn)
        }
        house(39, 13, 0.4, 63) { $0.towerHotel(0, 0, width: 63, height: 112, House(2)) }
        house(59, 21, 0.48, 118) { $0.roundHotel(0, 0, width: 118, height: 74, House(1)) }
        house(201, 30, 1.02, 63) { $0.towerHotel(0, 0, width: 63, height: 112, House(2)) }
        house(99, 38, 0.86, 116) { $0.steppedHotel(0, 0, width: 116, height: 106, House(0)) }
        for way: CGFloat in [0.09, 0.16, 0.31] {
            let left = ground(way, -190), right = ground(way, 133)
            context.at(right.x, right.y, way * 1.62) { $0.palm(0, 0, height: 112, lean: 9) }
            context.at(left.x, left.y, way * 1.62) { $0.palm(0, 0, height: 112, lean: -9) }
        }
        context.palm(-119, 62, height: 112, lean: -15)
        context.palm(-198, 70, height: 84, lean: -8)
        context.palm(96, 68, height: 114, lean: 13)
        let lane = ground(0.8, 37)
        context.at(lane.x, lane.y, 1) { $0.carFromBehind() }
    }
}

private extension GraphicsContext {
    /// The same drawing somewhere else and in another size
    func at(_ x: CGFloat, _ y: CGFloat, _ scale: CGFloat, draw: (GraphicsContext) -> Void) {
        var context = self
        context.translateBy(x: x, y: y)
        context.scaleBy(x: scale, y: scale)
        draw(context)
    }

    func area(_ corners: [CGPoint], _ paint: Paint) { fill(Path { $0.addLines(corners); $0.closeSubpath() }, paint) }

    /// Everything below a line that comes from the left and bends into the horizon
    func bay(from start: CGPoint, to end: CGPoint, over bend: CGPoint, down low: CGFloat, _ paint: Paint) {
        fill(Path { beach in
            beach.move(to: start)
            beach.addQuadCurve(to: end, control: bend)
            beach.addLine(to: CGPoint(x: end.x, y: low))
            beach.addLine(to: CGPoint(x: start.x, y: low))
        }, paint)
    }

    /// A small boat far out. (0, 0) is the middle of its hull
    func sail() {
        area([CGPoint(x: -1, y: -21), CGPoint(x: -1, y: -3), CGPoint(x: -11, y: -3)], .cloth)
        area([CGPoint(x: 1, y: -17), CGPoint(x: 1, y: -3), CGPoint(x: 9, y: -3)], .cloth)
        fill(Path { hull in
            hull.move(to: CGPoint(x: -12, y: -1.5))
            hull.addLine(to: CGPoint(x: 12, y: -1.5))
            hull.addQuadCurve(to: CGPoint(x: -9, y: 3), control: CGPoint(x: 9, y: 3.5))
        }, .trunk)
    }

    /// It stands on (0, 0) and is 62 wide.
    func carFromBehind() {
        func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x, y: y) }
        fill(Path(roundedRect: CGRect(x: -35, y: -3.5, width: 70, height: 7), cornerRadius: 3.5, style: .circular), with: .style(Paint.tyre.opacity(0.5)))
        for x: CGFloat in [-28, 16] { box(x, -13, 12, 14, .tyre, radius: 3) }
        fill(Path { roof in
            roof.move(to: p(-25, -25))
            roof.addCurve(to: p(-11, -43), control1: p(-21, -36), control2: p(-19, -43))
            roof.addLine(to: p(11, -43))
            roof.addCurve(to: p(25, -25), control1: p(19, -43), control2: p(21, -36))
        }, .car)
        fill(Path { pane in
            pane.move(to: p(-19.5, -27))
            pane.addCurve(to: p(-10.5, -39), control1: p(-17, -35), control2: p(-15, -39))
            pane.addLine(to: p(10.5, -39))
            pane.addCurve(to: p(19.5, -27), control1: p(15, -39), control2: p(17, -35))
        }, .carGlass)
        box(-31, -27, 62, 19, .car, radius: 7)
        box(-31, -15, 62, 8.5, .carLow, radius: 4)
        for x: CGFloat in [-28.5, 15.5] {
            box(x, -23, 13, 5.5, .rearLight, radius: 2.75)
        }
        box(-8, -20.5, 16, 6.5, .onRoad, radius: 1.6)
    }
}
