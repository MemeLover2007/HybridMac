// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The popup that asks once how the game should fill the screen: on the left the screens this Mac really has, on the right the shapes the picture can have. The screens
// show at once what the chosen one does. Which screens, which shapes and every word come from the core (kern/bildformat.py).
import SwiftUI

extension Status.Popup {
    struct Shapes: Decodable, Sendable {
        /// `ratio`: its width divided by its height, of a screen as of a picture
        struct Screen: Decodable, Sendable { let laptop: Bool; let ratio: CGFloat }
        struct Shape: Decodable, Sendable, Identifiable { let id, name: String; let ratio: CGFloat; let lead, text: String }
        let screens: [Screen]       // a MacBook, another screen, or both
        let values: [Shape]
        let chosen, note: String    // the one that is marked when it opens, and what the others cost
    }
}

/// Every shape has a button of this popup, with its name. What is left, "Keep 16:9", is what Esc means.
struct ShapeSheet: View {
    @Environment(Starter.self) private var starter
    @Held private var chosen: String
    @Held private var awake = false         // as in PopupSheet: a Return that comes sooner was meant for "Start game" under it
    let popup: Status.Popup
    let shapes: Status.Popup.Shapes

    init(popup: Status.Popup, shapes: Status.Popup.Shapes, chosen: String? = nil) {
        (self.popup, self.shapes) = (popup, shapes)
        _chosen = State(initialValue: chosen ?? shapes.chosen)
    }

    /// The highest screen. Where even that one is as wide as 16:9 or wider, the bars are at the sides
    private var highest: CGFloat { shapes.screens.map(\.ratio).min() ?? 1.6 }

    var body: some View {
        Sheet(title: popup.title, width: 892.pt) {
            HStack(alignment: .top, spacing: 16.pt) {
                Desk(screens: shapes.screens, picture: shapes.values.first { $0.id == chosen }?.ratio ?? 16 / 9)
                VStack(alignment: .leading, spacing: 0) {
                    Choices(title: popup.title, values: shapes.values.map { Status.Value($0.id, $0.name) }, selected: chosen,
                            layout: AnyLayout(VStackLayout(spacing: Look.Tile.between)), choose: { chosen = $0 }) { Tile(chosen: $0.id == chosen) } face: { value in
                        if let shape = shapes.values.first(where: { $0.id == value.id }) { Words(shape: shape, chosen: value.id == chosen, screen: highest) }
                    }
                    if !shapes.note.isEmpty { Caption(shapes.note).padding(.top, 12.pt) }
                    Spacer(minLength: 16.pt)
                    Caption(popup.text).padding(.bottom, 12.pt)
                    if let use = popup.buttons.first(where: { $0.id == chosen }) {
                        Button(use.title) { starter.answer(popup, with: use) }.monospacedDigit().buttonStyle(.push(.main)).keyboardShortcut(awake ? .defaultAction : nil)
                            .allowsHitTesting(awake).frame(maxWidth: .infinity, alignment: .trailing)
                    }
                }
                .frame(width: 284.pt)
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .background { if awake { keys } }
        // A screen came or went while this is open (screensChanged in Starter.swift). What somebody has marked stays, if it is still there
        .onChange(of: [shapes.chosen] + shapes.values.map(\.id)) { old, new in if chosen == old[0] || !new.dropFirst().contains(chosen) { chosen = new[0] } }
        .accessibilityAction(.escape, leave)
        .background(NotInTheWay()).interactiveDismissDisabled()
        .task {
            try? await Task.sleep(for: .milliseconds(500))
            awake = true
        }
    }

    /// Esc closes it, and the arrow keys go from shape to shape, also where macOS does not let the keyboard go to every control.
    private var keys: some View {
        ZStack {
            Button("", action: leave).keyboardShortcut(.cancelAction)
            ForEach([-1, 1], id: \.self) { way in
                Button("") { go(way) }.keyboardShortcut(way < 0 ? .upArrow : .downArrow, modifiers: [])
                Button("") { go(way) }.keyboardShortcut(way < 0 ? .leftArrow : .rightArrow, modifiers: [])
            }
        }
        .buttonStyle(.plain).focusable(false).opacity(0).accessibilityHidden(true)
    }

    private func go(_ way: Int) {
        guard let next = shapes.values.firstIndex(where: { $0.id == chosen }).map({ $0 + way }), shapes.values.indices.contains(next) else { return }
        chosen = shapes.values[next].id
    }

    private func leave() {
        if awake, let no = popup.buttons.first(where: { button in !shapes.values.contains { $0.id == button.id } }) { starter.answer(popup, with: no) }
    }
}

/// The mark, the name of a shape and what it does
private struct Words: View {
    let shape: Status.Popup.Shapes.Shape
    let chosen: Bool
    let screen: CGFloat

    var body: some View {
        HStack(alignment: .top, spacing: 11.pt) {
            Mark(chosen: chosen).padding(.top, 1.pt)
            VStack(alignment: .leading, spacing: 0) {
                Text(shape.name).lettering(.heading).monospacedDigit().padding(.bottom, 1.pt)
                Text(shape.lead).lines(.strong)
                Text(shape.text).lines(.smallInside).foregroundStyle(chosen ? .text : .textSoft).padding(.top, 3.pt)
            }
        }
        .multilineTextAlignment(.leading).frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .topTrailing) { Sketch(ratio: shape.ratio, screen: screen) }
    }
}

/// The screens of this Mac on a desk, all with the picture in the chosen shape
private struct Desk: View {
    let screens: [Status.Popup.Shapes.Screen]
    let picture: CGFloat

    var body: some View {
        let frame = Look.corner(Look.Banner.radius), laptop = screens.first(where: \.laptop), other = screens.first { !$0.laptop }
        let both = laptop != nil && other != nil, wide = (other?.ratio ?? 0) > 2
        ZStack(alignment: .bottom) {
            Rectangle().fill(.room)
            Rectangle().fill(.desk).frame(height: (both ? 178 : wide ? 118 : 58).pt)
            if let other {
                Monitor(width: both ? 432 : wide ? 472 : min(344, 215 * other.ratio), ratio: other.ratio, picture: picture).overlay(alignment: .topTrailing) { full(other) }
                    .padding(.bottom, (both ? 160 : wide ? 88 : 40).pt)
            }
            if both { Pad().padding(.bottom, 32.pt).padding(.leading, 78.pt).frame(maxWidth: .infinity, alignment: .leading) }
            if let laptop {
                MacBook(width: both ? 162 : 404, ratio: laptop.ratio, picture: picture).overlay(alignment: .topTrailing) { full(laptop) }
                    .padding(.bottom, (both ? 19 : 28).pt).padding(.trailing, both ? 46.pt : 0).frame(maxWidth: .infinity, alignment: both ? .trailing : .center)
            }
        }
        .frame(maxWidth: .infinity, minHeight: (both ? 404 : 344).pt, maxHeight: .infinity)
        .clipShape(frame).overlay { frame.strokeBorder(.line, lineWidth: Look.line) }
    }

    /// On a screen that the picture fills
    @ViewBuilder private func full(_ screen: Status.Popup.Shapes.Screen) -> some View {
        if abs(screen.ratio - picture) < 0.01 { Sticker(text: "No black bars").offset(x: 16.pt, y: -10.pt).accessibilityHidden(true) }
    }
}

/// A shape as a small sign: a screen, the picture as a few bands of colour, and black where it does not reach. The bars are thicker than in truth, so that they are seen at this size.
struct Sketch: View {
    let ratio, screen: CGFloat

    static func width(_ ratio: CGFloat) -> CGFloat { ratio > 2 ? 60 : 42 }

    /// One bar at a side, and one above. On a screen of 4:3 those of 16:10 are thinner than those of 16:9. The sign of 21:9 is a wide screen of its own
    static func bars(_ ratio: CGFloat, on screen: CGFloat) -> CGSize {
        if ratio < screen - 0.01 { return CGSize(width: screen > 1.7 ? max(4.5, width(ratio) * (1 - ratio / screen) / 2) : 0, height: 0) }        // thin ones would be lost in it
        return CGSize(width: 0, height: ratio > 2 || ratio < screen + 0.01 || screen > 1.7 ? 0 : ratio > 1.7 ? 4.5 : 3)
    }

    var body: some View {
        let width = Self.width(ratio), bars = Self.bars(ratio, on: screen)
        VStack(spacing: 0) { ForEach(Array([Paint.dusk, .sky2, .sky3, .sea1].enumerated()), id: \.offset) { Rectangle().fill($0.element) } }
            .padding(.vertical, bars.height.pt).padding(.horizontal, bars.width.pt).background(.bars)
            .frame(width: width.pt, height: 26.pt)
            .clipShape(Look.corner(2.5.pt)).padding(2.5.pt).background(.sticker, in: Look.corner(5.pt))
            .accessibilityHidden(true)
    }
}
