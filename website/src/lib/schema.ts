import { ORIGIN, REPO, RELEASES, AUTHOR, NAME, DESCRIPTION, VERSION, RELEASE_DATE, abs, type QA } from '../data/site';

export const ids = {
  org: `${ORIGIN}/#author`,
  site: `${ORIGIN}/#website`,
  app: `${ORIGIN}/#software`,
};
const SHOT = `${ORIGIN}/img/kaleidb-table-grid.webp`;

export const person = {
  '@type': 'Person',
  '@id': ids.org,
  name: AUTHOR.name,
  url: AUTHOR.url,
  sameAs: [AUTHOR.url],
};

export const website = {
  '@type': 'WebSite',
  '@id': ids.site,
  url: `${ORIGIN}/`,
  name: NAME,
  description: DESCRIPTION,
  inLanguage: 'en',
  publisher: { '@id': ids.org },
};

export const software = (extra: Record<string, unknown> = {}) => ({
  '@type': 'SoftwareApplication',
  '@id': ids.app,
  name: NAME,
  alternateName: ['Kaleidb database viewer', 'Kaleidb DB'],
  description: DESCRIPTION,
  applicationCategory: 'DeveloperApplication',
  applicationSubCategory: 'Database client',
  operatingSystem: 'Windows, macOS, Linux',
  softwareVersion: VERSION,
  datePublished: RELEASE_DATE,
  releaseNotes: abs('/changelog/'),
  url: `${ORIGIN}/`,
  downloadUrl: RELEASES,
  installUrl: abs('/download/'),
  screenshot: SHOT,
  image: `${ORIGIN}/social-preview.jpg`,
  license: 'https://www.apache.org/licenses/LICENSE-2.0',
  isAccessibleForFree: true,
  offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD', availability: 'https://schema.org/InStock' },
  author: { '@id': ids.org },
  creator: { '@id': ids.org },
  codeRepository: REPO,
  sameAs: [REPO, AUTHOR.url],
  featureList: [
    'Connects to PostgreSQL, MySQL, MariaDB, SQLite, MongoDB, Redis, Qdrant and Chroma',
    'Virtualized data grid with inline editing and a pending-changes SQL tray',
    'Query editor with schema-aware autocomplete, EXPLAIN, history and saved queries',
    'Visual query builder, ER diagrams, charts and dashboards',
    'Built-in MCP server for AI agents with per-connection access control',
    'Read-only production mode and destructive-query confirmation',
  ],
  ...extra,
});

export const breadcrumbs = (trail: { name: string; path: string }[]) => ({
  '@type': 'BreadcrumbList',
  itemListElement: [{ name: NAME, path: '/' }, ...trail].map((c, i) => ({ '@type': 'ListItem', position: i + 1, name: c.name, item: abs(c.path) })),
});

export const faqPage = (items: QA[]) => ({
  '@type': 'FAQPage',
  mainEntity: items.map((f) => ({ '@type': 'Question', name: f.q, acceptedAnswer: { '@type': 'Answer', text: f.a } })),
});

export const howTo = (name: string, description: string, steps: { name: string; text: string }[], tools: string[] = []) => ({
  '@type': 'HowTo',
  name,
  description,
  totalTime: 'PT5M',
  tool: tools.map((t) => ({ '@type': 'HowToTool', name: t })),
  step: steps.map((s, i) => ({ '@type': 'HowToStep', position: i + 1, name: s.name, text: s.text })),
});

export const webPage = (path: string, name: string, description: string, type = 'WebPage', extra: Record<string, unknown> = {}) => ({
  '@type': type,
  '@id': `${abs(path)}#webpage`,
  url: abs(path),
  name,
  description,
  inLanguage: 'en',
  isPartOf: { '@id': ids.site },
  about: { '@id': ids.app },
  dateModified: new Date().toISOString().slice(0, 10),
  ...extra,
});
