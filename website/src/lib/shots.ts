import type { ImageMetadata } from 'astro';
import { getImage } from 'astro:assets';

type Mod = { default: ImageMetadata };
const shotMods = import.meta.glob<Mod>('/src/assets/shots/*/*.webp', { eager: true });
const rootMods = import.meta.glob<Mod>('/src/assets/*.png', { eager: true });

export type Theme = 'dark' | 'light';
export const shotMeta = (name: string, theme: Theme): ImageMetadata | undefined => {
  if (name === 'hero' || name === 'poster') {
    const key = name === 'poster' ? '/src/assets/poster.png' : `/src/assets/hero-${theme}.png`;
    return rootMods[key]?.default;
  }
  return (shotMods[`/src/assets/shots/${theme}/${name}.webp`] ?? shotMods[`/src/assets/shots/dark/${name}.webp`])?.default;
};

export interface Resolved { src: string; srcset: string; width: number; height: number }

export async function resolve(meta: ImageMetadata | undefined, widths: number[], quality = 80): Promise<Resolved | undefined> {
  if (!meta) return undefined;
  const ws = widths.filter((w) => w <= meta.width);
  if (!ws.length) ws.push(meta.width);
  const imgs = await Promise.all(ws.map((w) => getImage({ src: meta, width: w, format: 'webp', quality })));
  const largest = imgs[imgs.length - 1];
  return {
    src: imgs[Math.min(1, imgs.length - 1)].src,
    srcset: imgs.map((i, n) => `${i.src} ${ws[n]}w`).join(', '),
    width: largest.attributes.width as number,
    height: largest.attributes.height as number,
  };
}
