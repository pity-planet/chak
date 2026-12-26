// Test windows for the window module. "Free" can take any size, "Wide" refuses to go below 700 points.
// Writes its own idea of every window frame to the file given as the first argument, as an independent witness.
import AppKit

final class Fixture: NSObject, NSApplicationDelegate {
    var windows: [NSWindow] = []
    var spares: [NSWindow] = []
    var last = Data()
    var presses = 0
    var fields: [NSTextField] = []
    @objc func pressed() { presses += 1 }
    let out = URL(fileURLWithPath: CommandLine.arguments[1])

    func applicationDidFinishLaunching(_: Notification) {
        for (title, rect, minWidth) in [("Free", NSRect(x: 160, y: 220, width: 520, height: 380), 120.0),
                                        ("Wide", NSRect(x: 420, y: 140, width: 760, height: 420), CommandLine.arguments.contains("--slim") ? 300.0 : 700.0)] {
            let w = NSWindow(contentRect: rect, styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
            w.title = title
            w.isReleasedWhenClosed = false
            w.isRestorable = false
            w.minSize = NSSize(width: minWidth, height: 160)
            let label = NSTextField(labelWithString: "Operating Layer 시험용 창: \(title)")
            label.frame = NSRect(x: 20, y: 20, width: 400, height: 24)
            w.contentView?.addSubview(label)
            let button = NSButton(title: "누르기", target: self, action: #selector(pressed))
            button.frame = NSRect(x: 20, y: 60, width: 120, height: 32)
            w.contentView?.addSubview(button)
            let field = NSTextField(string: "")
            field.frame = NSRect(x: 20, y: 110, width: 200, height: 26)
            w.contentView?.addSubview(field)
            fields.append(field)
            w.makeKeyAndOrderFront(nil)
            windows.append(w)
            if CommandLine.arguments.contains("--single") {
                // Many apps keep a window ready that nobody has ever seen.
                let spare = NSWindow(contentRect: rect, styleMask: [.titled], backing: .buffered, defer: false)
                spare.title = "Spare"
                spare.isReleasedWhenClosed = false
                spares.append(spare)
            }
            // An app with one window is hidden, one with several gets the window tucked away.
            if CommandLine.arguments.contains("--single") { break }
        }
        NSApp.activate(ignoringOtherApps: true)
        Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { _ in self.report() }
        Timer.scheduledTimer(withTimeInterval: 600, repeats: false) { _ in NSApp.terminate(nil) }
    }

    func report() {
        let height = NSScreen.screens[0].frame.height
        let list = windows.map { w -> [String: Any] in
            let f = w.frame
            return ["title": w.title, "x": f.minX, "y": height - f.maxY, "w": f.width, "h": f.height,
                    "minimized": w.isMiniaturized, "visible": w.isVisible, "key": w.isKeyWindow, "presses": presses, "text": fields.first { $0.window === w }?.stringValue ?? ""]
        }
        guard let data = try? JSONSerialization.data(withJSONObject: list, options: [.sortedKeys]), data != last else { return }
        last = data
        try? data.write(to: out, options: .atomic)
    }
}
let app = NSApplication.shared
let delegate = Fixture()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
