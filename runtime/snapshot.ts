// Runs a built Storybook (or app) bundle against happy-dom and writes one JSON
// line per rendered state: { id, title, name, source, html, css, status, note }.
// No browser and no network: requests outside the build directory are refused.
import { GlobalRegistrator } from '@happy-dom/global-registrator';
import { Element as DomElement, HTMLInputElement as Input, HTMLSerializer, HTMLTextAreaElement as TextArea, type Node as DomNode } from 'happy-dom';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

type Entry = { id: string; title: string; name: string; importPath?: string; type?: string };
type Job = { root: string; mode: 'storybook' | 'app'; entries: Entry[]; widths: number[]; height: number; dark: boolean; timeoutMs: number };

const job: Job = JSON.parse(readFileSync(0, 'utf8'));
const root = resolve(job.root);
const write = process.stdout.write.bind(process.stdout);
const emit = (value: unknown) => new Promise<void>((done) => write(JSON.stringify(value) + '\n', () => done()));
for (const level of ['log', 'info', 'debug', 'warn', 'error', 'group', 'groupEnd', 'groupCollapsed', 'trace', 'table'] as const)
	console[level] = process.env.TOGI_DEBUG ? (...args) => void process.stderr.write(`[${level}] ${args.map((a) => a?.stack ?? String(a)).join(' ').slice(0, 800)}\n`) : () => {};
process.on('uncaughtException', (error) => console.error('uncaught', error));
process.on('unhandledRejection', (error) => console.error('unhandled', error));

const first = job.entries[0]!;
// Prerendered builds have a file per route; single-page apps only have index.html.
const route = first.id.replace(/^\/|\/$/g, '');
const candidates = job.mode === 'storybook' ? ['iframe.html'] : [`${route}.html`, `${route}/index.html`, 'index.html'];
const pageName = candidates.find((name) => existsSync(join(root, name)))!;
const page = readFileSync(join(root, pageName), 'utf8');
const ORIGIN = 'http://togi.invalid';
const refuse = (window: any) => new window.Response('', { status: 503, statusText: 'togi: network access is disabled' });
// happy-dom swaps in only some of the stream classes, and halves of two
// implementations cannot be piped together.
const streams = { ReadableStream, WritableStream, TransformStream, TextEncoderStream, TextDecoderStream };
GlobalRegistrator.register({
	url: job.mode === 'storybook' ? `${ORIGIN}/iframe.html?id=${first.id}&viewMode=story` : ORIGIN + first.id,
	width: job.widths[0],
	height: job.height,
	settings: {
		disableCSSFileLoading: true,
		disableJavaScriptFileLoading: true,
		disableIframePageLoading: true,
		handleDisabledFileLoadingAsSuccess: true,
		// Covers XMLHttpRequest and any fetch taken from the window itself.
		fetch: {
			interceptor: {
				beforeAsyncRequest: async ({ window }: any) => refuse(window),
				beforeSyncRequest: ({ request, window }: any) => ({ status: 503, statusText: '', ok: false, url: request.url, redirected: false, headers: new window.Headers(), body: null }),
			},
		},
		device: { prefersColorScheme: job.dark ? 'dark' : 'light' },
	} as never,
});

Object.assign(globalThis, streams);

// A relative URL starts from the page's own file. Single-page apps serve that
// file for every route, so the site root is tried as well.
const fileFor = (url: string) => {
	for (const base of [`${ORIGIN}/${pageName}`, `${ORIGIN}/`]) {
		const file = resolve(root, '.' + decodeURIComponent(new URL(url, base).pathname));
		if (file.startsWith(root + '/') && existsSync(file) && statSync(file).isFile()) return file;
	}
	return null;
};
// Chunks import each other from the site root, which is the build directory here.
Bun.plugin({
	name: 'site-root',
	setup(build) {
		build.onResolve({ filter: /^\// }, ({ path }) => {
			const file = path.startsWith(root + '/') ? null : fileFor(path);
			return file ? { path: file } : undefined;
		});
	},
});
globalThis.fetch = (async (input: string | URL | Request) => {
	const url = String(input instanceof Request ? input.url : input);
	const file = url.startsWith('file:') ? null : fileFor(url);
	if (!file) throw new TypeError('togi: network access is disabled');
	return new Response(readFileSync(file));
}) as typeof fetch;
class DeadSocket extends EventTarget {
	readyState = 0;
	close() {}
	send() {}
}
Object.assign(globalThis, { WebSocket: DeadSocket, EventSource: DeadSocket });

// Bundlers wait for a stylesheet's load event before running a lazy chunk, and
// nothing loads here, so report every link and script as loaded once inserted.
const append = Node.prototype.appendChild;
Node.prototype.appendChild = function (this: Node, child: any) {
	const result = append.call(this, child);
	if (child?.tagName === 'LINK') setTimeout(() => child.dispatchEvent(new Event('load')), 0);
	return result;
} as typeof append;

// Drawing calls paint nothing. Estimate text by display cells, not UTF-16
// units: a full-width character needs about twice the space of Latin text.
const pen: any = new Proxy(function () {}, {
	get: (_, key) => (key === 'measureText' ? (text: string) => ({ width: Bun.stringWidth(String(text)) * 7 }) : key === Symbol.toPrimitive ? () => 0 : pen),
	set: () => true,
	apply: () => pen,
});
HTMLCanvasElement.prototype.getContext = (() => pen) as never;
HTMLCanvasElement.prototype.toDataURL = () => 'data:image/gif;base64,R0lGODlhAQABAAAAACw=';
// Fonts load during layout, long after scripts ran, so report them as ready.
if (!document.fonts) {
	const fonts = Object.assign(new EventTarget(), { status: 'loaded', load: async () => [], check: () => true, add: () => {}, delete: () => false, forEach: () => {} });
	Object.defineProperty(document, 'fonts', { value: Object.assign(fonts, { ready: Promise.resolve(fonts) }) });
}

const parsed = new DOMParser().parseFromString(page, 'text/html');
for (const { name, value } of [...parsed.documentElement.attributes]) document.documentElement.setAttribute(name, value);
for (const { name, value } of [...parsed.body.attributes]) document.body.setAttribute(name, value);
const isModule = (script: Element) => script.getAttribute('type') === 'module';
const isClassic = (script: Element) => ['', 'text/javascript'].includes(script.getAttribute('type') ?? '');
// Data blocks such as JSON stay in the page, because apps read them on start.
const scripts = [...parsed.querySelectorAll('script')].filter((script) => isModule(script) || isClassic(script));
for (const script of scripts) script.remove();
document.head.innerHTML = parsed.head.innerHTML;
document.body.innerHTML = parsed.body.innerHTML;
const problems: string[] = [];
/** A script missing from the build is a gap; one on another host is expected. */
const missing = (src: string) => {
	if (!/^(?:[a-z][a-z\d+.-]*:|\/\/)/i.test(src)) problems.push(`${src} is not in the build`);
};

/** Runs a classic script in the global scope, where its `var`s belong. */
function runClassic(script: Element) {
	const src = script.getAttribute('src');
	const file = src && fileFor(src);
	if (src && !file) return missing(src);
	// Bundler runtimes find their own chunk through the running script element.
	const running = document.createElement('script');
	if (src) running.setAttribute('src', src);
	Object.defineProperty(document, 'currentScript', { value: running, configurable: true });
	try {
		(0, eval)(file ? readFileSync(file, 'utf8') : script.textContent!);
	} catch (error) {
		problems.push(String(error));
	} finally {
		Object.defineProperty(document, 'currentScript', { value: null, configurable: true });
	}
}

/** Runs a module; an inline one goes through a file so its imports resolve. */
async function runModule(script: Element, index: number) {
	const src = script.getAttribute('src');
	if (src) {
		const file = fileFor(src);
		// Storybook's mocker replaces module loading, which Bun already handles.
		if (src.includes('mocker-entry')) return;
		if (!file) return missing(src);
		await import(pathToFileURL(file).href);
		return;
	}
	const code = script.textContent!.replace(/(\bfrom\s*|\bimport\s*\(?\s*)(["'])([^"']+)\2/g, (all, head, _, path) => {
		const file = fileFor(path);
		return file ? head + JSON.stringify(pathToFileURL(file).href) : all;
	});
	const dir = mkdtempSync(join(tmpdir(), 'togi-inline-'));
	try {
		const file = join(dir, `${index}.mjs`);
		writeFileSync(file, code);
		await import(pathToFileURL(file).href);
	} finally {
		rmSync(dir, { recursive: true });
	}
}

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));
const within = async <T>(work: Promise<T>, ms: number, late: T) => Promise.race([work, sleep(ms).then(() => late)]);

/**
 * Waits until the DOM keeps its size for `quiet` ms, or `limit` ms have passed.
 * Polls because happy-dom copies a subtree observer onto every inserted node,
 * which costs more than rendering the story.
 */
async function settle(quiet: number, limit: number) {
	const size = () => document.getElementsByTagName('*').length + (document.body.textContent?.length ?? 0) * 1e6;
	const end = performance.now() + limit;
	for (let last = -1, now = size(); last !== now && performance.now() < end; now = size()) {
		last = now;
		await sleep(quiet);
	}
}

// Use the same serializer as outerHTML, skipping non-content subtrees on
// the way out. Clone only live controls: reflecting values on the page
// itself can fire observers and change what the next viewport renders.
const excluded = new Set(['script', 'style', 'link', 'noscript', 'template']);
class SnapshotHTML extends HTMLSerializer {
	override serializeToString(node: DomNode): string {
		if (node instanceof DomElement) {
			if (excluded.has(node.localName) || node.parentElement?.localName === 'head' ||
				node.id === 'storybook-docs' || node.classList.contains('sb-wrapper')) return '';
			if (node instanceof Input) {
				const copy = node.cloneNode(false);
				if (node.type === 'checkbox' || node.type === 'radio') copy.toggleAttribute('checked', node.checked);
				else copy.setAttribute('value', node.value);
				return super.serializeToString(copy);
			}
			if (node instanceof TextArea) {
				const copy = node.cloneNode(false);
				copy.textContent = node.value;
				return super.serializeToString(copy);
			}
		}
		return super.serializeToString(node);
	}
}

const serializer = new SnapshotHTML();

function capture() {
	const css: { href?: string; text: string }[] = [];
	for (const node of document.querySelectorAll('style, link[rel~="stylesheet"]')) {
		if (node.tagName === 'STYLE') {
			// CSS-in-JS libraries insert rules without touching the text node.
			const sheet = (node as HTMLStyleElement).sheet;
			const text = node.textContent || [...(sheet?.cssRules ?? [])].map((rule) => rule.cssText).join('\n');
			css.push({ text });
		} else {
			const href = node.getAttribute('href') ?? '';
			const file = href.startsWith('file:') ? new URL(href).pathname : fileFor(href);
			if (file && existsSync(file)) css.push({ href: file.slice(root.length), text: '' });
		}
	}
	return { html: serializer.serializeToString(document.documentElement as unknown as DomNode), css };
}

/** Captures the current DOM at every width, resizing the live page in between. */
async function emitAll(base: object) {
	for (const [index, width] of job.widths.entries()) {
		if (index > 0) {
			(window as any).happyDOM.setViewport({ width, height: job.height });
			await settle(40, 300);
		}
		await emit({ ...base, width, ...capture() });
	}
	if (job.widths.length > 1) (window as any).happyDOM.setViewport({ width: job.widths[0], height: job.height });
}

const blank = (entry: Entry) => ({ id: entry.id, title: entry.title, name: entry.name, source: entry.importPath ?? '' });

// Classic scripts run while the page is parsed; deferred ones and modules after.
const later = (script: Element) => isModule(script) || (script.hasAttribute('src') && script.hasAttribute('defer'));
for (const script of scripts.filter((script) => isClassic(script) && !later(script))) runClassic(script);
for (const [index, script] of scripts.filter(later).entries()) {
	if (!isModule(script)) {
		if (isClassic(script)) runClassic(script);
		continue;
	}
	try {
		const ended = await within(runModule(script, index).then(() => true), 20000, false);
		if (!ended) problems.push(`${script.getAttribute('src') ?? 'an inline module'} was still loading after 20s`);
	} catch (error) {
		problems.push(String(error));
	}
}

if (job.mode === 'app') {
	await settle(400, job.timeoutMs);
	await emitAll({ ...blank(first), status: problems.length ? 'script-error' : 'rendered', note: problems[0] ?? '' });
} else {
	const w = window as unknown as Record<string, any>;
	for (let i = 0; i < 100 && !w.__STORYBOOK_ADDONS_CHANNEL__; i++) await sleep(50);
	const channel = w.__STORYBOOK_ADDONS_CHANNEL__;
	let current = '';
	let reason = '';
	let finish: (value: string) => void = () => {};
	const seen = (event: string) => (payload: any) => {
		const id = typeof payload === 'string' ? payload : payload?.storyId;
		if (id && id !== current) return;
		if (event !== 'rendered') reason = String(payload?.message ?? '').split('\n')[0]!.slice(0, 200);
		finish(event);
	};
	channel?.on('storyRendered', seen('rendered'));
	for (const event of ['storyMissing', 'storyErrored', 'storyThrewException']) channel?.on(event, seen('failed'));
	channel?.on('playFunctionThrewException', seen('play-failed'));
	for (const [index, entry] of job.entries.entries()) {
		current = entry.id;
		reason = '';
		const done = new Promise<string>((ok) => (finish = ok));
		if (index > 0) channel?.emit('setCurrentStory', { storyId: entry.id, viewMode: 'story' });
		// The first story can finish before the listeners above exist.
		const ended = setInterval(() => {
			const render = w.__STORYBOOK_PREVIEW__?.currentRender;
			if (render?.id !== entry.id) return;
			if (render.phase === 'finished') finish('rendered');
			if (render.phase === 'errored') finish('play-failed');
		}, 250);
		const status = channel ? await within(done, job.timeoutMs, 'timeout') : 'failed';
		clearInterval(ended);
		// Storybook reports the render before it swaps its placeholder for the story.
		for (let i = 0; i < 100 && document.body.classList.contains('sb-show-preparing-story'); i++) await sleep(20);
		await settle(80, 600);
		await emitAll({ ...blank(entry), status, note: reason || (status === 'failed' ? (document.querySelector('#error-message')?.textContent || problems[0] || '').slice(0, 300) : '') });
	}
}
process.exit(0);
