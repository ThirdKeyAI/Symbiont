import type { Config } from 'dompurify';

/**
 * DOMPurify configuration for rendered chat markdown.
 *
 * Chat content is agent/coordinator/tool output and therefore untrusted.
 * DOMPurify's defaults remove script execution but still allow markup that can
 * restyle the page or imitate application UI (`<style>`, `<form>`, `<input>`,
 * `<button>`, `<iframe>`). Markdown needs none of that, so only the elements
 * and attributes markdown itself produces are allowed. Links and images stay.
 */
export const MARKDOWN_ALLOWED_TAGS: string[] = [
  'a', 'b', 'blockquote', 'br', 'code', 'del', 'em', 'h1', 'h2', 'h3', 'h4',
  'h5', 'h6', 'hr', 'i', 'img', 'li', 'ol', 'p', 'pre', 's', 'span', 'strong',
  'sub', 'sup', 'table', 'tbody', 'td', 'th', 'thead', 'tr', 'ul',
];

export const MARKDOWN_ALLOWED_ATTR: string[] = [
  'align', 'alt', 'class', 'colspan', 'href', 'rowspan', 'src', 'start', 'title',
];

export const MARKDOWN_FORBIDDEN_TAGS: string[] = [
  'button', 'embed', 'form', 'iframe', 'input', 'object', 'select', 'style',
  'textarea',
];

export const MARKDOWN_SANITIZE_CONFIG: Config = {
  ALLOWED_TAGS: MARKDOWN_ALLOWED_TAGS,
  ALLOWED_ATTR: MARKDOWN_ALLOWED_ATTR,
  // Redundant with the allowlist, kept so a later widening of ALLOWED_TAGS
  // cannot quietly re-admit these.
  FORBID_TAGS: MARKDOWN_FORBIDDEN_TAGS,
  FORBID_ATTR: ['style'],
  ALLOW_DATA_ATTR: false,
  ALLOW_ARIA_ATTR: false,
};
