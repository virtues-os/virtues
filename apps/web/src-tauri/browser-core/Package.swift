// swift-tools-version:6.0
// The Mac app's web pages (agents/plan/mac-browser-plan.md). Built as a static
// library by ../build.rs and linked into the app; `web_pages.rs` calls it.
import PackageDescription

let package = Package(
    name: "BrowserCore",
    platforms: [.macOS(.v15)],
    products: [
        .library(name: "BrowserCore", type: .static, targets: ["BrowserCore"]),
    ],
    targets: [
        .target(name: "BrowserCore"),
    ]
)
