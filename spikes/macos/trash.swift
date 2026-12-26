// Moves only the file this program created itself in a fresh temp folder to the Trash, then restores it.
import AppKit
import CryptoKit
let fm = FileManager.default
let dir = fm.temporaryDirectory.appendingPathComponent("operating-layer-spike-\(UUID().uuidString)")
try fm.createDirectory(at: dir, withIntermediateDirectories: false)
let f = dir.appendingPathComponent("operating-layer-spike-\(UUID().uuidString).txt")
let data = Data("synthetic 한글 fixture".utf8)
try data.write(to: f, options: .withoutOverwriting)
var out: NSURL?
try fm.trashItem(at: f, resultingItemURL: &out)
print("gone_from_source:", !fm.fileExists(atPath: f.path), "in_trash:", out != nil)
let back = out! as URL
try fm.moveItem(at: back, to: f)
print("restored:", fm.fileExists(atPath: f.path), "same_bytes:", try Data(contentsOf: f) == data)
try fm.removeItem(at: dir)
print("cleaned:", !fm.fileExists(atPath: dir.path))
