import CoreGraphics
import Foundation

let pid = Int(CommandLine.arguments[1])
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
for window in windows {
    if let owner = window[kCGWindowOwnerPID as String] as? Int, owner == pid,
       let layer = window[kCGWindowLayer as String] as? Int, layer == 0,
       let id = window[kCGWindowNumber as String] as? Int, id > 0 {
        print(id)
        break
    }
}
