// Films only the named apps and its own caption bar; everything else on the screen stays out of the picture.
// usage: recorder <out.mp4> <seconds> <captions.txt> <bundle id>...   (captions.txt: the last line is shown)
import AppKit
import ScreenCaptureKit

final class Recorder: NSObject, NSApplicationDelegate, SCRecordingOutputDelegate, SCStreamDelegate {
    let a = CommandLine.arguments
    var stream: SCStream?
    var bar: NSPanel!
    let label = NSTextField(labelWithString: "")

    func applicationDidFinishLaunching(_: Notification) {
        let s = NSScreen.screens[0].frame
        bar = NSPanel(contentRect: NSRect(x: s.midX - 330, y: 26, width: 660, height: 46), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        bar.level = .screenSaver
        bar.isOpaque = false
        bar.backgroundColor = .clear
        bar.ignoresMouseEvents = true
        let box = NSView(frame: NSRect(x: 0, y: 0, width: 660, height: 46))
        box.wantsLayer = true
        box.layer?.backgroundColor = NSColor(white: 0.07, alpha: 0.92).cgColor
        box.layer?.cornerRadius = 14
        label.font = .systemFont(ofSize: 18, weight: .medium)
        label.textColor = .white
        label.alignment = .center
        label.frame = NSRect(x: 16, y: 10, width: 628, height: 26)
        box.addSubview(label)
        bar.contentView = box
        bar.orderFrontRegardless()
        Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { _ in
            let text = (try? String(contentsOfFile: self.a[3], encoding: .utf8)) ?? ""
            let last = text.split(separator: "\n").last.map(String.init) ?? ""
            if last == "END" { self.finish() } else if self.label.stringValue != last { self.label.stringValue = last }
        }
        Task { @MainActor in
            do { try await self.start() } catch { FileHandle.standardError.write("recorder: \(error)\n".data(using: .utf8)!); exit(1) }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + Double(a[2])!) { self.finish() }
    }
    @MainActor func start() async throws {
        let all = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        let me = getpid(), wanted = Set(a.dropFirst(4))
        let apps = all.applications.filter { $0.processID == me || wanted.contains($0.bundleIdentifier) || wanted.contains(String($0.processID)) }
        let display = all.displays[0]
        let filter = SCContentFilter(display: display, including: apps, exceptingWindows: [])
        let c = SCStreamConfiguration()
        c.width = display.width * 3 / 2
        c.height = display.height * 3 / 2
        c.minimumFrameInterval = CMTime(value: 1, timescale: 60)
        c.showsCursor = true
        c.capturesAudio = false
        let s = SCStream(filter: filter, configuration: c, delegate: self)
        let r = SCRecordingOutputConfiguration()
        r.outputURL = URL(fileURLWithPath: a[1])
        r.outputFileType = .mp4
        r.videoCodecType = .h264
        try s.addRecordingOutput(SCRecordingOutput(configuration: r, delegate: self))
        try await s.startCapture()
        stream = s
        try "on".write(toFile: a[3] + ".on", atomically: true, encoding: .utf8)
    }
    var ending = false
    func finish() {
        if ending { return }
        ending = true
        Task { @MainActor in
            try? await self.stream?.stopCapture()
            try? await Task.sleep(nanoseconds: 800_000_000)
            exit(0)
        }
    }
    func stream(_: SCStream, didStopWithError error: Error) { FileHandle.standardError.write("stopped: \(error)\n".data(using: .utf8)!) }
}
let app = NSApplication.shared
let delegate = Recorder()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
