import Foundation

/// Selection rules behind the list buttons.
///
/// Kept apart from the observable view model so the behaviour of
/// "toggle", "select all" and the search filter can be tested without a running
/// engine or a UI session.
enum SelectionLogic {
    static func toggle(_ id: String, in selected: Set<String>) -> Set<String> {
        var next = selected
        if next.contains(id) {
            next.remove(id)
        } else {
            next.insert(id)
        }
        return next
    }

    /// Flips every item in `targets`: selects all of them if any is unselected.
    static func toggleAll(_ targets: [CleanableItem], in selected: Set<String>) -> Set<String> {
        var next = selected
        let allSelected = targets.allSatisfy { next.contains($0.id) }
        for item in targets {
            if allSelected {
                next.remove(item.id)
            } else {
                next.insert(item.id)
            }
        }
        return next
    }

    static func filter(_ items: [CleanableItem], query rawQuery: String) -> [CleanableItem] {
        let query = rawQuery.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return items }
        return items.filter {
            $0.name.lowercased().contains(query)
                || $0.path.lowercased().contains(query)
                || ($0.vendor ?? "").lowercased().contains(query)
        }
    }

    /// Recomputes the totals after items leave the report.
    static func report(_ report: ScanReport, removing ids: Set<String>) -> ScanReport {
        let remaining = report.items.filter { !ids.contains($0.id) }
        let total = remaining.byteTotal
        let projects = remaining.lazy.filter { $0.category == .projects }.byteTotal
        return ScanReport(
            access: report.access,
            sessionId: report.sessionId,
            scannedAt: report.scannedAt,
            scope: report.scope,
            roots: report.roots,
            items: remaining,
            totalBytes: total,
            totalMb: Double(total) / 1_048_576.0,
            globalBytes: total - projects,
            projectBytes: projects,
            defaultSelectedBytes: remaining.lazy.filter(\.defaultSelected).byteTotal,
            skipped: report.skipped,
            warnings: report.warnings
        )
    }
}

extension Sequence where Element == CleanableItem {
    var byteTotal: UInt64 { reduce(0) { $0 + $1.sizeBytes } }
}
