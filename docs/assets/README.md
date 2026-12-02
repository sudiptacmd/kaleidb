# Marketing assets

Everything here is generated from the real UI (built-in demo backend) and reproducible.

## Files

| Path | What |
|---|---|
| `screenshots/{dark,light}/NN-name.png` | 3200x2000 (1600x1000 @2x) app screenshots, palette-optimized, each under ~600 KB |
| `screenshots/{dark,light}/NN-name.webp` | Same images as WebP (quality 85) for the website |
| `hero-dark.png` / `hero-light.png` (+ `.webp`) | App window in a macOS-style frame on a brand background, 3840x2480 |
| `social-preview.png` | 1280x640 GitHub social preview and OpenGraph image |
| `poster.png` / `poster-dark.webp` | 2400 px wide feature poster (Graphite dark) |

Screenshots: `01-welcome`, `02-table-grid` (row detail drawer), `03-inline-edit-pending` (two edits, Review SQL open), `04-query-editor` (JOIN + GROUP BY with results), `05-chart` (daily_metrics revenue), `06-er-diagram` (orders selected), `07-query-builder` (join + filter, run), `08-mongo-documents` (filtered), `09-redis-key` (zset), `10-vector-map` (point selected, similar results), `11-command-palette`, `12-connection-dialog` (URL autodetect), `13-mcp` (pending approval + config), `14-prod-safety` (prod strip + destructive confirm).

## Regenerate

```bash
cd scripts/screenshots && npm install --no-package-lock   # playwright-core only; uses the cached Chromium in ~/.cache/ms-playwright
node scripts/screenshots/capture.mjs                      # all shots, both themes, optimizes + writes .webp
node scripts/screenshots/capture.mjs --only 03,05 --theme dark   # subset
node scripts/screenshots/capture.mjs --rebuild            # rebuild the app first (a production build is cached in scripts/screenshots/.dist)
node scripts/screenshots/capture.mjs --optimize-only      # re-run PNG optimization + webp only
node scripts/screenshots/render-poster.mjs                # hero, social preview and poster (needs screenshots first)
node scripts/screenshots/render-poster.mjs --only poster
```

Set `CHROME_PATH` to use a different Chromium and `KALEIDB_URL` to capture a running dev server instead of the cached build. The HTML sources live in `design/poster/` (`frame.html` for hero and social, `poster.html` for the poster). Optimization uses pngquant/oxipng when installed, otherwise ImageMagick (`magick`).
