// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// "Change keys…": every action of the game with its keys, and a click puts it on another one. Which actions there are, what stays as it is, what an action loses and every
// word about it comes from the core (kern/tasten.py). Which key was pressed comes from Keyboard.swift.
import SwiftUI

// MARK: What is being changed

extension Starter {
    var keyChange: Status.Keys.Change? { status?.keys?.change }

    /// Opens the sheet, also while the game runs. Not over another one.
    func changeKeys() {
        guard keyChange?.blocked == "", changingKeys == nil, popup == nil, openLog == nil, importing == nil, goingBack == nil else { return }
        showingKeys = false
        changingKeys = KeyEditor(self)
    }
}

/// The sheet "Change keys" while it is open: which key is being chosen, where the keyboard is, and the way back.
@MainActor @Observable
final class KeyEditor: Identifiable {
    /// A key of an action. The one after its last is the +.
    struct Place: Hashable { let action: String; let slot: Int }
    enum Said: Equatable { case nothing, choosing(String), refused(String), lost(String), trouble(String) }

    private(set) var waiting: Place?
    private(set) var said = Said.nothing
    private(set) var at: Place?             // where the keyboard is, once somebody has used it here
    private(set) var working = false
    private(set) var earlier: [[String: [String]]] = []
    @ObservationIgnored private let starter: Starter
    @ObservationIgnored let catcher = KeyCatcher()

    /// `waiting`, `at` and `said` are for pictures of the sheet (pruefen/Picture.swift).
    init(_ starter: Starter, waiting: Place? = nil, at: Place? = nil, said: Said = .nothing) { (self.starter, self.waiting, self.at, self.said) = (starter, waiting, at, said) }

    var change: Status.Keys.Change? { starter.keyChange }
    var rows: [Status.Keys.Change.Row] { change?.groups.flatMap(\.rows) ?? [] }
    func row(_ action: String) -> Status.Keys.Change.Row? { rows.first { $0.id == action } }
    private var all: [String: [String]] { Dictionary(uniqueKeysWithValues: rows.map { ($0.id, $0.keys.map(\.id)) }) }

    // MARK: Choosing a key

    func choose(_ place: Place) {
        guard !working, let row = row(place.action), !(place.slot < row.keys.count && row.keys[place.slot].stays) else { return }
        waiting = place
        if at != nil { at = place }
        say(.choosing("Press a key or a mouse button for \(row.text), or turn the mouse wheel. Esc cancels."))
        catcher.listen { [weak self] in self?.take($0) }
    }

    /// Nothing is chosen any more: it was, or Esc, or somebody has gone to another app.
    func stop() {
        catcher.stop()
        waiting = nil
        switch said {
        case .choosing, .refused: said = .nothing
        default: break
        }
    }

    private func take(_ caught: KeyCatcher.Caught) {
        guard let place = waiting, let row = row(place.action) else { return }
        guard case .key(let name) = caught else { return caught == .cancel ? stop() : say(.refused("This one does not reach the game. Please take another key.")) }
        if let why = change?.refused[name] { return say(.refused("\(why) Please take another key.")) }
        var keys = row.keys.map(\.id)
        let same = keys.indices.contains(place.slot) && keys[place.slot] == name
        if keys.indices.contains(place.slot) { keys[place.slot] = name } else { keys.append(name) }
        stop()
        if !same { set([row.id: keys.reduce(into: []) { if !$0.contains($1) { $0.append($1) } }]) }
    }

    // MARK: What the core does

    func remove(_ place: Place) {
        guard let row = row(place.action), row.keys.indices.contains(place.slot), !row.keys[place.slot].stays else { return }
        set([row.id: row.keys.enumerated().filter { $0.offset != place.slot }.map(\.element.id)])
    }

    /// This key does that from now on. What it did before gets the key the action had, as far as that is free there.
    func give(_ key: String, to action: String) {
        guard !working, let row = row(action), !row.keys.contains(where: { $0.id == key }) else { return }
        func place(_ action: String) -> Substring { action.prefix { $0 != "." } }
        func meet(_ one: String, _ other: String) -> Bool { place(one) == place(other) || place(one) == "both" || place(other) == "both" }
        let slot = row.keys.firstIndex { !$0.stays }, free = slot.map { row.keys[$0].id }, losers = rows.filter { $0.id != action && meet($0.id, action) && $0.keys.contains { $0.id == key } }
        var new = row.keys.map(\.id), all: [String: [String]] = [:]
        if let slot { new[slot] = key } else { new.append(key) }
        all[action] = new
        for loser in losers {
            guard let free, !rows.contains(where: { other in other.id != action && other.id != loser.id && meet(other.id, loser.id) && other.keys.contains { $0.id == free } }) else { continue }
            all[loser.id] = loser.keys.map { $0.id == key ? free : $0.id }.reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
        }
        set(all)
    }

    func take(_ key: String, from action: String) { if let slot = row(action)?.keys.firstIndex(where: { $0.id == key }) { remove(Place(action: action, slot: slot)) } }

    /// What was said about the last change is over.
    func quiet() { if waiting == nil { said = .nothing } }

    private func set(_ keys: [String: [String]], undoing: [String: [String]]? = nil) {
        ask(keys.sorted { $0.key < $1.key }.flatMap { ["--key", "\($0.key)=\($0.value.joined(separator: ","))"] }, undoing: undoing)
    }

    /// Like the first time, one action or all of them
    func reset(_ action: String? = nil) { ask(["--keys-reset"] + [action].compactMap(\.self)) }

    /// Back to how it was before the last change, with what other actions lost by it
    func undo() {
        guard !working, let before = earlier.popLast() else { return }
        let now = all, back = before.filter { now[$0.key] != $0.value }
        if !back.isEmpty { set(back, undoing: before) }
    }

    private func ask(_ words: [String], undoing: [String: [String]]? = nil) {
        guard !working else { return }
        stop()
        let before = all, trouble = starter.notice?.id
        (working, said) = (true, .nothing)
        Task {
            await starter.load(words)
            working = false
            if let notice = starter.notice, notice.id != trouble {      // it could not be written down. The window under this sheet could not say so
                starter.notice = nil
                if let undoing { earlier.append(undoing) }
                return say(.trouble(notice.text))
            }
            if undoing == nil, all != before { earlier.append(before) }
            if let told = change?.told, !told.isEmpty { say(.lost(told)) }
            if let at, let row = row(at.action) { self.at = Place(action: at.action, slot: min(at.slot, last(row))) }
        }
    }

    private func say(_ new: Said) {
        said = new
        switch new {
        case .nothing: break
        case .choosing(let text), .refused(let text), .lost(let text), .trouble(let text): AccessibilityNotification.Announcement(text).post()
        }
    }

    // MARK: Without a mouse: the arrow keys go from key to key

    /// As they stand in the sheet: two groups beside each other, and the third below both
    var columns: [[Status.Keys.Change.Row]] {
        guard let groups = change?.groups, groups.count == 3 else { return [rows] }
        let below = groups[2].rows, half = (below.count + 1) / 2
        return [groups[0].rows, groups[1].rows, Array(below.prefix(half)), Array(below.dropFirst(half))]
    }

    /// The last place of a row: the +, as long as there is one
    private func last(_ row: Status.Keys.Change.Row) -> Int { row.keys.count < (change?.most ?? 0) ? row.keys.count : row.keys.count - 1 }

    func begin() { if at == nil, let first = columns.first?.first { at = Place(action: first.id, slot: 0) } }

    func move(_ way: MoveCommandDirection) {
        guard waiting == nil else { return }
        guard let at, let column = columns.firstIndex(where: { $0.contains { $0.id == at.action } }), let line = columns[column].firstIndex(where: { $0.id == at.action }) else { return begin() }
        func go(_ column: Int, _ line: Int, _ slot: Int) {
            guard columns.indices.contains(column), let row = columns[column].indices.contains(line) ? columns[column][line] : columns[column].last else { return }
            self.at = Place(action: row.id, slot: min(slot, last(row)))
        }
        switch way {
        case .up: if line > 0 { go(column, line - 1, at.slot) } else if column > 1 { go(column - 2, .max, at.slot) }
        case .down: if line + 1 < columns[column].count { go(column, line + 1, at.slot) } else { go(column + 2, 0, at.slot) }
        case .left: if at.slot > 0 { go(column, line, at.slot - 1) } else if column % 2 == 1 { go(column - 1, line, .max) }
        case .right: if at.slot < last(columns[column][line]) { go(column, line, at.slot + 1) } else if column % 2 == 0 { go(column + 1, line, 0) }
        @unknown default: break
        }
    }

    func press() { if let at { choose(at) } }
    func clear() { if let at { remove(at) } }
}

// MARK: The sheet

/// Belongs around the window. A sheet that comes while the popover with its button is still closing would close with it.
struct OpenKeys: ViewModifier {
    @Environment(Starter.self) private var starter
    @Held private var popover = false
    @Held private var room = CGFloat.infinity

    func body(content: Content) -> some View {
        content
            .onReceive(NotificationCenter.default.publisher(for: NSPopover.willShowNotification)) { _ in popover = true }
            .onReceive(NotificationCenter.default.publisher(for: NSPopover.didCloseNotification)) { _ in popover = false }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { room = $0 }
            .sheet(item: Binding { popover ? nil : starter.changingKeys } set: { if $0 == nil, !popover { starter.changingKeys = nil } }) { KeySheet(editor: $0, room: room) }
    }
}

/// It is never higher than `room`, the window it lies on: the list rolls, and what is said and the buttons are always in sight.
struct KeySheet: View {
    @Environment(Starter.self) private var starter
    @FocusState private var focused: Bool
    let editor: KeyEditor
    var room = CGFloat.infinity

    var body: some View {
        let ring = 2 * Look.focusLine           // room for the ring around what the keyboard is on
        Sheet(title: "Change keys", width: Look.KeySheet.width) {
            AtMost(height: room - Seaside.Stage.sheet.height.pt - Look.Sheet.top - Look.Sheet.side) {
                VStack(alignment: .leading, spacing: Look.Sheet.gap - ring) {
                    ScrollViewReader { roll in
                        ScrollView { groups.padding(.horizontal, Look.Sheet.side).padding(.vertical, ring) }
                            .scrollBounceBehavior(.basedOnSize).scrollIndicatorsFlash(onAppear: true).padding(.horizontal, -Look.Sheet.side).padding(.top, -ring)
                            .onChange(of: editor.at) { _, at in if let at { roll.scrollTo(at.action) } }
                    }
                    Telling(editor: editor)
                    HStack(spacing: Look.Sheet.between) {
                        Button("Back to the first keys") { editor.reset() }.disabled(editor.change?.own == 0)
                        Button("Undo") { editor.undo() }.disabled(editor.earlier.isEmpty)
                        Spacer(minLength: 0)
                        Button("Done", action: close).buttonStyle(.push(.main)).keyboardShortcut(.defaultAction)
                    }
                    .padding(.top, ring)
                }
            }
        }
        .defaultFocus($focused, true)
        .background { Button("", action: close).keyboardShortcut(.cancelAction).hidden() }         // Esc
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in editor.stop() }
        .onReceive(NotificationCenter.default.publisher(for: NSTextInputContext.keyboardSelectionDidChangeNotification)) { _ in Task { await starter.load() } }      // other letters on the keys
        .onDisappear { editor.stop() }
    }

    private func close() {
        editor.stop()
        starter.changingKeys = nil
    }

    private var groups: some View {
        let columns = editor.columns, titles = editor.change?.groups.map(\.title) ?? [], between = Look.Sheet.between
        return VStack(spacing: between) {
            if columns.count == 4 {
                HStack(alignment: .top, spacing: between) { ForEach(0..<2, id: \.self) { group(titles[$0], [columns[$0]]) } }.fixedSize(horizontal: false, vertical: true)
                group(titles[2], Array(columns[2...]))
            }
        }
        .focusable(interactions: .edit).focused($focused)           // the arrow keys work also where macOS does not let the keyboard go to every control
        .onMoveCommand { editor.move($0) }
        .onKeyPress(.space) { editor.press(); return .handled }
        .onKeyPress(keys: [.delete, .deleteForward]) { _ in editor.clear(); return .handled }
        .onChange(of: focused) { _, now in if now, NSApp.currentEvent?.type == .keyDown { editor.begin() } }
    }

    private func group(_ title: String, _ columns: [[Status.Keys.Change.Row]]) -> some View {
        let m = Look.KeySheet.self
        return VStack(alignment: .leading, spacing: m.title) {
            Text(title).lettering(.lead).padding(.leading, m.inside).accessibilityAddTraits(.isHeader)
            HStack(alignment: .top, spacing: Look.Sheet.between + m.around.leading + m.around.trailing) {      // so that all four columns stand below each other
                ForEach(Array(columns.enumerated()), id: \.offset) { column in
                    VStack(alignment: .leading, spacing: 0) { ForEach(column.element) { ActionRow(row: $0, editor: editor, keyboard: focused).id($0.id) } }
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .padding(m.around).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .modifier(Cardboard(radius: Look.Banner.radius, edge: 0))
        .accessibilityElement(children: .contain).accessibilityLabel(title)
    }
}

/// What to do, what an action has just lost, or why a key does not go. Always as high, so that nothing moves under the pointer.
private struct Telling: View {
    let editor: KeyEditor

    var body: some View {
        let (sign, text, turn): (Sign.Kind, String, Bool) = switch editor.said {
        case .nothing: (.note, "Click a key to change it, + for one more, and the small × to take one away. " + (editor.change?.note ?? ""), false)
        case .choosing(let text): (.yours, text, true)
        case .refused(let text): (.attention, text, true)
        case .lost(let text): (.note, text, false)
        case .trouble(let text): (.trouble, text, false)
        }
        let quiet = editor.said == .nothing
        HStack(spacing: Look.Banner.gap) {
            Sign(sign).accessibilityHidden(true)
            Text(verbatim: text).lines(quiet ? .small : .strong).foregroundStyle(turn ? .ink : quiet ? .textSoft : .text)
        }
        .padding(.horizontal, Look.Banner.inside.leading).frame(maxWidth: .infinity, minHeight: Look.KeySheet.telling, alignment: .leading)
        .modifier(Cardboard(radius: Look.Banner.radius, edge: 0, paint: turn ? .turn : .card))
    }
}

/// An action and its keys. One that was changed has another ground, and an arrow that takes it back.
private struct ActionRow: View {
    let row: Status.Keys.Change.Row
    let editor: KeyEditor
    let keyboard: Bool

    var body: some View {
        let m = Look.KeySheet.self, places = row.keys.count, full = places >= (editor.change?.most ?? 0)
        HStack(spacing: Look.Keys.text) {
            Text(row.text).lettering(.key).fixedSize(horizontal: false, vertical: true).frame(width: m.name, alignment: .leading)
            Flow(gap: m.next, lines: m.next) {
                ForEach(Array(row.keys.enumerated()), id: \.offset) { key in
                    KeyButton(name: key.element.name, spoken: key.element.spoken, stays: key.element.stays, place: .init(action: row.id, slot: key.offset), action: row.text, editor: editor, keyboard: keyboard)
                }
                if !full { KeyButton(name: "", spoken: places == 0 ? "no key" : "one more", place: .init(action: row.id, slot: places), action: row.text, editor: editor, keyboard: keyboard, none: places == 0) }
                if row.hold { Text("hold").lettering(.key).foregroundStyle(.textSoft).frame(height: Look.Keys.height) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if row.changed {
                Button { editor.reset(row.id) } label: { Image(systemName: "arrow.uturn.backward") }
                    .buttonStyle(Single(style: RoundSign(size: Look.Keys.mark))).focusable(false)
                    .help("Back to the first key").accessibilityLabel("\(row.text): back to the first key")
            }
        }
        .padding(.horizontal, m.inside).padding(.vertical, m.above).frame(minHeight: m.row)
        .background { if row.changed { Look.corner(m.radius).fill(.chosen) } }
        .accessibilityElement(children: .contain).accessibilityLabel(row.text + (row.changed ? ", changed" : ""))
    }
}

/// A key to click on, or the +. Under the pointer, and where the keyboard is, a small × takes it away.
private struct KeyButton: View {
    @Held private var over = false
    let name, spoken: String
    var stays = false
    let place: KeyEditor.Place
    let action: String
    let editor: KeyEditor
    let keyboard: Bool
    var none = false                        // the action has no key at all

    var body: some View {
        let m = Look.KeySheet.self, waits = editor.waiting == place, here = keyboard && editor.at == place
        Button { editor.choose(place) } label: {
            if waits { Key.Name(name: "Press a key") } else if none { Key.Name(name: Key.none) } else if name.isEmpty { Image(systemName: "plus").lettering(Look.Keys.arrow) } else { Key.Name(name: name) }
        }
        .buttonStyle(Single(style: Cap(kind: waits ? .waits : none ? .none : name.isEmpty ? .more : .key, here: here))).focusable(false).disabled(stays)
        .help(stays ? "This one always stays." : "")
        .accessibilityLabel("\(action): \(waits ? "press a key" : spoken)").accessibilityHint(stays ? "This one always stays." : name.isEmpty ? "Adds a key" : "Changes this key")
        .accessibilityActions { if !name.isEmpty, !stays { Button("Take \(spoken) away") { editor.remove(place) } } }
        .overlay(alignment: .topTrailing) {
            if over || here, !name.isEmpty, !stays, editor.waiting == nil {
                Button { editor.remove(place) } label: { Image(systemName: "xmark") }
                    .buttonStyle(Single(style: RoundSign(size: m.cross, strong: true))).focusable(false).help("Take this key away").accessibilityHidden(true)
                    .offset(x: m.cross / 2, y: -m.cross / 2)
            }
        }
        .padding(m.cross / 2).contentShape(.rect).onHover { over = $0 }.padding(-m.cross / 2)           // the way to the × still belongs to the key
        .zIndex(over || here ? 1 : 0)
    }
}

/// A key as in the popover beside the controller (Keys.swift), but one that reacts
private struct Cap: ButtonStyle {
    enum Kind { case key, more, none, waits }
    let kind: Kind
    let here: Bool

    func makeBody(configuration: Configuration) -> some View { Face(kind: kind, here: here, down: configuration.isPressed, label: configuration.label) }

    private struct Face<Label: View>: View {
        @Environment(\.isEnabled) private var enabled
        @Held private var over = false
        let kind: Kind
        let here, down: Bool
        let label: Label

        var body: some View {
            let (paint, edge, ink): (Paint, Paint, Paint) = switch kind {
            case .waits: (.turn, .turnEdge, .ink)
            case .none: (.danger, .danger, .onDanger)
            case .key where !enabled: (.track, .track, .text)            // it stays, so it lies flat
            case .key: (down || over ? .buttonHover : .card, .field, .text)
            case .more: (down || over ? .buttonHover : .button, .buttonEdge, .text)
            }
            label.modifier(Key.Shape(paint: paint, edge: edge)).foregroundStyle(ink)
                .modifier(FocusRing(radius: Look.Keys.radius)).environment(\.hasKeyboard, here)
                .contentShape(.rect).onHover { over = $0 }
        }
    }
}

/// A small round sign to click on: the arrow back, and the ×
private struct RoundSign: ButtonStyle {
    let size: CGFloat
    var strong = false

    func makeBody(configuration: Configuration) -> some View { Face(size: size, strong: strong, down: configuration.isPressed, label: configuration.label) }

    private struct Face<Label: View>: View {
        @Held private var over = false
        let size: CGFloat
        let strong, down: Bool
        let label: Label

        var body: some View {
            let dark = strong != (over || down)
            label.lettering(strong ? Look.KeySheet.crossSign : Look.Keys.arrow).foregroundStyle(dark ? .card : .text)
                .frame(width: size, height: size)
                .background { Circle().fill(dark ? .text : strong ? .card : .chosen) }
                .contentShape(.circle).onHover { over = $0 }
        }
    }
}
