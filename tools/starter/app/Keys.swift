// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// The most important keys, in a popover beside the choice of the controller. It opens by itself when somebody chooses the keyboard there
// for the first time (Starter.set), later with the question mark on the corner. What it says comes from the core (kern/tasten.py).
import SwiftUI

extension View {
    /// For the field of the option "Controller". As long as the keyboard is not chosen there is nothing to see of it.
    func keysHelp(_ option: Status.Option) -> some View { modifier(KeysHelp(option: option)) }
}

private struct KeysHelp: ViewModifier {
    @Environment(Starter.self) private var starter
    let option: Status.Option

    func body(content: Content) -> some View {
        let chosen = option.applies && starter.value(option).name == Starter.keyboard, keys = chosen ? starter.status?.keys : nil
        let room = keys == nil ? 0 : Look.Keys.room
        content
            .popover(isPresented: Binding { keys != nil && starter.showingKeys } set: { starter.showingKeys = $0 }, arrowEdge: .leading) {
                if let keys { KeysPanel(title: option.values.first { $0.id == Starter.keyboard }?.name ?? "", keys: keys).environment(\.isEnabled, true) }
            }
            .overlay(alignment: .topTrailing) {
                if keys != nil {
                    Button { starter.showingKeys = true } label: { Text("?") }
                        .buttonStyle(Single(style: QuestionMark())).environment(\.isEnabled, true)     // while the game runs too, when everything around it is off
                        .help("Show the keys").accessibilityLabel("Show the keys")
                        .offset(x: Look.Keys.click / 2 + 1.pt, y: -Look.Keys.click / 2)
                }
            }
            .frame(minHeight: Look.Card.row).padding(.top, room)
            .alignmentGuide(VerticalAlignment.center) { ($0.height + room) / 2 }            // the name of the option stays beside the field
    }
}

/// The question mark beside an option, or beside some that have only a sign (`signs`): what they do, or what each of their values does.
struct Explained: View {
    @Held private var showing = false
    let options: [Status.Option]
    var signs: [String: String] = [:]

    var body: some View {
        let what = "What is \(options.map(\.title).joined(separator: ", "))?"
        Button { showing = true } label: { Text("?") }
            .buttonStyle(Single(style: QuestionMark())).environment(\.isEnabled, true)         // while the game runs too, when everything around it is off
            .help(what).accessibilityLabel(what)
            .popover(isPresented: $showing, arrowEdge: .bottom) { ExplainedPanel(options: options, signs: signs).environment(\.isEnabled, true) }
            .frame(height: Look.Keys.mark)          // what can be clicked is higher than a line, and must not push the lines of a card apart
    }
}

struct ExplainedPanel: View {
    let options: [Status.Option]
    let signs: [String: String]

    var body: some View {
        VStack(alignment: .leading, spacing: Look.Popover.gap) {
            ForEach(options) { option in
                if option.id != options.first?.id { Line() }
                HStack(spacing: Look.Card.gap) {
                    if let sign = signs[option.id] { Image(systemName: sign).accessibilityHidden(true) }
                    Text(option.title).accessibilityAddTraits(.isHeader)
                }
                .lettering(.choice)
                let told = option.values.filter { !$0.text.isEmpty }
                if told.isEmpty { Caption(option.text) }
                ForEach(told) { value in
                    VStack(alignment: .leading, spacing: 0) {
                        Text(value.name).lettering(.small).fontWeight(.heavy)
                        Caption(value.text)
                    }
                }
            }
        }
        .padding(Look.Popover.inside).frame(width: Look.Popover.width, alignment: .leading)
        .look(on: .popover).presentationBackground(.popover)
    }
}

/// A round sign on the corner of a field. What can be clicked is a little bigger.
struct QuestionMark: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Face(down: configuration.isPressed, label: configuration.label) }

    private struct Face<Label: View>: View {
        @Environment(\.accessibilityReduceMotion) private var still
        @Held private var over = false
        let down: Bool
        let label: Label

        var body: some View {
            let m = Look.Keys.self, strong = over || down
            label.lettering(.marker).foregroundStyle(strong ? .card : .text)
                .frame(width: m.mark, height: m.mark)
                .background(strong ? .text : .chosen, in: .circle)
                .background { Circle().fill(.card).padding(-Look.chosenLine) }              // parts it from the field
                .modifier(FocusRing(radius: m.mark / 2))
                .scaleEffect(down && !still ? Look.pressed : 1)
                .frame(width: m.click, height: m.click).contentShape(.circle)
                .onHover { over = $0 }
                .animation(Look.quick, value: strong)
        }
    }
}

/// What stands in the popover. It never scrolls: a popover is a window of its own and may stick out of ours.
struct KeysPanel: View {
    @Environment(Starter.self) private var starter
    @Environment(\.openWindow) private var openWindow
    @FocusState private var ready: Bool
    let title: String
    let keys: Status.Keys

    var body: some View {
        let m = Look.Keys.self
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(title).lettering(.heading).frame(height: Look.Card.title).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                if let change = keys.change { Button("Change keys…") { starter.changeKeys() }.disabled(!change.blocked.isEmpty).help(change.blocked).accessibilityHint(change.blocked) }
            }
            VStack(alignment: .leading, spacing: m.below) {
                ForEach(keys.hints, id: \.self) { Text(Self.marked($0)).fixedSize(horizontal: false, vertical: true) }
            }
            .lettering(.small).padding(.top, m.below)
            Line().padding(.vertical, m.line)
            HStack(alignment: .top, spacing: m.between) {
                Column(groups: keys.groups.prefix(1), width: m.left, keys: m.leftKeys)
                Column(groups: keys.groups.dropFirst(), width: m.right, keys: m.rightKeys)
            }
            HStack(spacing: m.between) {
                Caption(keys.note).frame(width: m.note, alignment: .leading)
                Spacer(minLength: 0)
                Button("Open the guide") {
                    starter.showingKeys = false
                    GuidePlace.shared.part = title
                    openWindow(id: "guide")
                }
                .buttonStyle(.textLink)
                Button("Got it") { starter.showingKeys = false }.buttonStyle(.push(.main)).keyboardShortcut(.defaultAction).focused($ready)
            }
            .padding(.top, m.foot)
        }
        .padding(m.inside).frame(width: m.width)
        .look(on: .popover).presentationBackground(.popover)
        .defaultFocus($ready, true)
        .background { Button("") { starter.showingKeys = false }.keyboardShortcut(.cancelAction).hidden() }           // Esc
    }

    /// "**F8**" stands out more than Markdown makes it, and does not stand alone at the end of a line.
    private static func marked(_ hint: String) -> AttributedString {
        var text = (try? AttributedString(markdown: hint.replacing("** ", with: "**\u{a0}"))) ?? AttributedString(hint)
        for run in text.runs where run.inlinePresentationIntent != nil {
            text[run.range].inlinePresentationIntent = nil
            text[run.range].font = Lettering.marker.font
        }
        return text
    }

    private struct Column: View {
        let groups: ArraySlice<Status.Keys.Group>
        let width, keys: CGFloat

        var body: some View {
            let m = Look.Keys.self
            VStack(alignment: .leading, spacing: m.groups) {
                ForEach(groups) { group in
                    VStack(alignment: .leading, spacing: m.rows) {
                        Text(group.title).lettering(.marker).frame(height: m.title).padding(.bottom, m.below - m.rows).accessibilityAddTraits(.isHeader)
                        ForEach(group.rows) { row in
                            HStack(spacing: m.text) {
                                Flow(gap: m.next, lines: m.next) {
                                    ForEach(Array(row.keys.enumerated()), id: \.offset) { Key(name: $0.element) }
                                    if row.hold { Text("hold").foregroundStyle(.textSoft).padding(.leading, m.next).frame(height: m.height) }
                                }
                                .frame(width: keys, alignment: .leading)
                                Text(row.text).fixedSize(horizontal: false, vertical: true)
                            }
                            .lettering(.key).frame(minHeight: m.height)
                            .accessibilityElement().accessibilityLabel(row.spoken).accessibilityAddTraits(.isStaticText)
                        }
                    }
                }
            }
            .frame(width: width, alignment: .leading)
        }
    }
}

/// A key as it looks on a keyboard. It is no button, so it does not react to anything. In the sheet that changes them it is one (KeyBindings.swift).
struct Key: View {
    static let none = "no key"              // what the core says where an action has lost its last one
    let name: String

    var body: some View {
        let none = name == Self.none
        Name(name: name).modifier(Shape(paint: none ? .danger : .card, edge: none ? .danger : .field)).foregroundStyle(none ? .onDanger : .text)
    }

    /// What stands on it
    struct Name: View {
        private static let arrows = ["↑": "arrow.up", "↓": "arrow.down", "←": "arrow.left", "→": "arrow.right"]
        let name: String

        var body: some View {
            if let arrow = Self.arrows[name] { Image(systemName: arrow).lettering(Look.Keys.arrow) } else {
                Text(name).lettering(Look.Keys.letters).fixedSize().padding(.horizontal, name.count == 1 ? 0 : Look.Keys.side)
            }
        }
    }

    struct Shape: ViewModifier {
        let paint, edge: Paint

        func body(content: Content) -> some View {
            let m = Look.Keys.self
            content.frame(minWidth: m.letter).padding(.bottom, m.depth).frame(height: m.height)
                .background {
                    Look.corner(m.radius).fill(edge)
                    Look.corner(m.radius - Look.line).fill(paint).padding(Look.line).padding(.bottom, m.depth)
                }
        }
    }
}
