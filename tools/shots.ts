// Renders each finding's state in Chromium, outlines the element and packs the
// crops into sheets, so findings can be judged against a real browser.
// Usage: bun tools/shots.ts <findings.json> <dump-dir> <build-dir> <out-dir>
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, extname } from 'node:path';

const [report, dump, build, out] = process.argv.slice(2) as [string, string, string, string];
const { chromium } = createRequire(process.cwd() + '/')('playwright');
const findings = JSON.parse(readFileSync(report, 'utf8')).findings as any[];
const only = process.env.RULES?.split(',');
const ids = process.env.IDS?.split(',').map(Number);
const chosen = findings.map((f, id) => ({ ...f, id })).filter((f) => (!only || only.includes(f.rule)) && (!ids || ids.includes(f.id)));
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ['--hide-scrollbars'] });
const types: Record<string, string> = { '.css': 'text/css', '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.png': 'image/png' };
const cells: string[] = [];
const LANES = 4;
await Promise.all(
	Array.from({ length: LANES }, async (_, lane) => {
		for (const [at, f] of chosen.entries()) {
			if (at % LANES !== lane) continue;
			const page = await browser.newPage({ viewport: { width: f.width, height: 800 }, colorScheme: 'dark' });
			const html = readFileSync(join(dump, `${f.state.replaceAll('/', '_')}@${f.width}.html`), 'utf8');
			await page.route('**/*', (route: any) => {
				const path = decodeURIComponent(new URL(route.request().url()).pathname);
				if (path === '/togi') return route.fulfill({ contentType: 'text/html; charset=utf-8', body: html });
				const file = join(build, path);
				if (!existsSync(file) || path === '/') return route.fulfill({ status: 404, body: '' });
				return route.fulfill({ contentType: types[extname(file)] ?? 'application/octet-stream', body: readFileSync(file) });
			});
			await page.goto('http://togi.invalid/togi', { waitUntil: 'load' });
			const box = await page.evaluate(
				({ index, rule }: any) => {
					const all: Element[] = [];
					const walk = (el: Element) => {
						if (el.tagName === 'HEAD') return;
						all.push(el);
						if (getComputedStyle(el).display === 'none' || el.tagName.toLowerCase() === 'svg') return;
						for (const child of el.children) walk(child);
					};
					walk(document.documentElement);
					const el = all[index] as HTMLElement;
					if (!el) return null;
					el.scrollIntoView({ block: 'center' });
					if (rule === 'focus-border') {
						document.documentElement.toggleAttribute('data-keyboard-focus', true);
						el.focus();
					}
					const r = el.getBoundingClientRect();
					// Corner ticks mark the element without covering its edges.
					const mark = document.createElement('div');
					mark.style.cssText = `position:fixed;z-index:2147483647;pointer-events:none;left:${r.x - 3}px;top:${r.y - 3}px;width:${r.width + 6}px;height:${r.height + 6}px;--c:#ff2bd6;background:linear-gradient(var(--c),var(--c)) 0 0/9px 1px,linear-gradient(var(--c),var(--c)) 0 0/1px 9px,linear-gradient(var(--c),var(--c)) 100% 0/9px 1px,linear-gradient(var(--c),var(--c)) 100% 0/1px 9px,linear-gradient(var(--c),var(--c)) 0 100%/9px 1px,linear-gradient(var(--c),var(--c)) 0 100%/1px 9px,linear-gradient(var(--c),var(--c)) 100% 100%/9px 1px,linear-gradient(var(--c),var(--c)) 100% 100%/1px 9px;background-repeat:no-repeat`;
					document.body.append(mark);
					return { x: r.x, y: r.y, w: r.width, h: r.height };
				},
				{ index: f.index, rule: f.rule },
			);
			if (box) {
				const pad = 40;
				const x = Math.max(0, Math.min(box.x - pad, f.width - 100));
				const y = Math.max(0, Math.min(box.y - Number(process.env.ABOVE ?? 60), 700));
				const clip = { x, y, width: Math.max(80, Math.min(f.width - x, box.w + pad * 2, 700)), height: Math.max(60, Math.min(800 - y, box.h + Number(process.env.ABOVE ?? 60) + 50, Number(process.env.TALL ?? 300))) };
				const png = (await page.screenshot({ clip })).toString('base64');
				cells[at] = `<figure><figcaption>#${f.id} <b>${f.rule}</b> x${f.count} ${f.message.replaceAll('<', '&lt;').slice(0, 150)}</figcaption><img src="data:image/png;base64,${png}"></figure>`;
			} else cells[at] = `<figure><figcaption>#${f.id} ${f.rule}: element missing in Chromium</figcaption></figure>`;
			await page.close();
		}
	}),
);
const PER = 12;
for (let i = 0; i < cells.length; i += PER) {
	const page = await browser.newPage({ viewport: { width: 1480, height: 900 } });
	await page.setContent(`<style>body{margin:6px;background:#fff;font:12px/1.3 sans-serif;columns:2;column-gap:8px}figure{margin:0 0 8px;break-inside:avoid;border-top:2px solid #06c}figcaption{padding:2px 0;color:#000}img{display:block;max-width:100%}</style>${cells.slice(i, i + PER).join('')}`);
	writeFileSync(join(out, `sheet-${String(i / PER).padStart(2, '0')}.png`), await page.screenshot({ fullPage: true }));
	await page.close();
}
await browser.close();
console.log(`${cells.length} findings, ${Math.ceil(cells.length / PER)} sheets in ${out}`);
