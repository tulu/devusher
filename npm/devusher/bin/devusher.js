#!/usr/bin/env node
"use strict";

const fs = require("fs");
const os = require("os");
const path = require("path");
const { spawn } = require("child_process");

const REPO_URL = "https://github.com/tulu/devusher";
// The binary for <platform>-<arch> is in the optional dependency @devusher/<platform>-<arch>.
const SCOPE = "@devusher";
const SUPPORTED = ["darwin-arm64", "darwin-x64", "linux-x64", "win32-x64"];
const FORWARDED_SIGNALS = ["SIGINT", "SIGTERM", "SIGHUP"];

function isFile(file) {
  try {
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
}

function tryResolve(resolve, request) {
  try {
    return resolve(request);
  } catch {
    return null;
  }
}

// Finds the devusher binary without running anything. `resolve` behaves like
// `require.resolve`. Returns `{ path }` or `{ error }` (one line, without a newline).
function resolveBinary({ platform, arch, env, resolve }) {
  const override = env.DEVUSHER_BINARY;
  if (override) {
    if (!path.isAbsolute(override)) {
      return {
        error: `devusher: DEVUSHER_BINARY must be an absolute path, got ${JSON.stringify(override)}`,
      };
    }
    if (!isFile(override)) {
      return {
        error: `devusher: DEVUSHER_BINARY is ${JSON.stringify(override)}, but there is no file there`,
      };
    }
    return { path: override };
  }

  const target = `${platform}-${arch}`;
  const pkg = `${SCOPE}/${target}`;
  const file = platform === "win32" ? "devusher.exe" : "devusher";
  const binary = tryResolve(resolve, `${pkg}/bin/${file}`);
  if (binary) {
    return { path: binary };
  }
  if (tryResolve(resolve, `${pkg}/package.json`)) {
    return {
      error: `devusher: broken install: ${pkg} is installed but has no bin/${file}. Reinstall devusher (remove node_modules and install again).`,
    };
  }
  if (SUPPORTED.includes(target)) {
    return {
      error: `devusher: ${pkg} is not installed (an optional dependency of devusher). Reinstall devusher without skipping optional dependencies. See ${REPO_URL}`,
    };
  }
  if (target === "win32-arm64") {
    return {
      error: `devusher: no prebuilt binary for win32-arm64: only x64 builds exist for Windows. With an x64 build of Node, npm installs ${SCOPE}/win32-x64 instead, which then runs under emulation; that is untested. See ${REPO_URL}`,
    };
  }
  return {
    error: `devusher: no prebuilt binary for ${target} (supported: ${SUPPORTED.join(", ")}). See ${REPO_URL}`,
  };
}

function spawnErrorMessage(file, err) {
  if (err.code === "EACCES") {
    return `devusher: cannot run ${file}: permission denied (is it executable?)`;
  }
  if (err.code === "ENOENT") {
    return `devusher: cannot run ${file}: file not found`;
  }
  return `devusher: cannot run ${file}: ${err.message}`;
}

function main() {
  const result = resolveBinary({
    platform: process.platform,
    arch: process.arch,
    env: process.env,
    resolve: require.resolve,
  });
  if (result.error) {
    process.stderr.write(`${result.error}\n`);
    process.exit(1);
  }

  const child = spawn(result.path, process.argv.slice(2), { stdio: "inherit" });

  const handlers = new Map();
  for (const signal of FORWARDED_SIGNALS) {
    const handler = () => {
      try {
        child.kill(signal);
      } catch {
        // The child is already gone; its exit event follows.
      }
    };
    handlers.set(signal, handler);
    process.on(signal, handler);
  }
  const removeHandlers = () => {
    for (const [signal, handler] of handlers) {
      process.removeListener(signal, handler);
    }
  };

  child.on("error", (err) => {
    removeHandlers();
    process.stderr.write(`${spawnErrorMessage(result.path, err)}\n`);
    process.exit(1);
  });

  child.on("exit", (code, signal) => {
    removeHandlers();
    if (signal) {
      process.kill(process.pid, signal);
      // Node ignores some signals (SIGPIPE); fall back to the shell convention.
      setTimeout(() => process.exit(128 + (os.constants.signals[signal] || 0)), 1000);
      return;
    }
    process.exit(code);
  });
}

if (require.main === module) {
  main();
}

module.exports = { resolveBinary };
