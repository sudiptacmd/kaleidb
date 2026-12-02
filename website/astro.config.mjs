import { defineConfig } from 'astro/config';
import sitemap from '@astrojs/sitemap';

export default defineConfig({
  site: 'https://sudiptacmd.github.io',
  base: '/kaleidb',
  trailingSlash: 'always',
  output: 'static',
  build: { format: 'directory', inlineStylesheets: 'always' },
  compressHTML: true,
  prefetch: false,
  integrations: [
    sitemap({
      // The demo app itself is noindex; the wrapper page /demo/ is the indexed one.
      filter: (page) => !page.includes('/demo/app') && !page.includes('/404'),
      serialize(item) {
        const u = item.url.replace('https://sudiptacmd.github.io/kaleidb', '');
        item.lastmod = new Date().toISOString();
        item.changefreq = u === '/' || u === '/changelog/' ? 'weekly' : 'monthly';
        item.priority = u === '/' ? 1.0 : ['/download/', '/demo/', '/features/', '/mcp/'].includes(u) ? 0.9 : 0.7;
        return item;
      },
    }),
  ],
  image: { service: { entrypoint: 'astro/assets/services/sharp' } },
});
