// Standalone checks for the button logic in SelectionLogic.swift.
//
// Compiled with swiftc rather than XCTest: the project has no test target, and
// adding one means hand-editing the pbxproj. `scripts/test-app-logic.sh` builds and
// runs this file, so the behaviour is still checked in CI.

import Foundation

enum ItemCategory: String, Codable, Hashable { case devTools, ai, projects }
enum ScanScope: String, Codable { case all, global, projects }
enum RiskLevel: String, Codable { case safe, review, risky }
struct ByteFormat { static func string(_ b: UInt64) -> String { "\(b)" } }
struct CleanableItem: Codable, Identifiable {
    let id: String; let ruleId: String; let name: String; let category: ItemCategory
    let path: String; let sizeBytes: UInt64; let sizeMb: Double; let riskLevel: RiskLevel
    let vendor: String?; let description: String; let rebuildHint: String
    let estimatedSeconds: UInt64; let ageDays: UInt32?; let defaultSelected: Bool; let ecosystem: String?
}
struct ScanAccess: Codable {
    let checked: Int; let denied: [String]; let unknown: Int
}
struct ScanReport: Codable {
    let access: ScanAccess?
    let sessionId: String; let scannedAt: String; let scope: ScanScope; let roots: [String]
    let items: [CleanableItem]; let totalBytes: UInt64; let totalMb: Double
    let globalBytes: UInt64; let projectBytes: UInt64; let defaultSelectedBytes: UInt64
    let skipped: [String]; let warnings: [String]
}

func item(_ id: String, _ cat: ItemCategory, _ mb: UInt64, sel: Bool = false,
          name: String = "n", path: String = "/p", vendor: String? = nil) -> CleanableItem {
    CleanableItem(id: id, ruleId: "r", name: name, category: cat, path: path,
                  sizeBytes: mb * 1_048_576, sizeMb: 0, riskLevel: .safe, vendor: vendor,
                  description: "", rebuildHint: "", estimatedSeconds: 0, ageDays: nil,
                  defaultSelected: sel, ecosystem: nil)
}

var failures = 0
func check(_ label: String, _ ok: Bool) {
    print(ok ? "  PASS \(label)" : "  FAIL \(label)")
    if !ok { failures += 1 }
}

print("toggle")
var sel: Set<String> = []
sel = SelectionLogic.toggle("a", in: sel)
check("adds when absent", sel == ["a"])
sel = SelectionLogic.toggle("a", in: sel)
check("removes when present", sel.isEmpty)

print("toggleAll")
let three = [item("1", .ai, 1), item("2", .ai, 2), item("3", .ai, 3)]
var all: Set<String> = []
all = SelectionLogic.toggleAll(three, in: all)
check("selects all when none selected", all == ["1","2","3"])
all = SelectionLogic.toggleAll(three, in: all)
check("clears when all selected", all.isEmpty)
all = SelectionLogic.toggleAll(three, in: ["1"])
check("selects rest when partly selected", all == ["1","2","3"])
all = SelectionLogic.toggleAll([], in: ["1"])
check("empty target keeps selection", all == ["1"])

print("filter")
let items = [item("1", .ai, 1, name: "Ollama Models"),
             item("2", .devTools, 1, path: "/x/node_modules"),
             item("3", .ai, 1, vendor: "hugging_face")]
check("empty query returns all", SelectionLogic.filter(items, query: "  ").count == 3)
check("matches name case-insensitively", SelectionLogic.filter(items, query: "OLLAMA").map(\.id) == ["1"])
check("matches path", SelectionLogic.filter(items, query: "node_modules").map(\.id) == ["2"])
check("matches vendor", SelectionLogic.filter(items, query: "hugging").map(\.id) == ["3"])
check("no match", SelectionLogic.filter(items, query: "zzz").isEmpty)

print("report")
let report = ScanReport(access: nil, sessionId: "s", scannedAt: "t", scope: .all, roots: [],
                         items: [item("1", .ai, 2, sel: true), item("2", .projects, 3),
                                 item("3", .devTools, 4, sel: true)],
                         totalBytes: 9, totalMb: 9, globalBytes: 6, projectBytes: 3,
                         defaultSelectedBytes: 6, skipped: [], warnings: [])
let trimmed = SelectionLogic.report(report, removing: ["2"])
check("drops removed item", trimmed.items.count == 2)
check("recomputes total", trimmed.totalBytes == 6 * 1_048_576)
check("recomputes project bytes", trimmed.projectBytes == 0)
check("keeps global bytes", trimmed.globalBytes == 6 * 1_048_576)
check("recomputes default-selected bytes", trimmed.defaultSelectedBytes == 6 * 1_048_576)

print(failures == 0 ? "ALL PASS" : "\(failures) FAILURES")
exit(failures == 0 ? 0 : 1)
