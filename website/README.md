# shotlet.net

The website of Shotlet: static pages built with [Astro](https://astro.build), and the guide from `book/` under `/guide/`.
Colors, icons, themes and the logo come from the app's own files, so they never have to be copied.

Needs [Bun](https://bun.sh) and, for the guide, [mdBook](https://rust-lang.github.io/mdBook/).

```sh
bun install
bun run dev          # local preview, without the guide
bun run build        # writes dist/
bun run build:guide  # adds dist/guide/, run it after the build
```

Cloudflare delivers `dist/` as static files: `wrangler.jsonc` names the project and domain, `public/_headers` sets caching and security headers.
The workflow `Website` builds every change and publishes `main`. It needs the repository variable `CLOUDFLARE_ACCOUNT_ID`
and the secret `CLOUDFLARE_API_TOKEN` (template "Edit Cloudflare Workers"); without the variable it only builds.

- `src/pages/index.astro`: texts and download links
- `src/scripts/demo.ts`: the capture demo; it draws only after input
- `public/social.png`: preview picture for links, 1200×630
