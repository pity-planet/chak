// No Windows APIs, phone, downloads or package manager. Run with node --test scripts/phone-setup.test.cjs.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { runInNewContext } = require("node:vm");
const { stripTypeScriptTypes } = require("node:module");
const read = (path) => readFileSync(join(__dirname, "..", path), "utf8");
const source = read("apps/desktop-ui/src/settings/PhoneSetup.svelte");
const script = source.split('<script lang="ts">')[1].split("</script>")[0].replace(/^  import .*$/gm, "");

function panel() {
  const state = { apple: "missing", video: "missing", receiver: false, cached: false };
  const actions = [];
  const page = runInNewContext(stripTypeScriptTypes(script) + `
    ({ setup, check, stop, expire() { deadline = 0 }, status() { return { message, waiting, busy } } })
  `, {
    $props: () => ({ paired: false, refresh() {} }),
    $state: Object.assign((v) => v, { raw: (v) => v }),
    onMount() {},
    setTimeout() {},
    clearTimeout() {},
    async call(name, args) {
      if (name === "near.check") return { ...state };
      if (state.reject) throw "closed";
      assert.equal(name, "near.setup");
      actions.push(args.action);
      if (args.action === "launch") state.apple = "running";
    },
  });
  return { page, actions, state };
}

test("inspection is passive and returning from Store only launches an installed app once", async () => {
  const { page, actions, state } = panel();
  await page.check();
  assert.deepEqual(actions, []);
  await page.setup("apple");
  assert.equal(page.status().waiting, "apple");
  state.apple = "closed";
  await Promise.all([page.check(), page.check()]);
  assert.deepEqual(actions, ["apple", "launch"]);
  assert.equal(page.status().waiting, null);
});

test("a Store handoff is not a successful decode", async () => {
  const { page, state, actions } = panel();
  await page.setup("hevc");
  assert.equal(page.status().waiting, "hevc");
  state.video = "ready";
  await page.check();
  assert.equal(page.status().waiting, null);
  assert.deepEqual(actions, ["hevc"]);
});

test("cancellation stops launch, timeout permits retry", async () => {
  const { page, state, actions } = panel();
  await page.setup("apple");
  page.stop();
  state.apple = "closed";
  await page.check();
  assert.deepEqual(actions, ["apple"]);
  await page.setup("hevc");
  page.expire();
  await page.check();
  assert.equal(page.status().waiting, null);
  assert.match(page.status().message, /취소/);
  await page.setup("hevc");
  assert.deepEqual(actions, ["apple", "hevc", "hevc"]);
});

test("a failed graphics check after installation stops the paid flow", async () => {
  const { page, state, actions } = panel();
  state.video = "failed";
  await page.setup("hevc");
  assert.equal(page.status().waiting, null);
  assert.match(page.status().message, /결제/);
  assert.deepEqual(actions, ["hevc"]);
});

test("WinGet and the receiver each need their own click", async () => {
  const { page, state, actions } = panel();
  await page.setup("installer");
  state.winget = true;
  await page.check();
  assert.deepEqual(actions, ["installer"]);
  assert.equal(page.status().waiting, null);
  await page.setup("receiver");
  assert.match(page.status().message, /실행 파일/);
  assert.equal(page.status().waiting, null);
});

test("a failed handoff clears busy and never starts polling", async () => {
  const { page, state, actions } = panel();
  state.reject = true;
  await page.setup("apple");
  assert.equal(page.status().busy, false);
  assert.equal(page.status().waiting, null);
  assert.match(page.status().message, /실패/);
  assert.deepEqual(actions, []);
});

test("a download is checked locally and never invokes a Store action", async () => {
  const { page, state, actions } = panel();
  await page.setup("image");
  assert.match(page.status().message, /불완전/);
  state.cached = true;
  await page.setup("image");
  assert.deepEqual(actions, ["image", "image"]);
  assert.equal(page.status().waiting, null);
});

test("setup commands stay in the settings window", () => {
  const windows = JSON.parse(read("apps/desktop-host/src/windows.json"));
  for (const name of ["near.check", "near.setup"]) {
    assert.deepEqual(Object.keys(windows).filter((w) => windows[w].includes(name)), ["main"]);
  }
});
