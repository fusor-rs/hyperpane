import WidgetKit

/// The host calls this through dlsym: WidgetKit has no Objective-C interface.
@_cdecl("hyperpane_widget_reload")
public func hyperpaneWidgetReload() {
    WidgetCenter.shared.reloadAllTimelines()
}
