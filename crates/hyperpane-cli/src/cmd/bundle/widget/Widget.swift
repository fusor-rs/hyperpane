import SwiftUI
import WidgetKit

/// What the page last wrote with `widget.update`.
struct Document: Decodable {
    let title: String
    let body: String
}

struct Entry: TimelineEntry {
    let date: Date
    let document: Document
}

/// The name `ios.widget` declares, which the CLI writes into this extension's Info.plist.
let widgetName = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? ""

/// The document in the App Group's defaults; the widget's name until the page writes one.
func entry() -> Entry {
    let json = UserDefaults(suiteName: "{{app_group}}")?.string(forKey: "{{document_key}}")
    let document = json.flatMap { try? JSONDecoder().decode(Document.self, from: Data($0.utf8)) }
    return Entry(date: .now, document: document ?? Document(title: widgetName, body: ""))
}

struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> Entry {
        entry()
    }

    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        completion(entry())
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [entry()], policy: .never))
    }
}

@main
struct HyperpaneWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "HyperpaneWidget", provider: Provider()) { entry in
            VStack(alignment: .leading) {
                Text(entry.document.title).font(.headline)
                Text(entry.document.body).font(.body)
            }
            .containerBackground(.fill.tertiary, for: .widget)
        }
        .configurationDisplayName(widgetName)
        .supportedFamilies([.systemSmall])
    }
}
