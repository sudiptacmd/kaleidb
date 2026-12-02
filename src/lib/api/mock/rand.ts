// Seeded PRNG + word lists used to generate deterministic demo data.

export class Rand {
  private s: number;
  constructor(seed: number) { this.s = seed >>> 0; }
  /** mulberry32 -> [0, 1) */
  next(): number {
    this.s = (this.s + 0x6d2b79f5) >>> 0;
    let t = this.s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }
  /** Inclusive integer range. */
  int(a: number, b: number): number { return a + Math.floor(this.next() * (b - a + 1)); }
  float(a: number, b: number): number { return a + this.next() * (b - a); }
  bool(p = 0.5): boolean { return this.next() < p; }
  pick<T>(arr: readonly T[]): T { return arr[Math.floor(this.next() * arr.length)]; }
  /** Pick from [value, weight] pairs. */
  weighted<T>(pairs: readonly (readonly [T, number])[]): T {
    let total = 0;
    for (const p of pairs) total += p[1];
    let x = this.next() * total;
    for (const p of pairs) { x -= p[1]; if (x < 0) return p[0]; }
    return pairs[pairs.length - 1][0];
  }
  gauss(): number {
    let u = 0, v = 0;
    while (u === 0) u = this.next();
    while (v === 0) v = this.next();
    return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * v);
  }
  hex(n: number): string {
    let o = '';
    for (let i = 0; i < n; i++) o += '0123456789abcdef'[Math.floor(this.next() * 16)];
    return o;
  }
  sample<T>(arr: readonly T[], n: number): T[] {
    const copy = arr.slice();
    const out: T[] = [];
    for (let i = 0; i < n && copy.length; i++) out.push(copy.splice(Math.floor(this.next() * copy.length), 1)[0]);
    return out;
  }
}

export const DAY = 86_400_000;
/** Fixed "now" so generated data is deterministic. */
export const REF_NOW = Date.UTC(2026, 11, 2, 9, 30, 0);

export const iso = (ms: number): string => new Date(ms).toISOString().slice(0, 19) + 'Z';
export const isoDate = (ms: number): string => new Date(ms).toISOString().slice(0, 10);
export const mysqlDate = (ms: number): string => new Date(ms).toISOString().slice(0, 19).replace('T', ' ');

export const FIRST = ['Maya', 'Liam', 'Sofia', 'Noah', 'Aisha', 'Ethan', 'Chloé', 'Mateo', 'Yuki', 'Oliver', 'Priya', 'Lucas', 'Amara', 'Henry', 'Elena',
  'Kenji', 'Zoë', 'Omar', 'Hannah', 'Diego', 'Ingrid', 'Arjun', 'Nora', 'Felix', 'Leila', 'Jack', 'Mei', 'Tomás', 'Grace', 'Ivan', 'Fatima', 'Sam', 'Ana', 'Ravi',
  'Clara', 'Jonas', 'Nia', 'Hugo', 'Sana', 'Marcus', 'Lena', 'Andre', 'Rosa', 'Theo', 'Emi', 'Victor', 'Ada', 'Karim', 'Julia', 'Dev', 'Isla', 'Bruno', 'Wen', 'Paula', 'Seth', 'Amélie', 'Tariq', 'Greta', 'Luca', 'Naomi'];
export const LAST = ['Chen', 'Patel', 'Garcia', 'Nguyen', 'Smith', 'Kim', 'Müller', 'Silva', 'Johnson', 'Rossi', 'Kowalski', 'Haddad', 'Okafor', 'Tanaka', 'Brown',
  'Fernández', 'Lindqvist', 'Singh', 'Dubois', 'Ivanov', 'Williams', 'Martin', 'Costa', 'Ali', 'Jensen', 'Moreau', 'Park', 'Reyes', 'Novak', 'Hughes', 'Abebe',
  'Sato', 'Cohen', 'Bauer', 'Lopez', 'Zhang', 'Walker', 'Mahmoud', 'Larsen', 'Barros', 'Young', 'Shah', 'Eriksson', 'Ortiz', 'Fischer', 'Kaplan', 'Yamamoto', 'Davies', 'Mendes', 'Popov'];
export const COUNTRIES: readonly (readonly [string, number])[] = [['US', 30], ['GB', 9], ['DE', 8], ['FR', 6], ['IN', 9], ['BR', 6], ['CA', 5], ['AU', 4], ['ES', 3],
  ['NL', 3], ['JP', 4], ['SE', 2], ['MX', 3], ['IT', 3], ['PL', 2], ['SG', 2], ['NG', 1], ['KR', 2], ['IE', 1], ['NZ', 1]];
export const COUNTRY_NAMES: Record<string, string> = { US: 'United States', GB: 'United Kingdom', DE: 'Germany', FR: 'France', IN: 'India', BR: 'Brazil', CA: 'Canada',
  AU: 'Australia', ES: 'Spain', NL: 'Netherlands', JP: 'Japan', SE: 'Sweden', MX: 'Mexico', IT: 'Italy', PL: 'Poland', SG: 'Singapore', NG: 'Nigeria', KR: 'South Korea', IE: 'Ireland', NZ: 'New Zealand' };
export const CITIES: Record<string, string[]> = { US: ['Austin', 'Seattle', 'New York', 'Denver', 'Chicago', 'Portland'], GB: ['London', 'Manchester', 'Bristol'], DE: ['Berlin', 'Hamburg', 'Munich'],
  FR: ['Paris', 'Lyon', 'Nantes'], IN: ['Bengaluru', 'Mumbai', 'Pune'], BR: ['São Paulo', 'Recife'], CA: ['Toronto', 'Vancouver'], AU: ['Sydney', 'Melbourne'], ES: ['Madrid', 'Valencia'],
  NL: ['Amsterdam', 'Utrecht'], JP: ['Tokyo', 'Osaka'], SE: ['Stockholm'], MX: ['Mexico City'], IT: ['Milan', 'Rome'], PL: ['Warsaw', 'Kraków'], SG: ['Singapore'], NG: ['Lagos'],
  KR: ['Seoul'], IE: ['Dublin'], NZ: ['Auckland'] };
export const DOMAINS: readonly (readonly [string, number])[] = [['gmail.com', 40], ['outlook.com', 10], ['yahoo.com', 6], ['icloud.com', 6], ['proton.me', 5], ['acme.io', 3],
  ['fastmail.com', 2], ['hey.com', 2], ['northwind.dev', 3], ['globex.com', 3], ['initech.co', 2]];
export const COMPANY_A = ['Blue', 'Rapid', 'Quiet', 'Northern', 'Solar', 'Lunar', 'Iron', 'Golden', 'Swift', 'Bright', 'Hidden', 'Atlas', 'Vector', 'Nimbus', 'Paper', 'Copper'];
export const COMPANY_B = ['Falcon', 'Harbor', 'Forge', 'Labs', 'Works', 'Studio', 'Systems', 'Collective', 'Robotics', 'Analytics', 'Mill', 'Foundry', 'Orchard', 'Signal'];

export function slug(s: string): string {
  return s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '.').replace(/^\.|\.$/g, '');
}

export const money = (n: number): string => n.toFixed(2);

/** Sorted random timestamps skewed towards recent dates (growth curve). */
export function growthTimes(r: Rand, n: number, from: number, to: number, skew = 0.65): number[] {
  const out: number[] = new Array(n);
  for (let i = 0; i < n; i++) out[i] = Math.floor(from + (to - from) * Math.pow(r.next(), skew));
  return out.sort((a, b) => a - b);
}

export function objectId(ms: number, counter: number, r: Rand): string {
  return Math.floor(ms / 1000).toString(16).padStart(8, '0') + r.hex(10) + (counter & 0xffffff).toString(16).padStart(6, '0');
}
