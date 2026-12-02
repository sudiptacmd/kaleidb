import rss from '@astrojs/rss';
import { RELEASES_LOG } from '../data/changelog';
import { ORIGIN, abs } from '../data/site';
export function GET() {
  return rss({
    title: 'Kaleidb changelog',
    description: 'Release notes for Kaleidb, the free open-source database viewer.',
    site: `${ORIGIN}/`,
    items: RELEASES_LOG.map((r) => ({
      title: r.title, pubDate: new Date(r.date), link: abs('/changelog/') + `#v${r.version}`,
      description: r.summary, content: `<ul>${r.items.map((i) => `<li>${i}</li>`).join('')}</ul>`,
    })),
    customData: '<language>en</language>',
  });
}
