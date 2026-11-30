import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig, type Plugin } from "vite";
import mobileTsconfig from "./tsconfig.json";
import webviewSupport from "./src/lib/webview-support.json";

/// Fills the old-WebView check in index.html from webview-support.json.
function webviewSupportHtml(): Plugin {
  return {
    name: "atv-webview-support",
    transformIndexHtml: {
      order: "pre",
      handler: (html) =>
        html
          .replaceAll("__ATV_MIN_WEBVIEW__", String(webviewSupport.minimumChromium))
          .replaceAll("__ATV_WEBVIEW_UPDATE_URL__", JSON.stringify(webviewSupport.updateUrl)),
    },
  };
}

export default defineConfig({
  plugins: [svelte(), webviewSupportHtml()],
  // A string bypasses per-file tsconfig discovery for shared desktop fixtures,
  // which must not require generated desktop SvelteKit files in a mobile build.
  esbuild: { tsconfigRaw: JSON.stringify({ compilerOptions: mobileTsconfig.compilerOptions }) },
  clearScreen: false,
  build: {
    outDir: "build",
    // The oldest Android System WebView the app supports. Builtins above it
    // need a shim in src/lib/webview-compat.ts; older WebViews get the update
    // message in index.html.
    target: `chrome${webviewSupport.minimumChromium}`,
  },
  server: {
    port: 1421,
    strictPort: true,
  },
});
