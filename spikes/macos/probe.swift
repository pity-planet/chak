// Stage 00 API probe. Read-only: no permission prompts, no input events, no window moves, no value changes.
// Prints capability facts only (no window titles, file names or app names).
import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CoreAudio
import IOKit
import IOKit.graphics
import IOKit.ps

func line(_ k: String, _ v: Any) { print("\(k): \(v)") }

line("ax_trusted", AXIsProcessTrusted())
line("listen_event_access", CGPreflightListenEventAccess())
line("post_event_access", CGPreflightPostEventAccess())
line("screen_capture_access", CGPreflightScreenCaptureAccess())
line("secure_input", IsSecureEventInputEnabled())

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
for (i, s) in NSScreen.screens.enumerated() {
    let id = s.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as! CGDirectDisplayID
    line("screen\(i)", "frame=\(s.frame) visible=\(s.visibleFrame) scale=\(s.backingScaleFactor) builtin=\(CGDisplayIsBuiltin(id) != 0) hz=\(s.maximumFramesPerSecond)")
}

// Window enumeration (geometry only)
let wins = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
line("onscreen_windows_layer0", wins.filter { ($0[kCGWindowLayer as String] as? Int) == 0 }.count)

// CoreAudio volume readback
func addr(_ s: AudioObjectPropertySelector, _ scope: AudioObjectPropertyScope) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress(mSelector: s, mScope: scope, mElement: kAudioObjectPropertyElementMain)
}
var dev = AudioDeviceID(0); var size = UInt32(MemoryLayout<AudioDeviceID>.size)
var a = addr(kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal)
line("audio_default_device_status", AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &a, 0, nil, &size, &dev))
for (n, sel) in [("virtual_main_volume", AudioObjectPropertySelector(0x766d7663)), ("mute", kAudioDevicePropertyMute)] { // 'vmvc'
    var p = addr(sel, kAudioDevicePropertyScopeOutput)
    var settable = DarwinBoolean(false)
    let has = AudioObjectHasProperty(dev, &p)
    if has { AudioObjectIsPropertySettable(dev, &p, &settable) }
    var f: Float32 = -1; var u: UInt32 = 99; var st: OSStatus
    if n == "mute" { var s = UInt32(4); st = AudioObjectGetPropertyData(dev, &p, 0, nil, &s, &u) }
    else { var s = UInt32(4); st = AudioObjectGetPropertyData(dev, &p, 0, nil, &s, &f) }
    line("audio_\(n)", "has=\(has) settable=\(settable) status=\(st) value=\(n == "mute" ? String(u) : String(f))")
}

// Brightness through the public IOKit call only
var it: io_iterator_t = 0
IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IODisplayConnect"), &it)
var count = 0
while case let s = IOIteratorNext(it), s != 0 {
    count += 1
    var b: Float = -1
    let r = IODisplayGetFloatParameter(s, 0, kIODisplayBrightnessKey as CFString, &b)
    line("iodisplay_brightness", "result=\(r) value=\(b)")
    IOObjectRelease(s)
}
line("iodisplay_services", count)

// Battery
let blob = IOPSCopyPowerSourcesInfo().takeRetainedValue()
line("power_sources", (IOPSCopyPowerSourcesList(blob).takeRetainedValue() as [CFTypeRef]).count)

// Non-activating panel: does showing it leave the frontmost app alone?
let before = NSWorkspace.shared.frontmostApplication?.processIdentifier
let vf = NSScreen.main!.visibleFrame
let panel = NSPanel(contentRect: NSRect(x: vf.maxX - 200, y: vf.midY - 60, width: 190, height: 120),
                    styleMask: [.nonactivatingPanel, .titled, .fullSizeContentView], backing: .buffered, defer: false)
panel.title = "spike"
panel.level = .floating
panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
panel.hidesOnDeactivate = false
let t0 = CFAbsoluteTimeGetCurrent()
panel.orderFrontRegardless()
panel.displayIfNeeded()
line("panel_order_front_ms", (CFAbsoluteTimeGetCurrent() - t0) * 1000)
RunLoop.main.run(until: Date().addingTimeInterval(0.4))
line("panel_visible", panel.isVisible)
line("frontmost_unchanged", NSWorkspace.shared.frontmostApplication?.processIdentifier == before)
panel.orderOut(nil)

// Global hotkey registration and release (Alt+Shift+O / Space), no handler installed
for (n, code) in [("opt_shift_space", kVK_Space), ("opt_shift_O", kVK_ANSI_O), ("opt_shift_D", kVK_ANSI_D), ("opt_shift_F", kVK_ANSI_F),
                  ("opt_shift_left", kVK_LeftArrow), ("opt_shift_right", kVK_RightArrow), ("opt_shift_R", kVK_ANSI_R), ("opt_shift_P", kVK_ANSI_P)] {
    var ref: EventHotKeyRef?
    let st = RegisterEventHotKey(UInt32(code), UInt32(optionKey | shiftKey), EventHotKeyID(signature: 0x4f4c5331, id: UInt32(code)), GetApplicationEventTarget(), 0, &ref)
    var un: OSStatus = -1
    if let ref { un = UnregisterEventHotKey(ref) }
    line("hotkey_\(n)", "register=\(st) unregister=\(un)")
}
