// swift-tools-version: 6.2
import PackageDescription

// The core is Rust: scripts/build-core.sh makes build/lib/libgba.a first
// (scripts/build-app.sh does everything).
let package = Package(
    name: "MacGba",
    platforms: [.macOS(.v26)],
    products: [
        .executable(name: "macgba-mcp", targets: ["macgba-mcp"]),
        .executable(name: "MacGba", targets: ["MacGba"]),
    ],
    dependencies: [
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0"),
    ],
    targets: [
        .systemLibrary(name: "CGba", path: "ffi/include"),
        .target(name: "GbaKit", dependencies: ["CGba"], path: "Apps/GbaKit",
                linkerSettings: [.unsafeFlags(["-L\(Context.packageDirectory)/build/lib"])]),
        .target(name: "GbaAgent", dependencies: ["GbaKit"], path: "Tools/GbaAgent"),
        .executableTarget(name: "macgba-mcp", dependencies: ["GbaAgent"], path: "Tools/macgba-mcp"),
        .executableTarget(
            name: "MacGba",
            dependencies: ["GbaKit", "GbaAgent", .product(name: "Sparkle", package: "Sparkle")],
            path: "Apps/MacGba",
            exclude: ["Info.plist", "Resources"],
            // Sparkle.framework is embedded in Contents/Frameworks.
            linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
        ),
        .testTarget(name: "GbaAgentTests", dependencies: ["GbaAgent"], path: "Tests/GbaAgentTests"),
    ],
    swiftLanguageModes: [.v5]
)
