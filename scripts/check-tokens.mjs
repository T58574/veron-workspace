#!/usr/bin/env node
/**
 * Design-token and utility-class guard.
 *
 * Veron drives every surface from a small set of semantic tokens, and it
 * uses Tailwind for the layout utilities. It is very easy to type a token
 * or a utility that looks right but does not exist (e.g.
 * `bg-veron-control-hover` vs the real `bg-veron-controlHover`, or `xs:`
 * which is not a Tailwind breakpoint). Tailwind silently drops such a class
 * and the element loses its styling — no error, no warning, just a broken
 * UI.
 *
 * This script scans the source for the class names that are used and
 * asserts that the compiled stylesheet actually contains them.
 *
 * Two checks:
 *   1. Custom token classes — a targeted error message, because a mistyped
 *      token is the most likely mistake.
 *   2. Every other class — the general guard that catches invented
 *      utilities and non-existent Tailwind variants.
 *
 * Usage:  node scripts/check-tokens.mjs
 * Exit code 1 = a class is used in the source but missing from the CSS.
 */

import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, dirname, basename } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = join(__dirname, '..');
const SRC = join(ROOT, 'src');
const DIST = join(ROOT, 'dist', 'assets');

/**
 * Classes that legitimately do not appear in the compiled stylesheet.
 * Each entry needs a reason — an unexplained exception defeats the guard.
 */
const ALLOWED_MISSING = new Map([
  // Applied through inline styles or data attributes rather than a class.
]);

/** Matches a utility class that targets one of our custom tokens. */
const TOKEN_PATTERN =
  /(?:[a-zA-Z-]+:)*(?:[a-zA-Z-]*veron-[A-Za-z0-9-]+|v-(?:btn|btn-accent|btn-danger|btn-danger-ghost|icon-btn|input|chip|section-label)|custom-scrollbar|press-scale|shadow-(?:card|panel|pop|pane|pane-active|pane-accent|accent))(?:[/.][A-Za-z0-9%[\]-]*)?/g;

/** CSS class-name escaping as Tailwind does it (backslash before specials). */
const cssEscape = (s) => s.replace(/[^a-zA-Z0-9_-]/g, (c) => '\\' + c);

function walk(dir, out = []) {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) walk(full, out);
    else if (/\.tsx?$/.test(entry)) out.push(full);
  }
  return out;
}

function readBuiltCss() {
  try {
    const files = readdirSync(DIST).filter((f) => f.endsWith('.css'));
    if (files.length === 0) return null;
    return files.map((f) => readFileSync(join(DIST, f), 'utf8')).join('\n');
  } catch {
    return null;
  }
}

const css = readBuiltCss();
if (!css) {
  console.error('✖ No built CSS found in dist/assets. Run `npm run build` first.');
  process.exit(2);
}

/**
 * True when the stylesheet declares `.token` as a class selector.
 * The trailing boundary check prevents `bg-veron-card` from matching
 * `bg-veron-cardHeader`.
 */
function cssHasClass(token) {
  const needle = '.' + cssEscape(token);
  let from = 0;
  while (from <= css.length) {
    const at = css.indexOf(needle, from);
    if (at === -1) return false;
    const after = css[at + needle.length];
    if (after === undefined || !/[a-zA-Z0-9_-]/.test(after)) return true;
    from = at + 1;
  }
  return false;
}

/**
 * Returns the balanced expression that starts at `start`, honouring nested
 * braces and string literals.
 */
function balancedExpr(src, start) {
  let depth = 0;
  let i = start;
  let inStr = null;
  while (i < src.length) {
    const c = src[i];
    if (inStr) {
      if (c === '\\') {
        i += 2;
        continue;
      }
      if (c === inStr) inStr = null;
      i++;
      continue;
    }
    if (c === '"' || c === "'" || c === '`') {
      inStr = c;
      i++;
      continue;
    }
    if (c === '{' || c === '(' || c === '[') depth++;
    else if (c === '}' || c === ')' || c === ']') {
      depth--;
      if (depth === 0) return src.slice(start, i + 1);
    }
    i++;
  }
  return src.slice(start);
}

/**
 * Collects every string literal inside an expression. For a template
 * literal only the static parts are returned — the interpolated expressions
 * are scanned separately by the caller.
 */
function collectStrings(expr) {
  const out = [];
  let i = 0;
  while (i < expr.length) {
    const c = expr[i];
    if (c === '"' || c === "'") {
      let j = i + 1;
      let s = '';
      while (j < expr.length && expr[j] !== c) {
        if (expr[j] === '\\') {
          s += expr[j + 1];
          j += 2;
          continue;
        }
        s += expr[j];
        j++;
      }
      out.push(s);
      i = j + 1;
    } else if (c === '`') {
      let j = i + 1;
      let s = '';
      while (j < expr.length && expr[j] !== '`') {
        if (expr[j] === '\\') {
          s += expr[j + 1];
          j += 2;
          continue;
        }
        if (expr[j] === '$' && expr[j + 1] === '{') {
          out.push(s);
          s = '';
          let depth = 1;
          j += 2;
          while (j < expr.length && depth > 0) {
            if (expr[j] === '{') depth++;
            else if (expr[j] === '}') depth--;
            if (depth > 0) j++;
          }
          j++;
          continue;
        }
        s += expr[j];
        j++;
      }
      out.push(s);
      i = j + 1;
    } else {
      i++;
    }
  }
  return out;
}

/**
 * Every class name used in a `className` attribute, with the files that use
 * it. Handles plain strings, template literals and ternaries inside them.
 */
function collectUsedClasses() {
  const used = new Map();
  const add = (token, file) => {
    if (!token) return;
    if (!used.has(token)) used.set(token, new Set());
    used.get(token).add(file);
  };

  for (const file of walk(SRC)) {
    const content = readFileSync(file, 'utf8');
    const re = /className\s*=\s*/g;
    let m;
    while ((m = re.exec(content)) !== null) {
      let idx = m.index + m[0].length;
      while (idx < content.length && /\s/.test(content[idx])) idx++;

      if (content[idx] === '{') {
        const expr = balancedExpr(content, idx);
        for (const str of collectStrings(expr)) {
          for (const token of str.split(/\s+/)) add(token.trim(), basename(file));
        }
      } else if (content[idx] === '"' || content[idx] === "'") {
        const quote = content[idx];
        let j = idx + 1;
        let s = '';
        while (j < content.length && content[j] !== quote) {
          s += content[j];
          j++;
        }
        for (const token of s.split(/\s+/)) add(token.trim(), basename(file));
      }
    }
  }
  return used;
}

// ---------------------------------------------------------------------------
// Check 1: custom token classes get a targeted error message.
// ---------------------------------------------------------------------------
const usedTokens = new Map();
for (const file of walk(SRC)) {
  const content = readFileSync(file, 'utf8')
    // Drop CSS custom-property references, arbitrary values and event names —
    // none of them are utility classes.
    .replace(/var\(\s*--[\w-]+\s*(?:,[^)]*)?\)/g, ' ')
    .replace(/\[[^\]]*\]/g, ' ')
    .replace(/['"]veron-[\w-]+['"]/g, ' ')
    .replace(/'veron-[\w-]+'/g, ' ')
    .replace(/\bveron-(?:bridge|mind|pc|browser)\/?/g, ' ');

  for (const match of content.matchAll(TOKEN_PATTERN)) {
    const token = match[0].replace(/[.,;:'"`]+$/, '');
    if (!token || token.startsWith('--')) continue;
    if (!usedTokens.has(token)) usedTokens.set(token, []);
    usedTokens.get(token).push(basename(file));
  }
}

const missingTokens = [];
for (const [token, files] of usedTokens) {
  if (!cssHasClass(token)) {
    missingTokens.push({ token, files: [...new Set(files)] });
  }
}

// ---------------------------------------------------------------------------
// Check 2: every other class must resolve as well. This catches invented
// utilities (`no-scrollbar` before it was defined) and non-existent
// Tailwind variants (`xs:` is not a breakpoint).
// ---------------------------------------------------------------------------
const usedClasses = collectUsedClasses();
const missingClasses = [];
for (const [token, files] of usedClasses) {
  if (!token || token.includes('${')) continue;
  if (missingTokens.some((m) => m.token === token)) continue;
  if (ALLOWED_MISSING.has(token)) continue;
  if (!cssHasClass(token)) {
    missingClasses.push({ token, files: [...files] });
  }
}

if (missingTokens.length > 0) {
  console.error(`✖ ${missingTokens.length} custom token class(es) used in source but missing from the compiled CSS:\n`);
  for (const m of missingTokens) {
    console.error(`   ${m.token}`);
    console.error(`      used in: ${m.files.join(', ')}`);
  }
  console.error('\n   Fix the spelling (see src/index.css @theme block) or add the token there.');
}

if (missingClasses.length > 0) {
  console.error(`✖ ${missingClasses.length} class(es) used in source but missing from the compiled CSS:\n`);
  for (const m of missingClasses) {
    console.error(`   ${m.token}`);
    console.error(`      used in: ${m.files.join(', ')}`);
  }
  console.error(
    '\n   Tailwind drops classes it does not recognise, so these elements render\n' +
      '   unstyled. Check the spelling, or define the utility in src/index.css.'
  );
}

if (missingTokens.length > 0 || missingClasses.length > 0) {
  process.exit(1);
}

console.log(
  `✔ All ${usedTokens.size} custom token classes and ${usedClasses.size} class names resolve in the compiled CSS.`
);
