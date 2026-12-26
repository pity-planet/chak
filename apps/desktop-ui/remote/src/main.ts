import { mount } from "svelte";
import "../../src/app.css";
import "./phone.css";
import { repairQuickClicks } from "../../src/lib/quick-click";
import Phone from "./Phone.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("missing mount point");
document.addEventListener("contextmenu", (e) => { if (!(e.target instanceof HTMLTextAreaElement)) e.preventDefault(); });
const dark = matchMedia("(prefers-color-scheme: dark)");
const theme = () => (document.documentElement.dataset["theme"] = dark.matches ? "dark" : "light");
dark.addEventListener("change", theme);
theme();

repairQuickClicks();

export default mount(Phone, { target });

document.addEventListener("click", (event) => {
  if (!document.hidden && event.isTrusted && event.target instanceof Element && event.target.closest("button:enabled")) {
    navigator.vibrate?.(8);
  }
});
