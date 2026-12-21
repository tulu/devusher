"use strict";

const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test, before, after } = require("node:test");

const SCRIPT = path.join(__dirname, "..", "..", "..", "scripts", "npm-readme.js");
const REPO_ROOT = path.dirname(path.dirname(SCRIPT));
const { githubRepo, rewriteReadme } = require(SCRIPT);

const SHA = "0123456789abcdef0123456789abcdef01234567";
const REPO = "acme/widget";
const BLOB = `https://github.com/${REPO}/blob/${SHA}`;
const TREE = `https://github.com/${REPO}/tree/${SHA}`;
const RAW = `https://raw.githubusercontent.com/${REPO}/${SHA}`;

let root;

before(() => {
  root = fs.mkdtempSync(path.join(os.tmpdir(), "devusher-npm-readme-test-"));
  fs.mkdirSync(path.join(root, "docs"));
  fs.mkdirSync(path.join(root, "assets"));
  fs.mkdirSync(path.join(root, "examples"));
  fs.writeFileSync(path.join(root, "docs", "guide.md"), "# Guide\n");
  fs.writeFileSync(path.join(root, "assets", "logo.svg"), "<svg/>\n");
  fs.writeFileSync(path.join(root, "LICENSE"), "MIT\n");
});

after(() => {
  fs.rmSync(root, { recursive: true, force: true });
});

function rewrite(markdown) {
  return rewriteReadme(markdown, { root, repo: REPO, sha: SHA }).text;
}

test("a markdown link points at the file on GitHub", () => {
  assert.equal(rewrite("See [the guide](docs/guide.md)."), `See [the guide](${BLOB}/docs/guide.md).`);
});

test("a markdown link with a title and a leading ./ is rewritten", () => {
  assert.equal(rewrite('[g](./docs/guide.md "Guide")'), `[g](${BLOB}/docs/guide.md "Guide")`);
});

test("a markdown image points at the raw file", () => {
  assert.equal(rewrite("![logo](assets/logo.svg)"), `![logo](${RAW}/assets/logo.svg)`);
});

test("an image inside a link gets a raw URL and the link a blob URL", () => {
  assert.equal(
    rewrite("[![logo](assets/logo.svg)](LICENSE)"),
    `[![logo](${RAW}/assets/logo.svg)](${BLOB}/LICENSE)`,
  );
});

test("HTML src and href are rewritten", () => {
  assert.equal(
    rewrite('<a href="LICENSE"><img src="assets/logo.svg" alt="x"></a>'),
    `<a href="${BLOB}/LICENSE"><img src="${RAW}/assets/logo.svg" alt="x"></a>`,
  );
  assert.equal(rewrite("<img src='assets/logo.svg'>"), `<img src='${RAW}/assets/logo.svg'>`);
});

test("a directory link uses /tree/, with or without a trailing slash", () => {
  assert.equal(rewrite("[ex](examples/)"), `[ex](${TREE}/examples/)`);
  assert.equal(rewrite("[ex](examples)"), `[ex](${TREE}/examples)`);
  assert.equal(rewrite('<a href="docs/">docs</a>'), `<a href="${TREE}/docs/">docs</a>`);
});

test("an anchor-only link is left alone", () => {
  const md = '[up](#install) and <a href="#top">top</a>';
  assert.equal(rewrite(md), md);
});

test("the #fragment after a path is kept", () => {
  assert.equal(rewrite("[init](docs/guide.md#init)"), `[init](${BLOB}/docs/guide.md#init)`);
  assert.equal(rewrite('<a href="docs/guide.md#init">x</a>'), `<a href="${BLOB}/docs/guide.md#init">x</a>`);
});

test("absolute URLs and mailto: are left alone", () => {
  const md = [
    "[a](https://example.com/docs/guide.md)",
    "[b](http://example.com)",
    "[c](mailto:dev@acme.test)",
    '<a href="https://acme.test/x"><img src="https://img.acme.test/badge.svg"></a>',
    "![d](https://acme.test/missing.png)",
  ].join("\n");
  assert.equal(rewrite(md), md);
});

test("fenced code blocks are left alone", () => {
  const md = [
    "```md",
    "[missing](nope.md) ![x](nope.png) <img src=\"nope.png\">",
    "```",
    "~~~~",
    "[missing](nope.md)",
    "```",
    "still code",
    "~~~~",
    "[g](docs/guide.md)",
  ].join("\n");
  const want = md.replace("[g](docs/guide.md)", `[g](${BLOB}/docs/guide.md)`);
  assert.equal(rewrite(md), want);
});

test("inline code is left alone, also as a link label", () => {
  const md = "Write `[x](nope.md)` or ``<img src=\"nope.png\">``, see [`guide`](docs/guide.md).";
  const want = md.replace("](docs/guide.md)", `](${BLOB}/docs/guide.md)`);
  assert.equal(rewrite(md), want);
});

test("a missing target fails and names every broken link with its line", () => {
  assert.throws(
    () => rewrite("[a](docs/missing.md)\n![b](assets/missing.png)\n<a href=\"nope/\">c</a>"),
    (err) => {
      assert.match(err.message, /README\.md:1: "docs\/missing\.md" does not exist/);
      assert.match(err.message, /README\.md:2: "assets\/missing\.png" does not exist/);
      assert.match(err.message, /README\.md:3: "nope\/" does not exist/);
      return true;
    },
  );
});

test("a file with a trailing slash, a directory as an image and ../ fail", () => {
  assert.throws(() => rewrite("[l](LICENSE/)"), /"LICENSE\/" ends with \/ but is not a directory/);
  assert.throws(() => rewrite("![d](assets)"), /"assets" is a directory, not an image/);
  assert.throws(() => rewrite("[up](../outside.md)"), /points outside the repository/);
});

test("a relative reference definition fails, an absolute one is fine", () => {
  assert.throws(() => rewrite("[g]: docs/guide.md"), /reference definition "docs\/guide\.md" is relative/);
  const md = "[g]: https://acme.test/guide";
  assert.equal(rewrite(md), md);
});

test("the sha must be a full commit sha", () => {
  for (const sha of [undefined, "", "HEAD", "0123abc"]) {
    assert.throws(() => rewriteReadme("x", { root, repo: REPO, sha }), /40 lowercase hex characters/);
  }
});

test("the rewrites are listed with their lines", () => {
  const { rewrites } = rewriteReadme("x\n[g](docs/guide.md)", { root, repo: REPO, sha: SHA });
  assert.deepEqual(rewrites, [{ line: 2, from: "docs/guide.md", to: `${BLOB}/docs/guide.md` }]);
});

test("each GitHub alert marker becomes a bold label", () => {
  const cases = {
    NOTE: "Note",
    tip: "Tip",
    Important: "Important",
    WARNING: "Warning",
    caution: "Caution",
  };
  for (const [marker, label] of Object.entries(cases)) {
    assert.equal(rewrite(`> [!${marker}]\n> Text.`), `> **${label}**\n> Text.`);
  }
  assert.equal(rewrite("  >[!NOTE]  \n> Text."), "  >**Note**  \n> Text.");
});

test("the rest of an alert quote is left alone", () => {
  const rest = "> devusher is in `[!NOTE]` [early](docs/guide.md) development;\n> see [!TIP] below.\n";
  const { text, alerts } = rewriteReadme(`intro\n\n> [!NOTE]\n${rest}`, { root, repo: REPO, sha: SHA });
  assert.equal(
    text,
    `intro\n\n> **Note**\n${rest.replace("(docs/guide.md)", `(${BLOB}/docs/guide.md)`)}`,
  );
  assert.deepEqual(alerts, [{ line: 3, from: "[!NOTE]", to: "**Note**" }]);
});

test("an alert marker inside a code fence or not alone on its line is left alone", () => {
  const md = "```md\n> [!NOTE]\n> Text.\n```\n> [!NOTE] text\n> [!FYI]\n[!NOTE]";
  assert.equal(rewrite(md), md);
});

test("githubRepo reads the package.json repository forms", () => {
  assert.equal(githubRepo({ type: "git", url: "git+https://github.com/acme/widget.git" }), REPO);
  assert.equal(githubRepo("https://github.com/acme/widget"), REPO);
  assert.equal(githubRepo("github:acme/widget"), REPO);
  assert.equal(githubRepo("acme/widget"), REPO);
  assert.throws(() => githubRepo(undefined), /has no "repository" field/);
  assert.throws(() => githubRepo("https://gitlab.com/acme/widget"), /is not a GitHub repository/);
});

test("every relative link of the repository README resolves", () => {
  const markdown = fs.readFileSync(path.join(REPO_ROOT, "README.md"), "utf8");
  const { text, rewrites } = rewriteReadme(markdown, { root: REPO_ROOT, repo: REPO, sha: SHA });
  assert.ok(rewrites.length > 0);
  for (const r of rewrites) {
    assert.ok(text.includes(r.to));
  }
});

test("the script without a sha prints its usage and exits 1", () => {
  const result = spawnSync(process.execPath, [SCRIPT], { encoding: "utf8" });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /usage: node scripts\/npm-readme\.js <commit sha>/);
});
