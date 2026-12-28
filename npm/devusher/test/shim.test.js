"use strict";

const assert = require("node:assert/strict");
const { spawn, spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test, before, after } = require("node:test");

const { resolveBinary } = require("../bin/devusher.js");

const SHIM = path.join(__dirname, "..", "bin", "devusher.js");
// These run a /bin/sh fake binary or rely on POSIX signals and file modes.
const POSIX_ONLY = process.platform === "win32" && "needs /bin/sh and POSIX signals";

let tmp;
let fakeBinary;
let fakeScript;

before(() => {
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "devusher-shim-test-"));
  fakeBinary = path.join(tmp, "devusher");
  fs.writeFileSync(
    fakeBinary,
    [
      "#!/bin/sh",
      'printf "%s\\n" "$@"',
      'if [ "$FAKE_MODE" = "sleep" ]; then exec sleep 30; fi',
      'if [ "$FAKE_MODE" = "term-self" ]; then kill -TERM $$; fi',
      'exit "${FAKE_EXIT:-0}"',
      "",
    ].join("\n"),
    { mode: 0o755 },
  );
  fakeScript = path.join(tmp, "fake-devusher.js");
  fs.writeFileSync(
    fakeScript,
    [
      'for (const arg of process.argv.slice(2)) process.stdout.write(arg + "\\n");',
      'process.exitCode = Number(process.env.FAKE_EXIT || "0");',
      "",
    ].join("\n"),
  );
});

after(() => {
  fs.rmSync(tmp, { recursive: true, force: true });
});

function noResolve(request) {
  const err = new Error(`Cannot find module '${request}'`);
  err.code = "MODULE_NOT_FOUND";
  throw err;
}

function runShim(args, env) {
  return spawnSync(process.execPath, [SHIM, ...args], {
    env: { ...process.env, DEVUSHER_BINARY: fakeBinary, ...env },
    encoding: "utf8",
  });
}

test("DEVUSHER_BINARY wins over the platform package", () => {
  const result = resolveBinary({
    platform: "darwin",
    arch: "arm64",
    env: { DEVUSHER_BINARY: fakeBinary },
    resolve: () => assert.fail("resolve must not be called"),
  });
  assert.deepEqual(result, { path: fakeBinary });
});

test("DEVUSHER_BINARY pointing to a missing file is an error", () => {
  const missing = path.join(tmp, "nope");
  const result = resolveBinary({
    platform: "darwin",
    arch: "arm64",
    env: { DEVUSHER_BINARY: missing },
    resolve: () => assert.fail("resolve must not be called"),
  });
  assert.equal(
    result.error,
    `devusher: DEVUSHER_BINARY is ${JSON.stringify(missing)}, but there is no file there`,
  );
});

test("DEVUSHER_BINARY must be absolute", () => {
  const result = resolveBinary({
    platform: "darwin",
    arch: "arm64",
    env: { DEVUSHER_BINARY: "target/release/devusher" },
    resolve: noResolve,
  });
  assert.match(result.error, /^devusher: DEVUSHER_BINARY must be an absolute path/);
});

test("the binary of the platform package is found", () => {
  const requests = [];
  const result = resolveBinary({
    platform: "darwin",
    arch: "arm64",
    env: {},
    resolve: (request) => {
      requests.push(request);
      return `/repo/node_modules/${request}`;
    },
  });
  assert.deepEqual(result, { path: "/repo/node_modules/@devusher/darwin-arm64/bin/devusher" });
  assert.deepEqual(requests, ["@devusher/darwin-arm64/bin/devusher"]);
});

test("the binary of the Intel platform package is found", () => {
  const requests = [];
  const result = resolveBinary({
    platform: "darwin",
    arch: "x64",
    env: {},
    resolve: (request) => {
      requests.push(request);
      return `/repo/node_modules/${request}`;
    },
  });
  assert.deepEqual(result, { path: "/repo/node_modules/@devusher/darwin-x64/bin/devusher" });
  assert.deepEqual(requests, ["@devusher/darwin-x64/bin/devusher"]);
});

test("a missing platform package on a supported platform says it is not installed", () => {
  const result = resolveBinary({ platform: "darwin", arch: "arm64", env: {}, resolve: noResolve });
  assert.equal(
    result.error,
    "devusher: @devusher/darwin-arm64 is not installed (an optional dependency of devusher). Reinstall devusher without skipping optional dependencies. See https://github.com/tulu/devusher",
  );
});

test("a missing Intel platform package says it is not installed", () => {
  const result = resolveBinary({ platform: "darwin", arch: "x64", env: {}, resolve: noResolve });
  assert.equal(
    result.error,
    "devusher: @devusher/darwin-x64 is not installed (an optional dependency of devusher). Reinstall devusher without skipping optional dependencies. See https://github.com/tulu/devusher",
  );
});

test("an Intel platform package without its binary is a broken install", () => {
  const result = resolveBinary({
    platform: "darwin",
    arch: "x64",
    env: {},
    resolve: (request) =>
      request.endsWith("/package.json") ? `/repo/node_modules/${request}` : noResolve(request),
  });
  assert.match(result.error, /^devusher: broken install: @devusher\/darwin-x64 /);
});

test("a platform package without its binary is a broken install", () => {
  const result = resolveBinary({
    platform: "darwin",
    arch: "arm64",
    env: {},
    resolve: (request) =>
      request.endsWith("/package.json") ? `/repo/node_modules/${request}` : noResolve(request),
  });
  assert.match(result.error, /^devusher: broken install: @devusher\/darwin-arm64 /);
  assert.match(result.error, /Reinstall devusher/);
});

test("the binary of the Linux platform package is found", () => {
  const requests = [];
  const result = resolveBinary({
    platform: "linux",
    arch: "x64",
    env: {},
    resolve: (request) => {
      requests.push(request);
      return `/repo/node_modules/${request}`;
    },
  });
  assert.deepEqual(result, { path: "/repo/node_modules/@devusher/linux-x64/bin/devusher" });
  assert.deepEqual(requests, ["@devusher/linux-x64/bin/devusher"]);
});

test("a missing Linux platform package says it is not installed", () => {
  const result = resolveBinary({ platform: "linux", arch: "x64", env: {}, resolve: noResolve });
  assert.equal(
    result.error,
    "devusher: @devusher/linux-x64 is not installed (an optional dependency of devusher). Reinstall devusher without skipping optional dependencies. See https://github.com/tulu/devusher",
  );
});

test("the binary of the Windows platform package is devusher.exe", () => {
  const requests = [];
  const result = resolveBinary({
    platform: "win32",
    arch: "x64",
    env: {},
    resolve: (request) => {
      requests.push(request);
      return `/repo/node_modules/${request}`;
    },
  });
  assert.deepEqual(result, { path: "/repo/node_modules/@devusher/win32-x64/bin/devusher.exe" });
  assert.deepEqual(requests, ["@devusher/win32-x64/bin/devusher.exe"]);
});

test("a missing Windows platform package says it is not installed", () => {
  const result = resolveBinary({ platform: "win32", arch: "x64", env: {}, resolve: noResolve });
  assert.equal(
    result.error,
    "devusher: @devusher/win32-x64 is not installed (an optional dependency of devusher). Reinstall devusher without skipping optional dependencies. See https://github.com/tulu/devusher",
  );
});

test("a Windows platform package without devusher.exe is a broken install", () => {
  const result = resolveBinary({
    platform: "win32",
    arch: "x64",
    env: {},
    resolve: (request) =>
      request.endsWith("/package.json") ? `/repo/node_modules/${request}` : noResolve(request),
  });
  assert.match(
    result.error,
    /^devusher: broken install: @devusher\/win32-x64 is installed but has no bin\/devusher\.exe\. /,
  );
});

test("the platform packages looked up are the optional dependencies of devusher", () => {
  const { optionalDependencies } = require("../package.json");
  const looked = [
    ["darwin", "arm64"],
    ["darwin", "x64"],
    ["linux", "x64"],
    ["win32", "x64"],
  ].map(([platform, arch]) => {
    const requests = [];
    resolveBinary({
      platform,
      arch,
      env: {},
      resolve: (request) => {
        requests.push(request);
        return `/repo/node_modules/${request}`;
      },
    });
    return requests[0].replace(/\/bin\/[^/]+$/, "");
  });
  assert.deepEqual(looked, [
    "@devusher/darwin-arm64",
    "@devusher/darwin-x64",
    "@devusher/linux-x64",
    "@devusher/win32-x64",
  ]);
  assert.deepEqual(Object.keys(optionalDependencies).sort(), looked);
});

test("DEVUSHER_BINARY also wins on Windows", () => {
  const result = resolveBinary({
    platform: "win32",
    arch: "x64",
    env: { DEVUSHER_BINARY: fakeBinary },
    resolve: () => assert.fail("resolve must not be called"),
  });
  assert.deepEqual(result, { path: fakeBinary });
});

test("Windows on ARM64 says only x64 builds exist and that emulation is untested", () => {
  const result = resolveBinary({ platform: "win32", arch: "arm64", env: {}, resolve: noResolve });
  assert.equal(
    result.error,
    "devusher: no prebuilt binary for win32-arm64: only x64 builds exist for Windows. With an x64 build of Node, npm installs @devusher/win32-x64 instead, which then runs under emulation; that is untested. See https://github.com/tulu/devusher",
  );
});

test("an unsupported platform names the supported ones", () => {
  const result = resolveBinary({ platform: "linux", arch: "arm64", env: {}, resolve: noResolve });
  assert.equal(
    result.error,
    "devusher: no prebuilt binary for linux-arm64 (supported: darwin-arm64, darwin-x64, linux-x64, win32-x64). See https://github.com/tulu/devusher",
  );
});

test("an unsupported macOS architecture is not mistaken for a supported one", () => {
  const result = resolveBinary({ platform: "darwin", arch: "ia32", env: {}, resolve: noResolve });
  assert.match(result.error, /^devusher: no prebuilt binary for darwin-ia32 /);
});

test("an unsupported Windows architecture names the supported ones", () => {
  const result = resolveBinary({ platform: "win32", arch: "ia32", env: {}, resolve: noResolve });
  assert.match(result.error, /^devusher: no prebuilt binary for win32-ia32 \(supported: .*win32-x64\)/);
});

test("the arguments and the exit code pass through on every platform", () => {
  const result = runShim([fakeScript, "--check", "a b", ""], {
    DEVUSHER_BINARY: process.execPath,
    FAKE_EXIT: "3",
  });
  assert.equal(result.stdout, "--check\na b\n\n");
  assert.equal(result.stderr, "");
  assert.equal(result.status, 3);
  assert.equal(result.signal, null);
});

test("the shim passes the arguments and the exit code through, silently", { skip: POSIX_ONLY }, () => {
  const result = runShim(["--check", "a b", ""], { FAKE_EXIT: "3" });
  assert.equal(result.stdout, "--check\na b\n\n");
  assert.equal(result.stderr, "");
  assert.equal(result.status, 3);
  assert.equal(result.signal, null);
});

test("a child killed by SIGTERM makes the shim die by SIGTERM", { skip: POSIX_ONLY }, () => {
  const result = runShim([], { FAKE_MODE: "term-self" });
  assert.equal(result.status, null);
  assert.equal(result.signal, "SIGTERM");
});

test("SIGTERM sent to the shim reaches the child", { skip: POSIX_ONLY }, async () => {
  const shim = spawn(process.execPath, [SHIM, "ready"], {
    env: { ...process.env, DEVUSHER_BINARY: fakeBinary, FAKE_MODE: "sleep" },
    stdio: ["ignore", "pipe", "pipe"],
  });
  await new Promise((resolve) => shim.stdout.once("data", resolve));
  shim.kill("SIGTERM");
  const [code, signal] = await new Promise((resolve) =>
    shim.on("exit", (...args) => resolve(args)),
  );
  assert.equal(code, null);
  assert.equal(signal, "SIGTERM");
});

test("a binary that cannot be run prints one line and exits with 1", { skip: POSIX_ONLY }, () => {
  const notExecutable = path.join(tmp, "not-executable");
  fs.writeFileSync(notExecutable, "#!/bin/sh\n", { mode: 0o644 });
  const result = runShim([], { DEVUSHER_BINARY: notExecutable });
  assert.equal(result.status, 1);
  assert.equal(
    result.stderr,
    `devusher: cannot run ${notExecutable}: permission denied (is it executable?)\n`,
  );
});
