// SPDX-License-Identifier: GPL-3.0-or-later
/**
 * Markdown both ways, for this site's own needs only. `mdToHtml` renders MANUAL.md (headings,
 * paragraphs, nested lists, tables, code blocks, quotes, emphasis, code and links), so the manual
 * has one source. `htmlToMd` turns a built page back into Markdown for assistants and agents
 * (llms.txt and the `.md` beside each page): headings, paragraphs, lists, tables, the questions,
 * links and images; drawn things (icons, the demo's controls) go.
 */
import { esc } from './i18n.mjs';

const slug = (s) => s.toLowerCase().replace(/<[^>]+>/g, '').replace(/&[a-z]+;/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

function inline(s) {
  const codes = [];
  let out = s.replace(/`([^`]+)`/g, (_, c) => `\u0000${codes.push(esc(c)) - 1}\u0000`);
  out = esc(out);
  out = out.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_, text, url) => {
    const u = url.replace(/&amp;/g, '&');
    // Links between repository files point at the site's page or at GitHub.
    const target = u === 'MANUAL.md' ? '/manual/' : /^[A-Za-z0-9_./-]+\.(md|toml|rs|sh)(#.*)?$/.test(u) ? `https://github.com/Emulator000/car-droid/blob/main/${u}` : u;
    return `<a href="${esc(target)}">${text}</a>`;
  });
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>').replace(/(^|[^*])\*([^*\s][^*]*)\*/g, '$1<em>$2</em>');
  return out.replace(/\u0000(\d+)\u0000/g, (_, i) => `<code>${codes[Number(i)]}</code>`);
}

/** MANUAL.md and the like into HTML; headings get ids, and `toc` collects the second level. */
export function mdToHtml(md, { toc = [] } = {}) {
  const lines = md.replace(/\r/g, '').split('\n');
  const html = [];
  let i = 0;
  const indent = (l) => l.match(/^ */)[0].length;
  function list(start) {
    // A list starting at line `start`, with items at its indentation. An item's wrapped lines
    // join its first paragraph; after a blank line or a nested list or code, deeper lines are
    // the item's own blocks.
    const base = indent(lines[start]);
    const ordered = /^\s*\d+\.\s/.test(lines[start]);
    const items = [];
    let j = start;
    while (j < lines.length) {
      const l = lines[j];
      const m = l.match(/^(\s*)(\d+\.|[-*])\s+(.*)$/);
      if (m && m[1].length === base && /^\d+\./.test(m[2]) === ordered) {
        items.push({ text: [m[3]], rest: [], open: true });
        j++;
        continue;
      }
      const item = items.at(-1);
      if (l.trim() === '' && j + 1 < lines.length && indent(lines[j + 1]) > base && lines[j + 1].trim() !== '') { item.open = false; item.rest.push(''); j++; continue; }
      if (l.trim() !== '' && indent(l) > base && item) {
        const t = l.trim();
        if (item.open && !/^(\d+\.|[-*])\s|^```/.test(t)) item.text.push(t);
        else { item.open = false; item.rest.push(l.slice(Math.min(indent(l), base + 3))); }
        j++;
        continue;
      }
      break;
    }
    const body = items.map((it) => {
      const sub = it.rest.join('\n');
      return `<li>${inline(it.text.join(' '))}${sub.trim() ? mdToHtml(sub) : ''}</li>`;
    }).join('');
    return [ordered ? `<ol>${body}</ol>` : `<ul>${body}</ul>`, j];
  }
  while (i < lines.length) {
    const l = lines[i];
    if (!l.trim()) { i++; continue; }
    let m;
    if ((m = l.match(/^(#{1,4})\s+(.*)$/))) {
      const n = m[1].length;
      const id = slug(m[2]);
      if (n === 2) toc.push([id, m[2]]);
      html.push(`<h${n} id="${id}">${inline(m[2])}</h${n}>`);
      i++;
      continue;
    }
    if (l.startsWith('```')) {
      const code = [];
      i++;
      while (i < lines.length && !lines[i].startsWith('```')) code.push(lines[i++]);
      i++;
      html.push(`<pre><code>${esc(code.join('\n'))}</code></pre>`);
      continue;
    }
    if (/^\s*(\d+\.|[-*])\s/.test(l)) {
      const [h, j] = list(i);
      html.push(h);
      i = j;
      continue;
    }
    if (l.startsWith('>')) {
      const q = [];
      while (i < lines.length && lines[i].startsWith('>')) q.push(lines[i++].replace(/^>\s?/, ''));
      html.push(`<blockquote>${mdToHtml(q.join('\n'))}</blockquote>`);
      continue;
    }
    if (l.startsWith('|')) {
      const rows = [];
      while (i < lines.length && lines[i].startsWith('|')) rows.push(lines[i++]);
      const cells = (r) => r.replace(/^\||\|$/g, '').split('|').map((c) => c.trim());
      const head = cells(rows[0]);
      const body = rows.slice(2).map(cells);
      html.push(`<div class="table-wrap"><table><thead><tr>${head.map((c) => `<th scope="col">${inline(c)}</th>`).join('')}</tr></thead><tbody>${body.map((r) => `<tr>${r.map((c, k) => (k === 0 ? `<th scope="row">${inline(c)}</th>` : `<td>${inline(c)}</td>`)).join('')}</tr>`).join('')}</tbody></table></div>`);
      continue;
    }
    const para = [];
    while (i < lines.length && lines[i].trim() && !/^(#{1,4}\s|```|>|\||\s*(\d+\.|[-*])\s)/.test(lines[i])) para.push(lines[i++].trim());
    html.push(`<p>${inline(para.join(' '))}</p>`);
  }
  return html.join('\n');
}

const decode = (s) => s.replace(/&#39;/g, "'").replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
// Text stays entity-encoded until the very end, so a code sample's <file> is not taken for a tag.
const strip = (s) => s.replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim();

/** A built page's <main> as Markdown. */
export function htmlToMd(html, site) {
  const abs = (u) => (u.startsWith('/') ? `${site}${u}` : u);
  let s = html;
  s = s.replace(/<svg[\s\S]*?<\/svg>/g, '');
  s = s.replace(/<button[\s\S]*?<\/button>/g, '');
  s = s.replace(/<video[^>]*?src="([^"]*)"[^>]*?aria-label="([^"]*)"[^>]*><\/video>/g, (_, src, label) => `\n\n[Video: ${label}](${abs(src)})\n\n`);
  s = s.replace(/<img[^>]*?src="([^"]*)"[^>]*?alt="([^"]*)"[^>]*>/g, (_, src, alt) => `\n\n![${alt}](${abs(src)})\n\n`);
  s = s.replace(/<pre><code>([\s\S]*?)<\/code><\/pre>/g, (_, c) => `\n\n\`\`\`\n${c}\n\`\`\`\n\n`);
  s = s.replace(/<h1[^>]*>[\s\S]*?<\/h1>/, ''); // the page's title stands above, as its one H1
  s = s.replace(/<code[^>]*>([\s\S]*?)<\/code>/g, (_, c) => `\`${strip(c)}\``);
  s = s.replace(/<(strong|b)>([\s\S]*?)<\/\1>/g, (_, __, c) => `**${strip(c)}**`);
  s = s.replace(/<em>([\s\S]*?)<\/em>/g, (_, c) => `*${strip(c)}*`);
  s = s.replace(/<a [^>]*href="([^"]*)"[^>]*>([\s\S]*?)<\/a>/g, (_, h, c) => `[${strip(c)}](${abs(h)})`);
  s = s.replace(/<h([1-6])[^>]*>([\s\S]*?)<\/h\1>/g, (_, n, c) => `\n\n${'#'.repeat(Number(n))} ${strip(c)}\n\n`);
  s = s.replace(/<summary>([\s\S]*?)<\/summary>/g, (_, c) => `\n\n### ${strip(c)}\n\n`);
  s = s.replace(/<table[\s\S]*?<\/table>/g, (tbl) => {
    const rows = [...tbl.matchAll(/<tr>([\s\S]*?)<\/tr>/g)].map((r) => [...r[1].matchAll(/<t[hd][^>]*>([\s\S]*?)<\/t[hd]>/g)].map((c) => strip(c[1]).replace(/\|/g, '\\|')));
    if (!rows.length) return '';
    const w = rows[0].length;
    return `\n\n| ${rows[0].join(' | ')} |\n|${' --- |'.repeat(w)}\n${rows.slice(1).map((r) => `| ${r.join(' | ')} |`).join('\n')}\n\n`;
  });
  s = s.replace(/<dt[^>]*>([\s\S]*?)<\/dt>\s*<dd[^>]*>([\s\S]*?)<\/dd>/g, (_, a, b) => `\n- **${strip(a)}**: ${strip(b)}`);
  const item = /<li[^>]*>((?:(?!<li[\s>])[\s\S])*?)<\/li>/g;
  for (let before = ''; before !== s;) { before = s; s = s.replace(item, (_, c) => `\n- ${strip(c)}`); }
  s = s.replace(/<(p|figcaption|blockquote)[^>]*>([\s\S]*?)<\/\1>/g, (_, __, c) => `\n\n${strip(c)}\n\n`);
  s = decode(s.replace(/<[^>]+>/g, ' '));
  return s.split('\n').map((l) => l.replace(/[ \t]+/g, ' ').trim()).join('\n').replace(/\n{3,}/g, '\n\n').trim();
}
