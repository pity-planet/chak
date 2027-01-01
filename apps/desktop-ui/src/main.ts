import { mount } from "svelte";
import { repairQuickClicks } from "./lib/quick-click";
import { enliven } from "./look/alive";
import { CORNER } from "./look/drop";
import "./app.css";
import "#font.css";

document.documentElement.style.setProperty("--corner", CORNER + "px");
const target = document.getElementById("app");
if (!target) throw new Error("missing mount point");

// This is a desktop window, not a page: no browser menu, no dragging of text or images out of the chrome.
document.addEventListener("contextmenu", (e) => {
  if (!(e.target instanceof HTMLInputElement)) e.preventDefault();
});
repairQuickClicks();
enliven(document.body);
// Styles of all pages share one sheet, so what holds for one page only is bound to its name.
document.documentElement.dataset["page"] = location.hash.slice(1).split("/")[0] || "main";
document.addEventListener("dragstart", (e) => e.preventDefault());

/** Every window reads only the code of its own page. */
const PAGES = {
  slide: () => import("./Slide.svelte"),
  ambient: () => import("./Ambient.svelte"),
  pip: () => import("./Pip.svelte"),
  shelf: () => import("./Shelf.svelte"),
  air: () => import("./Air.svelte"),
  note: () => import("./Note.svelte"),
  rim: () => import("./Rim.svelte"),
  nub: () => import("./Nub.svelte"),
  menu: () => import("./Popup.svelte"),
  greeting: () => import("./Greeting.svelte"),
  hud: () => import("./Hud.svelte"),
  meter: () => import("./Meter.svelte"),
  main: () => import("./App.svelte"),
};
const name = document.documentElement.dataset["page"] ?? "main";
void (name in PAGES ? PAGES[name as keyof typeof PAGES] : PAGES.main)().then((m) => mount(m.default, { target }));
