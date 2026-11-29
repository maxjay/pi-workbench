// Markdown, drawn: an agent's reply, a pull request's description, a
// review comment. What was written is made safe before it is put in the
// page. A block of code is set apart, says its language, and has Copy.
// While a reply is still being written it is drawn again at most a few
// times a second, and a block gets its colours only once it is in view.
// Where files can be opened, a file it names opens on a click.

import DOMPurify from 'dompurify';
import { marked } from 'marked';
import { createEffect, onCleanup } from 'solid-js';
import { coloured, colouredBefore, copy } from './code';
import { openUrl } from './open';

/** Opens a file named in what is drawn: its path as written, relative or absolute. */
type OnFile = (path: string) => void;

/**
 * The file a bit of inline code names, or nothing: `src/auth.ts`, `README.md`, `src/auth.ts:42`
 * (the line is left off). It must end the way files do, so a word, a call, a branch like
 * `wb/greeting`, a folder or a URL path like `/login` stays code.
 */
export function fileIn(text: string): string | undefined {
  const path = text.trim().replace(/:\d+(:\d+)?$/, '');
  if (!/^(\.{1,2}\/|\/)?[\w@.+-]+(\/[\w@.+-]+)*$/.test(path) || /^\d/.test(path)) return undefined;
  const parts = path.split('/').filter((part) => part && part !== '.' && part !== '..');
  // Only an ending files have: `os.path` or `user.id` is code.
  const ending = parts
    .at(-1)
    ?.match(/\.(\w+)$/)?.[1]
    ?.toLowerCase();
  const name = parts.at(-1) ?? '';
  return (ending && ENDINGS.has(ending)) || NAMES.has(name) ? path : undefined;
}

/** Files known by a name with no ending. */
const NAMES = new Set(['Makefile', 'Dockerfile', 'Justfile', 'LICENSE', 'Procfile', 'Gemfile', 'Rakefile']);

/** The endings of files people write about. */
const ENDINGS = new Set(
  (
    'ts tsx js jsx mjs cjs json jsonc md mdx rs toml yml yaml py go java kt kts cs fs vb c h cc cpp hpp ' +
    'css scss less html htm vue svelte sh bash zsh ps1 psm1 bat cmd sql txt lock xml csproj sln props ' +
    'targets gradle rb php swift dart lua r ini cfg conf env editorconfig gitignore gitattributes ' +
    'dockerfile proto graphql gql csv tsv log svg png jpg jpeg gif ico pdf'
  ).split(' '),
);

/**
 * A link must not take the window away from the app: it opens in your own browser, or with `onFile`
 * a link to a file in the folder opens the file. Copy copies its block. A file named in code opens.
 */
function onClicks(box: HTMLDivElement, onFile?: OnFile) {
  box.addEventListener('click', (e) => {
    const target = e.target as Element;
    const named = target.closest<HTMLElement>('.file-ref');
    if (named?.dataset.path && onFile) {
      onFile(named.dataset.path);
      return;
    }
    const button = target.closest<HTMLButtonElement>('.code-copy');
    if (button) {
      const code = button.closest('.code')?.querySelector('pre')?.textContent ?? '';
      void copy(code.replace(/\n$/, '')).then((did) => {
        button.textContent = did ? 'Copied' : 'Not copied';
        setTimeout(() => {
          button.textContent = 'Copy';
        }, 1500);
      });
      return;
    }
    const link = target.closest('a');
    if (!link) return;
    e.preventDefault();
    const written = link.getAttribute('href') ?? '';
    const file =
      onFile && !/^[a-z][\w+.-]*:/i.test(written) ? fileIn(written.replaceAll('%20', ' ')) : undefined;
    if (file && onFile) onFile(file);
    else openUrl(link.href);
  });
}

/** Each bit of inline code that names a file says so, to be clicked. */
function withFiles(inside: DocumentFragment) {
  for (const code of inside.querySelectorAll('code')) {
    if (code.closest('pre')) continue;
    const path = fileIn(code.textContent ?? '');
    if (!path) continue;
    code.classList.add('file-ref');
    code.dataset.path = path;
    code.title = `Open ${path}`;
  }
}

/** A picture kept on Azure DevOps: it is only given to someone signed in, which the page is not. */
const SIGNED_IN_ONLY = /^https:\/\/(dev\.azure\.com|[\w-]+\.visualstudio\.com)\//;

/**
 * A picture the page can't load would show as a broken one. It becomes a
 * link that says what it is and opens it in your own browser, where you
 * are signed in.
 */
function withReachablePictures(inside: DocumentFragment) {
  for (const picture of inside.querySelectorAll('img')) {
    if (!SIGNED_IN_ONLY.test(picture.src)) continue;
    const link = document.createElement('a');
    link.href = picture.src;
    link.className = 'picture-link';
    link.textContent = `Picture: ${picture.alt || 'no description'} · opens in your browser`;
    picture.replaceWith(link);
  }
}

/** Each block of code gets a line above it: its language, and Copy. */
function withCodeBlocks(inside: DocumentFragment) {
  for (const pre of inside.querySelectorAll('pre')) {
    const code = pre.querySelector('code');
    const language = code?.className.match(/language-([\w+#-]+)/)?.[1] ?? '';
    const block = document.createElement('div');
    block.className = 'code';
    block.dataset.language = language;
    const head = document.createElement('div');
    head.className = 'code-head';
    const name = document.createElement('span');
    name.textContent = language || 'code';
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'quiet code-copy';
    button.textContent = 'Copy';
    head.append(name, button);
    pre.replaceWith(block);
    block.append(head, pre);
    // Colours worked out before are put in at once, so drawing again does not flicker.
    const known = code && language ? colouredBefore(code.textContent ?? '', language) : undefined;
    if (code && known !== undefined) {
      code.innerHTML = known;
      block.dataset.coloured = '';
    }
  }
}

/** Safe HTML as what is put in the page. */
function prepared(html: string, files: boolean) {
  const box = document.createElement('template');
  box.innerHTML = html;
  withReachablePictures(box.content);
  withCodeBlocks(box.content);
  if (files) withFiles(box.content);
  return box.content;
}

/** Colours each block of code when it comes into view. One watcher for the whole app. */
const inView = new IntersectionObserver((seen) => {
  for (const entry of seen) {
    if (!entry.isIntersecting) continue;
    const block = entry.target as HTMLElement;
    inView.unobserve(block);
    const code = block.querySelector('code');
    const language = block.dataset.language;
    if (!code || !language) continue;
    const text = code.textContent ?? '';
    void coloured(text, language).then((html) => {
      // The block may have been drawn again, with other words, while its colours were worked out.
      if (html === undefined || !block.isConnected || code.textContent !== text) return;
      code.innerHTML = html;
      block.dataset.coloured = '';
    });
  }
});

/**
 * Draws what `source()` is, made into safe HTML by `html`, into a box. It is drawn again when the
 * source changes, but not more often than `every` ms: a reply that is being written changes many
 * times a second.
 */
function drawn(source: () => string, html: (source: string) => string, every: number, onFile?: OnFile) {
  let box: HTMLDivElement | undefined;
  let last = 0;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  let watched: Element[] = [];
  // What is in the box now. It is the same text the conversation holds, so keeping it costs nothing.
  let shown: string | undefined;
  const draw = () => {
    waiting = undefined;
    const next = source();
    if (!box || next === shown) return;
    shown = next;
    last = performance.now();
    for (const block of watched) inView.unobserve(block);
    box.replaceChildren(prepared(html(next), Boolean(onFile)));
    watched = [...box.querySelectorAll('.code[data-language]:not([data-language=""]):not([data-coloured])')];
    for (const block of watched) inView.observe(block);
  };
  createEffect(() => {
    if (source() === shown || waiting !== undefined) return;
    const since = performance.now() - last;
    if (since >= every) draw();
    else waiting = setTimeout(draw, every - since);
  });
  onCleanup(() => {
    clearTimeout(waiting);
    for (const block of watched) inView.unobserve(block);
  });
  return (el: HTMLDivElement) => {
    box = el;
    onClicks(el, onFile);
    draw();
  };
}

/** HTML that came from somewhere else, drawn: a ticket's text as Azure DevOps keeps it. Made safe first. */
export function Html(props: { html: string }) {
  return (
    <div
      class="markdown html"
      ref={drawn(
        () => props.html,
        (html) => DOMPurify.sanitize(html),
        0,
      )}
    />
  );
}

/** With `onFile`, a file it names opens on a click. */
export function Markdown(props: { text: string; onFile?: OnFile }) {
  const html = (text: string) => DOMPurify.sanitize(marked.parse(text, { async: false, breaks: true }));
  return <div class="markdown" ref={drawn(() => props.text, html, 120, props.onFile)} />;
}
