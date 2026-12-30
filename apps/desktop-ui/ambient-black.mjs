// Run from apps/desktop-ui on Windows with node ambient-black.mjs.
// Render the Svelte component with inline styles and rasterize the local markup offscreen.
// A red parent and a lime marker catch an unpainted or incorrectly positioned control.
import { build } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { render } from "svelte/server";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = mkdtempSync(".black-test-");
try {
  await build({
    configFile: false,
    plugins: [svelte({ compilerOptions: { css: "injected" } })],
    ssr: { noExternal: true },
    build: {
      ssr: "src/look/Tune.svelte",
      outDir: dir,
      rollupOptions: { output: { entryFileNames: "view.mjs" } },
    },
    logLevel: "error",
  });
  const { default: Tune } = await import(pathToFileURL(join(dir, "view.mjs")).href);
  for (const scene of ["glass", "cards", "pixels", "color"]) {
    const s = { prefs: {scene,ground:"dark",words:"none",sound:false,framing:"medium",detail:"fine",hasPhoto:true},cover:null,photo:"data:image/gif;base64,R0lGODlhAQABAIAAAOAAAP///ywAAAAAAQABAAACAUwAOw=="};
    const { body, head } = render(Tune, { props: { s } });
    if (!body.includes("black") || /class="(grain|photo|ribs|lamp)\b|<script/.test(body)) throw Error(scene);
    const css = "html,body{height:100%;width:100%;background:red;margin:0}";
    const marker = '<div style="position:absolute;left:0;top:0;width:5px;height:5px;background:lime"></div>';
    writeFileSync(join(dir, scene + ".html"), "<!doctype html><head><style>" + css + "</style>" + head + "</head><body>" + body + marker + "</body>");
  }
  execFileSync("powershell.exe", ["-NoProfile", "-STA", "-Command", String.raw`
    $ErrorActionPreference = "Stop"
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    foreach ($scene in "glass","cards","pixels","color") {
      $web = [System.Windows.Forms.WebBrowser]::new()
      $image = [System.Drawing.Bitmap]::new(800, 500)
      try {
        $web.Size = $image.Size
        $web.ScrollBarsEnabled = $false
        $web.AllowNavigation = $false
        $web.DocumentText = [IO.File]::ReadAllText((Join-Path $pwd "$scene.html"))
        for ($i = 0; $i -lt 100; $i++) {
          [System.Windows.Forms.Application]::DoEvents()
          if ($web.ReadyState -eq "Complete") { break }
          Start-Sleep -Milliseconds 15
        }
        $web.DrawToBitmap($image, [Drawing.Rectangle]::new(0,0,800,500))
        if ($image.GetPixel(2,2).ToArgb() -ne [Drawing.Color]::Lime.ToArgb()) { throw "Missing marker" }
        foreach ($x in 8,24,400,780) {
          foreach ($y in 12,231,482) {
            if ($image.GetPixel($x,$y).ToArgb() -ne [Drawing.Color]::Black.ToArgb()) {
              throw "$scene at $x,$y is not black"
            }
          }
        }
        Write-Output "$scene - 12 background samples RGB(0,0,0)"
      } finally {
        $web.Dispose()
        $image.Dispose()
      }
    }
  `], { cwd: dir, stdio: "inherit", timeout: 15000 });
} finally {
  rmSync(dir, { recursive: true, force: true });
}
