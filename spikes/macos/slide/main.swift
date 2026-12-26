// Feasibility: mirror a covered window live, and click and type in it without bringing its app forward.
import AppKit
import ScreenCaptureKit

final class Sink: NSObject, SCStreamOutput {
    var frames = 0; var changed = 0; var last: CMSampleBuffer?
    func stream(_ s: SCStream, didOutputSampleBuffer b: CMSampleBuffer, of t: SCStreamOutputType) { frames += 1; if CMSampleBufferGetImageBuffer(b) != nil { changed += 1; last = b } }
}
let bundle = CommandLine.arguments[1], out = CommandLine.arguments[2], witness = CommandLine.arguments[3]
var log: [String] = []
func note(_ s: String) { log.append(s); try? log.joined(separator: "\n").write(toFile: out, atomically: true, encoding: .utf8) }
func state() -> String { (try? String(contentsOfFile: witness, encoding: .utf8)) ?? "" }
let app = NSApplication.shared; app.setActivationPolicy(.accessory)
Task { @MainActor in
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let w = content.windows.first(where: { $0.owningApplication?.bundleIdentifier == bundle && $0.title == "Free" }) else { note("window not found"); exit(0) }
        let pid = w.owningApplication!.processID
        note("window onscreen=\(w.isOnScreen) frame=\(w.frame) front=\(NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "")")
        let c = SCStreamConfiguration(); c.width = Int(w.frame.width * 2); c.height = Int(w.frame.height * 2); c.minimumFrameInterval = CMTime(value: 1, timescale: 60); c.showsCursor = false
        let stream = SCStream(filter: SCContentFilter(desktopIndependentWindow: w), configuration: c, delegate: nil)
        let sink = Sink(); try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: .global())
        let t = Date(); try await stream.startCapture(); note("started in \(Int(Date().timeIntervalSince(t) * 1000)) ms")
        try await Task.sleep(nanoseconds: 700_000_000)
        note("frames=\(sink.frames) with image=\(sink.changed)")
        // Ways of delivering a click, from plain to thorough.
        func click(_ x: CGFloat, _ fromBottom: CGFloat, way: Int) {
            let p = CGPoint(x: w.frame.minX + x, y: w.frame.maxY - fromBottom)
            let source = way >= 2 ? CGEventSource(stateID: .hidSystemState) : nil
            var steps: [(CGEventType, Double, Int64)] = [(.leftMouseDown, 1, 1), (.leftMouseUp, 0, 1)]
            if way >= 1 { steps.insert((.mouseMoved, 0, 0), at: 0) }
            for (type, pressure, clicks) in steps {
                let e: CGEvent
                if way == 3 {
                    // Built by AppKit with the window number, so the receiver need not guess the window.
                    let kind: NSEvent.EventType = type == .mouseMoved ? .mouseMoved : type == .leftMouseDown ? .leftMouseDown : .leftMouseUp
                    let n = NSEvent.mouseEvent(with: kind, location: NSPoint(x: x, y: fromBottom), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: Int(w.windowID), context: nil, eventNumber: 0, clickCount: Int(clicks), pressure: Float(pressure))!
                    e = n.cgEvent!; e.location = p
                } else {
                    e = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: p, mouseButton: .left)!
                }
                e.setIntegerValueField(.mouseEventClickState, value: clicks); e.setDoubleValueField(.mouseEventPressure, value: pressure)
                e.setIntegerValueField(.mouseEventWindowUnderMousePointer, value: Int64(w.windowID))
                e.setIntegerValueField(.mouseEventWindowUnderMousePointerThatCanHandleThisEvent, value: Int64(w.windowID))
                e.postToPid(pid); usleep(30_000)
            }
        }
        func hit(_ x: CGFloat, _ fromBottom: CGFloat) -> String {
            var element: AXUIElement?
            let p = CGPoint(x: w.frame.minX + x, y: w.frame.maxY - fromBottom)
            let a = AXUIElementCreateApplication(pid)
            guard AXUIElementCopyElementAtPosition(a, Float(p.x), Float(p.y), &element) == .success, let element else { return "no element" }
            var role: CFTypeRef?; AXUIElementCopyAttributeValue(element, kAXRoleAttribute as CFString, &role)
            return "\(role ?? "?" as CFString) press=\(AXUIElementPerformAction(element, kAXPressAction as CFString).rawValue)"
        }
        for way in 0...3 { click(80, 76, way: way); try await Task.sleep(nanoseconds: 250_000_000); click(80, 76, way: way); try await Task.sleep(nanoseconds: 350_000_000); note("way \(way): " + state()) }
        note("ax: " + hit(80, 76)); try await Task.sleep(nanoseconds: 300_000_000); note("after ax " + state())
        try await stream.stopCapture(); note("front=\(NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "")"); exit(0)
        note("before " + state())
        click(80, 76, way: 0); try await Task.sleep(nanoseconds: 400_000_000); note("after click " + state())
        click(100, 122, way: 0); try await Task.sleep(nanoseconds: 300_000_000)
        for ch in "abc가" {
            for down in [true, false] { let e = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down)!; var u = Array(String(ch).utf16); e.keyboardSetUnicodeString(stringLength: u.count, unicodeString: &u); e.postToPid(pid); usleep(15_000) }
        }
        try await Task.sleep(nanoseconds: 500_000_000); note("after typing " + state())
        note("frames=\(sink.changed) front=\(NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? "")")
        if let b = sink.last, let px = CMSampleBufferGetImageBuffer(b) { let rep = NSBitmapImageRep(ciImage: CIImage(cvImageBuffer: px)); try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: out + ".png")) }
        try await stream.stopCapture()
    } catch { note("error \(error)") }
    exit(0)
}
app.run()
