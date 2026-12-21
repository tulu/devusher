#!/usr/bin/env node
// Writes npm/devusher/README.md from the repository's README.md, with every relative link and
// image turned into an absolute GitHub URL at one commit and every GitHub alert marker
// (> [!NOTE]) turned into a bold label, so the README renders on npmjs.com.
//
//   node scripts/npm-readme.js <commit sha>
//
// The URLs only resolve once that commit is pushed. No dependencies.
"use strict";

const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.resolve(__dirname, "..");
const SOURCE = "README.md";
const OUTPUT = "npm/devusher/README.md";
const PACKAGE_JSON = "npm/devusher/package.json";

function githubRepo(repository) {
  const url = typeof repository === "string" ? repository : repository && repository.url;
  if (!url) {
    throw new Error(`${PACKAGE_JSON} has no "repository" field`);
  }
  const m =
    /^(?:git\+)?https:\/\/github\.com\/([\w.-]+)\/([\w.-]+?)(?:\.git)?\/?$/.exec(url) ||
    /^(?:github:)?([\w.-]+)\/([\w.-]+)$/.exec(url);
  if (!m) {
    throw new Error(`${PACKAGE_JSON} "repository" is not a GitHub repository: ${url}`);
  }
  return `${m[1]}/${m[2]}`;
}

// Same length as the input, with fenced code blocks and inline code replaced by NUL characters
// (newlines kept), so the link patterns below never match inside code.
function maskCode(markdown) {
  const lines = markdown.split(/(?<=\n)/);
  let fence = null;
  let masked = "";
  for (const line of lines) {
    const marker = /^[ \t>]*(`{3,}|~{3,})/.exec(line);
    if (fence) {
      masked += line.replace(/[^\n]/g, "\0");
      if (marker && marker[1][0] === fence[0] && marker[1].length >= fence.length &&
          line.slice(marker[0].length).trim() === "") {
        fence = null;
      }
    } else if (marker) {
      fence = marker[1];
      masked += line.replace(/[^\n]/g, "\0");
    } else {
      masked += line;
    }
  }

  const ticks = /`+/g;
  let out = "";
  let start = 0;
  let m;
  while ((m = ticks.exec(masked))) {
    const close = new RegExp("(?<!`)" + m[0] + "(?!`)", "g");
    close.lastIndex = m.index + m[0].length;
    const c = close.exec(masked);
    // An unmatched run is literal text; a code span never crosses a blank line or a fence.
    if (!c || /\n[ \t]*\n|\0/.test(masked.slice(m.index, c.index))) {
      continue;
    }
    const end = c.index + m[0].length;
    out += masked.slice(start, m.index) + masked.slice(m.index, end).replace(/[^\n]/g, "\0");
    start = ticks.lastIndex = end;
  }
  return out + masked.slice(start);
}

// Index of the "[" that opens the label closed by the "]" at `close`, or -1.
function labelStart(text, close) {
  let depth = 0;
  for (let i = close - 1; i >= 0; i--) {
    if (text[i - 1] === "\\") {
      continue;
    }
    if (text[i] === "]") {
      depth++;
    } else if (text[i] === "[") {
      if (depth === 0) {
        return i;
      }
      depth--;
    }
  }
  return -1;
}

function lineOf(text, index) {
  return text.slice(0, index).split("\n").length;
}

// Returns { text, rewrites: [{ line, from, to }] }; throws listing every broken target.
function rewriteReadme(markdown, { root, repo, sha }) {
  if (!/^[0-9a-f]{40}$/.test(sha || "")) {
    throw new Error(`the commit sha must be 40 lowercase hex characters, got "${sha ?? ""}"`);
  }
  const masked = maskCode(markdown);
  const edits = [];
  const errors = [];

  const relative = (dest) =>
    dest !== "" && !dest.startsWith("#") && !dest.startsWith("//") &&
    !/^[a-z][a-z0-9+.-]*:/i.test(dest);

  const rewrite = (start, dest, kind) => {
    const angle = dest.startsWith("<") && dest.endsWith(">");
    const target = angle ? dest.slice(1, -1) : dest;
    if (!relative(target)) {
      return;
    }
    const line = lineOf(markdown, start);
    const fail = (why) => errors.push(`${SOURCE}:${line}: "${target}" ${why}`);
    const cut = target.search(/[?#]/);
    const pathPart = cut < 0 ? target : target.slice(0, cut);
    const suffix = cut < 0 ? "" : target.slice(cut);
    if (pathPart === "") {
      return;
    }
    let decoded;
    try {
      decoded = decodeURIComponent(pathPart);
    } catch {
      return fail("is not a valid URL path");
    }
    let rel = path.posix.normalize(decoded.replace(/^\/+/, ""));
    if (rel === ".." || rel.startsWith("../")) {
      return fail("points outside the repository");
    }
    rel = rel === "." || rel === "./" ? "" : rel;
    const stat = fs.statSync(path.join(root, rel.replace(/\/+$/, "")), { throwIfNoEntry: false });
    if (!stat) {
      return fail("does not exist in the repository");
    }
    const isDir = stat.isDirectory();
    if (pathPart.endsWith("/") && !isDir) {
      return fail("ends with / but is not a directory");
    }
    if (kind === "image" && isDir) {
      return fail("is a directory, not an image");
    }
    const base =
      kind === "image"
        ? `https://raw.githubusercontent.com/${repo}/${sha}/`
        : `https://github.com/${repo}/${isDir ? "tree" : "blob"}/${sha}/`;
    const url = base + encodeURI(rel) + suffix;
    edits.push({ start, end: start + dest.length, line, from: dest, to: url });
  };

  // [text](dest "title") and ![alt](dest "title")
  const inline = /\]\([ \t]*(<[^<>\n\0]*>|[^\s)\0]+)(?:\s+(?:"[^"\n]*"|'[^'\n]*'))?[ \t]*\)/dg;
  for (const m of masked.matchAll(inline)) {
    const open = labelStart(masked, m.index);
    if (open < 0) {
      continue;
    }
    const image = masked[open - 1] === "!" && masked[open - 2] !== "\\";
    rewrite(m.indices[1][0], m[1], image ? "image" : "link");
  }

  // href="dest" and src="dest" inside an HTML tag
  const attr = /\b(href|src)[ \t]*=[ \t]*(?:"([^"\n\0]*)"|'([^'\n\0]*)')/dgi;
  for (const m of masked.matchAll(attr)) {
    if (masked.lastIndexOf("<", m.index) <= masked.lastIndexOf(">", m.index)) {
      continue;
    }
    const group = m[2] !== undefined ? 2 : 3;
    rewrite(m.indices[group][0], m[group], m[1].toLowerCase() === "src" ? "image" : "link");
  }

  // [label]: dest is not rewritten: whether it is used as a link or an image is not known here.
  const definition = /^[ \t>]*\[[^\]\n]+\]:[ \t]*(<[^<>\n\0]*>|[^\s\0]+)/dgm;
  for (const m of masked.matchAll(definition)) {
    const dest = m[1].startsWith("<") ? m[1].slice(1, -1) : m[1];
    if (relative(dest)) {
      errors.push(
        `${SOURCE}:${lineOf(markdown, m.index)}: reference definition "${dest}" is relative; ` +
          "use an inline link or image instead",
      );
    }
  }

  if (errors.length > 0) {
    throw new Error(`broken links in ${SOURCE}:\n  ${errors.join("\n  ")}`);
  }
  const rewrites = edits.map(({ line, from, to }) => ({ line, from, to }));

  // GitHub alerts (> [!NOTE]) are not rendered on npmjs.com: turn the marker into a bold label.
  const alert = /^[ \t]*>[ \t]*(\[!(note|tip|important|warning|caution)\])[ \t]*$/dgim;
  const alerts = [];
  for (const m of masked.matchAll(alert)) {
    const kind = m[2].toLowerCase();
    const label = `**${kind[0].toUpperCase()}${kind.slice(1)}**`;
    const line = lineOf(markdown, m.index);
    edits.push({ start: m.indices[1][0], end: m.indices[1][1], to: label });
    alerts.push({ line, from: m[1], to: label });
  }

  edits.sort((a, b) => a.start - b.start);
  let text = "";
  let at = 0;
  for (const e of edits) {
    text += markdown.slice(at, e.start) + e.to;
    at = e.end;
  }
  text += markdown.slice(at);
  return { text, rewrites, alerts };
}

function main(argv) {
  if (argv.length !== 1) {
    console.error("usage: node scripts/npm-readme.js <commit sha>");
    return 1;
  }
  const sha = argv[0];
  try {
    const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, PACKAGE_JSON), "utf8"));
    const repo = githubRepo(pkg.repository);
    const markdown = fs.readFileSync(path.join(ROOT, SOURCE), "utf8");
    const { text, rewrites, alerts } = rewriteReadme(markdown, { root: ROOT, repo, sha });
    fs.writeFileSync(path.join(ROOT, OUTPUT), text);
    console.log(
      `npm-readme: wrote ${OUTPUT} from ${SOURCE} at ${sha} ` +
        `(${rewrites.length} links rewritten, ${alerts.length} alert markers converted)`,
    );
    for (const r of [...rewrites, ...alerts]) {
      console.log(`  ${SOURCE}:${r.line}  ${r.from} -> ${r.to}`);
    }
    return 0;
  } catch (err) {
    console.error(`npm-readme: ${err.message}`);
    return 1;
  }
}

if (require.main === module) {
  process.exitCode = main(process.argv.slice(2));
}

module.exports = { githubRepo, maskCode, rewriteReadme };
