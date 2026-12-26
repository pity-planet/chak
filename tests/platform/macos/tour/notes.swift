// An ordinary app of its own for the film: two windows with made-up content.
import AppKit
final class Notes: NSObject, NSApplicationDelegate {
    var windows: [NSWindow] = []
    func applicationDidFinishLaunching(_: Notification) {
        let texts = [
            ("가상 원고", NSRect(x: 150, y: 170, width: 760, height: 520), "가을 여행 기록\n\n첫째 날. 이른 기차를 탔다. 창밖으로 들판이 천천히 밝아 왔다.\n\n둘째 날. 바닷가 마을에서 하루를 보냈다. 시장에서 귤을 샀다.\n\n셋째 날. 비가 와서 책을 읽었다."),
            ("가상 자료", NSRect(x: 420, y: 220, width: 430, height: 420), "참고할 것\n\n· 기차 시간표\n· 숙소 연락처\n· 우산\n· 필름 두 통\n\n여기에 바로 적을 수 있다."),
        ]
        for (title, rect, text) in texts.reversed() {
            let w = NSWindow(contentRect: rect, styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
            w.title = title
            w.isReleasedWhenClosed = false
            w.isRestorable = false
            let scroll = NSTextView.scrollableTextView()
            let view = scroll.documentView as! NSTextView
            view.string = text
            view.font = .systemFont(ofSize: 17)
            view.textContainerInset = NSSize(width: 26, height: 24)
            w.contentView = scroll
            w.makeKeyAndOrderFront(nil)
            windows.append(w)
        }
        NSApp.activate(ignoringOtherApps: true)
        Timer.scheduledTimer(withTimeInterval: 400, repeats: false) { _ in NSApp.terminate(nil) }
    }
}
let app = NSApplication.shared
let delegate = Notes()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
