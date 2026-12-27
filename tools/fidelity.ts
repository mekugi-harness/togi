// Compares togi's browserless layout with Chromium on the same DOM snapshots.
// Usage: bun tools/fidelity.ts <dump-dir> <build-dir> [sample]
// Playwright is resolved from the current directory; it is not a dependency.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, extname } from 'node:path';

const [dump, build, sample = '40'] = process.argv.slice(2);
const { chromium } = createRequire(process.cwd() + '/')('playwright');
const names = readdirSync(dump!).filter((name) => name.endsWith('.json')).sort();
const step = Math.max(1, Math.floor(names.length / Number(sample)));
const picked = names.filter((_, i) => i % step === 0);
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ['--hide-scrollbars'] });
const types: Record<string, string> = { '.css': 'text/css', '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.png': 'image/png' };
type Row = { tag: string; class: string; shown: boolean; rect: number[]; borders: number };
const totals = { elements: 0, x: 0, width: 0, height: 0, all: 0, loose: 0, skewed: 0 };
const worst: { name: string; ok: number; first: string }[] = [];

await Promise.all(
	Array.from({ length: 4 }, async (_, lane) => {
		for (const name of picked.filter((_, i) => i % 4 === lane)) {
			const width = Number(/@(\d+)\.json$/.exec(name)![1]);
			const page = await browser.newPage({ viewport: { width, height: 800 }, colorScheme: 'dark' });
			const html = readFileSync(join(dump!, name.replace(/json$/, 'html')), 'utf8');
			await page.route('**/*', (route: any) => {
				const path = decodeURIComponent(new URL(route.request().url()).pathname);
				if (path === '/togi') return route.fulfill({ contentType: 'text/html', body: html });
				const file = join(build!, path);
				if (!existsSync(file) || path === '/') return route.fulfill({ status: 404, body: '' });
				return route.fulfill({ contentType: types[extname(file)] ?? 'application/octet-stream', body: readFileSync(file) });
			});
			await page.goto('http://togi.invalid/togi', { waitUntil: 'load' });
			await page.addStyleTag({ content: '*,*::before,*::after{animation:none!important;transition:none!important}html{scrollbar-gutter:auto!important}' });
			await page.evaluate(() => (document as any).fonts.ready);
			const theirs: Row[] = await page.evaluate(() => {
				const rows: any[] = [];
				const walk = (el: Element) => {
					if (el.tagName === 'HEAD') return;
					const style = getComputedStyle(el);
					const r = el.getBoundingClientRect();
					rows.push({ tag: el.tagName.toLowerCase(), class: el.getAttribute('class') ?? '', rect: [r.x, r.y, r.width, r.height] });
					if (style.display === 'none' || el.tagName.toLowerCase() === 'svg') return;
					for (const child of el.children) walk(child);
				};
				walk(document.documentElement);
				return rows;
			});
			await page.close();
			const ours: Row[] = JSON.parse(readFileSync(join(dump!, name), 'utf8'));
			let good = 0, seen = 0, first = '';
			if (ours.length !== theirs.length || ours.some((row, i) => row.tag !== theirs[i]!.tag)) {
				totals.skewed++;
				continue;
			}
			for (const [i, row] of ours.entries()) {
				if (!row.shown) continue;
				const other = theirs[i]!.rect;
				const near = (k: number) => Math.abs(row.rect[k]! - other[k]!) <= 2;
				seen++;
				totals.x += Number(near(0));
				totals.width += Number(near(2));
				totals.height += Number(near(3));
				// Fallback fonts differ between engines, so also allow text-sized drift.
				const close = (k: number) => Math.abs(row.rect[k]! - other[k]!) <= Math.max(4, 0.1 * other[2]!);
				totals.loose += Number(close(0) && close(2) && close(3));
				if (near(0) && near(2) && near(3)) good++;
				else first ||= `${row.tag}.${row.class.slice(0, 50)} ours ${row.rect.map(Math.round)} chromium ${other.map(Math.round)}`;
			}
			totals.elements += seen;
			totals.all += good;
			worst.push({ name, ok: seen ? good / seen : 1, first });
		}
	}),
);
await browser.close();
const pct = (n: number) => ((100 * n) / totals.elements).toFixed(1) + '%';
console.log(`${picked.length} states, ${totals.elements} elements within 2px: x ${pct(totals.x)}, width ${pct(totals.width)}, height ${pct(totals.height)}, all ${pct(totals.all)}, all within font drift ${pct(totals.loose)}; ${totals.skewed} states not comparable`);
for (const row of worst.sort((a, b) => a.ok - b.ok).slice(0, 12)) if (row.ok < 0.98) console.log(`  ${(100 * row.ok).toFixed(0)}% ${row.name}\n     ${row.first}`);
