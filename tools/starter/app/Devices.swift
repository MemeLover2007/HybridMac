// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// A MacBook, another screen and a game controller, drawn from plain forms with a hard edge below them like the cards (Shapes.swift).
import SwiftUI

/// What is on a screen of this size (for a zoom of 1): the picture in the middle, as large as it can be, and black where it does not reach.
private struct Panel: View {
    let size: CGSize
    let picture: CGFloat        // width divided by height

    var body: some View {
        let shown = CGSize(width: min(size.width, size.height * picture), height: min(size.height, size.width / picture))
        Drive(ratio: picture).frame(width: shown.width.pt, height: shown.height.pt)
            .frame(width: size.width.pt, height: size.height.pt)
            .background { if abs(shown.width - size.width) + abs(shown.height - size.height) > 0.1 { Rectangle().fill(.bars) } }        // or its corners shine through
    }
}

/// `width` and `ratio`: of its screen, below the camera
struct MacBook: View {
    let width, ratio, picture: CGFloat

    var body: some View {
        VStack(spacing: 0) {
            Panel(size: CGSize(width: width, height: width / ratio), picture: picture)
                .clipShape(Look.corner(3.pt))
                .padding(.top, 11.pt).padding([.horizontal, .bottom], 7.pt)
                .background(.shell, in: UnevenRoundedRectangle(topLeadingRadius: 13.pt, bottomLeadingRadius: 3.pt, bottomTrailingRadius: 3.pt, topTrailingRadius: 13.pt, style: .circular))
                .overlay(alignment: .top) { Circle().fill(.shellEdge).frame(width: 4.pt, height: 4.pt).padding(.top, 3.5.pt) }
            Slab(width: width * 1.09 + 22, height: 11, radius: 7).overlay(alignment: .top) {
                UnevenRoundedRectangle(bottomLeadingRadius: 3.5.pt, bottomTrailingRadius: 3.5.pt, style: .circular).fill(.shellEdge).frame(width: (width * 0.17).pt, height: 3.5.pt)
            }
        }
        .fixedSize().accessibilityHidden(true)
    }
}

/// `width` and `ratio`: of its screen
struct Monitor: View {
    let width, ratio, picture: CGFloat

    var body: some View {
        VStack(spacing: 0) {
            Panel(size: CGSize(width: width, height: width / ratio), picture: picture)
                .clipShape(Look.corner(3.pt)).padding(7.pt).background(.shell, in: Look.corner(10.pt))
            Rectangle().fill(.shellEdge).frame(width: (width * 0.13).pt, height: 20.pt)
            Slab(width: width * 0.38, height: 9, radius: 5)
        }
        .fixedSize().accessibilityHidden(true)
    }
}

/// The base of a MacBook or the foot of a screen: its upper face, and the darker edge below it
private struct Slab: View {
    let width, height, radius: CGFloat

    var body: some View {
        func face(_ radius: CGFloat) -> UnevenRoundedRectangle {
            UnevenRoundedRectangle(topLeadingRadius: 2.pt, bottomLeadingRadius: radius.pt, bottomTrailingRadius: radius.pt, topTrailingRadius: 2.pt, style: .circular)
        }
        return face(radius).fill(.shellEdge).overlay(alignment: .top) { face(radius).fill(.shell).frame(height: (height - 3).pt) }.frame(width: width.pt, height: height.pt)
    }
}

/// A game controller. It lies where the desk would be empty.
struct Pad: View {
    var body: some View {
        let zoom = Look.zoom
        Canvas { context, _ in
            var context = context
            context.scaleBy(x: zoom, y: zoom)
            let outline = Path { pad in
                func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x, y: y) }
                pad.move(to: p(30, 8))
                pad.addQuadCurve(to: p(94, 8), control: p(62, 3))
                pad.addCurve(to: p(121, 62), control1: p(110, 8), control2: p(118, 36))
                pad.addCurve(to: p(101, 74), control1: p(123, 78), control2: p(110, 82))
                pad.addCurve(to: p(84, 57), control1: p(95, 67), control2: p(92, 57))
                pad.addLine(to: p(40, 57))
                pad.addCurve(to: p(23, 74), control1: p(32, 57), control2: p(29, 67))
                pad.addCurve(to: p(3, 62), control1: p(14, 82), control2: p(1, 78))
                pad.addCurve(to: p(30, 8), control1: p(6, 36), control2: p(14, 8))
            }
            context.fill(outline.offsetBy(dx: 0, dy: 3), .shellEdge)
            context.fill(outline, .shell)
            context.box(22, 24, 15, 5, .shellEdge, radius: 1.5)
            context.box(27, 19, 5, 15, .shellEdge, radius: 1.5)
            for x: CGFloat in [45, 79] { context.disc(x, 43, radius: 8.5, .shellEdge) }
            for (x, y, paint) in [(94.5, 19, .neonC), (102, 26.5, .neonA), (94.5, 34, .neonB), (87, 26.5, .off)] as [(CGFloat, CGFloat, Paint)] { context.disc(x, y, radius: 3.4, paint) }
        }
        .frame(width: 124.pt, height: 84.pt).accessibilityHidden(true)
    }
}
