import Foundation

enum Language: String, CaseIterable, Identifiable {
    case system
    case chineseSimplified = "zh-Hans"
    case english = "en"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: return L("跟随系统")
        case .chineseSimplified: return "简体中文"
        case .english: return "English"
        }
    }
}

enum Localizer {
    static let defaultsKey = "cleanx.language"

    static var language: Language {
        get {
            let raw = UserDefaults.standard.string(forKey: defaultsKey) ?? Language.system.rawValue
            return Language(rawValue: raw) ?? .system
        }
        set {
            UserDefaults.standard.set(newValue.rawValue, forKey: defaultsKey)
            NotificationCenter.default.post(name: .cleanxLanguageChanged, object: nil)
        }
    }

    static var resolvedCode: String {
        switch language {
        case .chineseSimplified: return "zh-Hans"
        case .english: return "en"
        case .system:
            let preferred = Locale.preferredLanguages.first ?? "en"
            return preferred.hasPrefix("zh") ? "zh-Hans" : "en"
        }
    }

    private static let table: [String: [String: String]] = loadTable()

    private static func loadTable() -> [String: [String: String]] {
        guard let url = Bundle.main.url(forResource: "Localization", withExtension: "json"),
              let data = try? Data(contentsOf: url),
              let raw = try? JSONSerialization.jsonObject(with: data) as? [String: [String: String]]
        else {
            return [:]
        }
        return raw
    }

    static func string(_ key: String) -> String {
        table[key]?[resolvedCode] ?? key
    }

    static func format(_ key: String, _ arguments: CVarArg...) -> String {
        String(format: string(key), arguments: arguments)
    }
}

func L(_ key: String) -> String {
    Localizer.string(key)
}

func L(_ key: String, _ arguments: CVarArg...) -> String {
    String(format: Localizer.string(key), arguments: arguments)
}

extension Notification.Name {
    static let cleanxLanguageChanged = Notification.Name("cleanx.language.changed")
}
