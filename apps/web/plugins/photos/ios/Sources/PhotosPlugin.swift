import Tauri
import UIKit

class PhotosPlugin: Plugin {
  @objc public func enable(_ invoke: Invoke) throws {
    PhotosCollector.shared.enable { _ in
      invoke.resolve(PhotosCollector.shared.statusDict())
    }
  }

  @objc public func resume(_ invoke: Invoke) throws {
    PhotosCollector.shared.resume()
    invoke.resolve(PhotosCollector.shared.statusDict())
  }

  @objc public func status(_ invoke: Invoke) throws {
    invoke.resolve(PhotosCollector.shared.statusDict())
  }

  @objc public func collect(_ invoke: Invoke) throws {
    PhotosCollector.shared.collect()
    invoke.resolve(PhotosCollector.shared.statusDict())
  }
}

@_cdecl("init_plugin_photos")
func initPlugin() -> Plugin {
  return PhotosPlugin()
}

/// Run a pass now, for the health plugin's background history window. Does
/// nothing without library access.
@_cdecl("virtues_photos_collect")
public func virtues_photos_collect() {
  PhotosCollector.shared.collect()
}

/// 1 while the last pass left history unsent.
@_cdecl("virtues_photos_history_held")
public func virtues_photos_history_held() -> Int32 {
  PhotosCollector.shared.historyHeld() ? 1 : 0
}
