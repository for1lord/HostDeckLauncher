import DOMPurify from 'dompurify';
import { marked } from 'marked';
import type { CatalogSource } from './types';

function webUrl(value: string | null, image = false): string | null {
  if (!value) return null;
  try {
    const url = new URL(value); // no base: never resolve relative paths against the launcher
    if (url.username || url.password) return null;
    return url.protocol === 'https:' || (!image && url.protocol === 'http:') ? url.href : null;
  } catch { return null; }
}

/** A static reading surface. Neither provider markup nor Markdown output is
 * inserted as HTML into the privileged launcher document. */
export function descriptionContent(source: CatalogSource, body: string, openLink: (url: string) => void) {
  const markup = source === 'modrinth' ? marked.parse(body, { async: false }) : body;
  const fragment = DOMPurify.sanitize(markup, {
    RETURN_DOM_FRAGMENT: true,
    ALLOWED_TAGS: ['p', 'div', 'span', 'br', 'hr', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'em', 'strong', 'b', 'i', 'u', 's', 'del',
      'ol', 'ul', 'li', 'dl', 'dt', 'dd', 'pre', 'code', 'kbd', 'blockquote', 'table', 'thead', 'tbody', 'tr', 'th', 'td',
      'details', 'summary', 'figure', 'figcaption', 'sup', 'sub', 'a', 'img'],
    ALLOWED_ATTR: ['href', 'src', 'alt', 'title'],
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
    ALLOWED_URI_REGEXP: /^https?:\/\//i,
  });
  if (!fragment) return null;
  // Provider-supplied native titles would bypass the launcher tooltip setting.
  for (const node of fragment.querySelectorAll('[title]')) {
    const title = node.getAttribute('title');
    node.removeAttribute('title');
    if (title) node.setAttribute('data-tip', title);
  }
  for (const img of fragment.querySelectorAll('img')) {
    const src = webUrl(img.getAttribute('src'), true);
    if (!src) { img.replaceWith(img.alt); continue; }
    img.referrerPolicy = 'no-referrer';
    img.loading = 'lazy';
    img.decoding = 'async';
    img.src = src;
  }
  for (const a of fragment.querySelectorAll('a')) {
    const url = webUrl(a.getAttribute('href'));
    if (!url) { a.replaceWith(...a.childNodes); continue; }
    // Don't let a normal, modified or middle click navigate the app WebView.
    const button = document.createElement('button');
    button.type = 'button';
    button.dataset.tip = `Открыть в браузере: ${url}`;
    button.append(...a.childNodes);
    button.addEventListener('click', () => openLink(url));
    a.replaceWith(button);
  }
  return fragment.textContent?.trim() || fragment.querySelector('img') ? fragment : null;
}
