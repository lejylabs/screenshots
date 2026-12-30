import { defineConfig } from "astro/config";

export default defineConfig({
  site: "https://shotlet.net",
  // Shortening the HTML swallowed the space between a line break and a link.
  compressHTML: false,
  // One small page: its styles travel inside the HTML and save a request.
  // "file": /imprint works without a redirect to /imprint/.
  build: { inlineStylesheets: "always", format: "file" },
  vite: {
    // No scripts inside the HTML, so that the server can forbid them (see public/_headers).
    build: { assetsInlineLimit: 0 },
    // Logo, icons and themes come from the repository, one level up.
    server: { fs: { allow: [".."] } },
  },
});
