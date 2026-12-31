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

- `src/texts.ts`: all texts of the start page
- `src/pages/index.astro`: the start page, download links included
- `src/release.ts`: version and news from `book/src/changelog.md`; the workflow passes the version published on GitHub
- `src/scripts/demo.ts`: the capture demo; it draws only after input
- `public/social.png`: preview picture for links, 1200×630

## Pictures of the app

They come from the UI gallery of the app, filled with drawn samples instead of real screenshots. On Windows, in Git Bash.
The gallery opens its own windows for about 20 seconds and leaves your library and settings alone.

```sh
bun scripts/samples.mjs ../target/ui-samples
export UI_GALLERY_PICTURES="$(cygpath -m "$PWD/../target/ui-samples")" UI_GALLERY_THEME=Shotlet
cargo test --locked -p app-ui --lib ui_gallery::gallery -- --ignored --exact
bun scripts/pictures.mjs
```

The last step cuts out what is needed and replaces the pictures in `src/assets/app/` and `book/src/images/`. Look at them
before you commit: its fixed measurements no longer fit once a dialog of the app changes its size.

The animation and the video in the README are drawn by a script. Change its tool bars when those of the app change:

```sh
bun scripts/video.mjs --animation ../.github/media/shotlet.webp
bun scripts/video.mjs <ffmpeg> ../.github/media/shotlet.mp4
```
