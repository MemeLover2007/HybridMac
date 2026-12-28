// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 bobaknabe (https://github.com/TheHandsomeShr3k). Additional terms: NOTICE
// "Go back to previous version…": the last five, what was new in each, and what it takes to get there. The core finds them and goes there.
import SwiftUI

/// What the core says to `update versions`
struct Versions: Decodable, Sendable, Identifiable {
    /// `cost`: what it takes to go there, in a few words. `note`: the same in sentences, and what stays.
    struct Version: Decodable, Sendable, Identifiable { let id, title, text, cost, note: String }
    /// The version somebody has, the one that is suggested, and why one or the other is not offered
    let now, chosen, missing: String
    let versions: [Version]
    var id: String { now }
}

struct BackSheet: View {
    @Environment(Starter.self) private var starter
    @Environment(\.dismiss) private var dismiss
    let choice: Versions
    var screen = NSScreen.main?.visibleFrame.height ?? Fit.least.height
    @Held private var picked = ""

    var body: some View {
        let chosen = choice.versions.first { $0.id == (picked.isEmpty ? choice.chosen : picked) }
        Sheet(title: "Go back to previous version") {
            Caption((choice.now.isEmpty ? "" : "You have \(choice.now). ") + (choice.versions.isEmpty ? "There is no earlier version to go back to." : "Which one do you want back?"))
            Rolling(most: screen - Look.titleBar - Look.Sheet.around) {
                VStack(alignment: .leading, spacing: Look.Sheet.gap) {
                    Choices(title: "Versions", values: choice.versions.map { Status.Value($0.id, $0.title) }, selected: chosen?.id ?? "", layout: AnyLayout(VStackLayout(spacing: Look.Tile.between))) {
                        picked = $0
                    } style: { Tile(chosen: $0.id == chosen?.id) } face: { value in
                        VersionRow(version: choice.versions.first { $0.id == value.id }!, chosen: value.id == chosen?.id)
                    }
                    if !choice.missing.isEmpty { Caption(choice.missing) }
                }
            }
            ZStack(alignment: .topLeading) {        // as high as the longest of them, so the sheet stays as it is whichever one is chosen
                ForEach(choice.versions) { Text($0.note).lines(.strong).opacity($0.id == chosen?.id ? 1 : 0).accessibilityHidden($0.id != chosen?.id) }
            }
            HStack(spacing: Look.Sheet.between) {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Go back") { if let chosen { starter.goBack(to: chosen.id) } }.buttonStyle(.push(.main)).keyboardShortcut(.defaultAction).disabled(chosen == nil)
            }
        }
    }
}

/// One version: its day, what it takes to go there, and what was new in it
struct VersionRow: View {
    let version: Versions.Version
    let chosen: Bool

    var body: some View {
        HStack(alignment: .top, spacing: Look.Save.gap) {
            Mark(chosen: chosen)
            VStack(alignment: .leading, spacing: 1.pt) {
                HStack(alignment: .firstTextBaseline, spacing: Look.Save.place) {
                    Text(version.title).lettering(.choice).foregroundStyle(.text)
                    Spacer(minLength: 0)
                    Text(version.cost).lettering(.small)
                }
                .monospacedDigit().lineLimit(1).frame(height: Look.Tile.ring)
                if !version.text.isEmpty { Text(version.text).lines(.smallInside).lineLimit(2).multilineTextAlignment(.leading) }
            }
            .foregroundStyle(chosen ? .text : .textSoft)
        }
        .padding(.vertical, 1.pt)
    }
}
