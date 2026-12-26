ObjC.import("Foundation")
function run(argv) {
    const data = $.NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile
    const args = JSON.parse(ObjC.unwrap($.NSString.alloc.initWithDataEncoding(data, $.NSUTF8StringEncoding)))
    const id = argv[0], browser = Application(id), safari = id === "com.apple.Safari"
    if (args.length) {
        if (!browser.running()) browser.launch()
        if (safari) {
            const before = browser.windows.id()
            const doc = browser.Document({url: args.shift()})
            browser.documents.push(doc)
            const created = browser.windows.id().filter(id => !before.includes(id))
            if (created.length !== 1) throw Error("window")
            const win = browser.windows.byId(created[0])
            for (const url of args) win.tabs.push(browser.Tab({url}))
        } else {
            const win = browser.Window({mode: "normal"})
            browser.windows.push(win)
            win.tabs[0].url = args.shift()
            for (const url of args) win.tabs.push(browser.Tab({url}))
        }
        return "[]"
    }
    if (!browser.running()) return "[]"
    const rows = []
    for (const item of browser.windows()) {
        const win = browser.windows.byId(item.id())
        // Never infer privacy from a localised title or the absence of a property.
        if (safari ? win.privateBrowsing() !== false : win.mode() !== "normal") continue
        for (const tab of win.tabs()) {
            rows.push({mode:"normal", title:safari ? tab.name() : tab.title(), url:tab.url()})
        }
    }
    return JSON.stringify(rows)
}
