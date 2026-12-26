# Launch devusher next to your dev command

[← Documentation](README.md)

devusher only observes: it never starts, stops or restarts your apps. It is a separate process,
so any way of running a second process next to your dev command works: a second terminal, or the
tool that already starts your apps.

Before you start:

- Create the config at the repo root, for example with `pnpm devusher init` (see
  [Command line](cli.md#init)), and check it once:

  ```sh
  pnpm devusher --check
  ```

- Install devusher as a dev dependency of the root package (`pnpm add -D devusher`). In a
  terminal, run it as `pnpm devusher` (npm: `npx devusher`); no script is needed. The scripts
  below write plain `devusher`: package scripts find it in `node_modules/.bin`, also in a
  workspace package such as `tools/devusher` below. A source build still needs `target/release`
  of your devusher checkout on your `PATH`, or the absolute path to the binary in the scripts
  below.

## Two terminals

The simplest way, with nothing to configure: your dev command in one terminal, devusher in the
other.

```sh
# terminal 1
pnpm dev        # or whatever starts your apps

# terminal 2
pnpm devusher
```

Services that are not up yet show as red, and their tabs load by themselves as soon as they
answer. Closing the devusher window does not touch the apps, and stopping the apps does not close
devusher.

## With Turborepo

devusher can be one more persistent task in `turbo dev`: one command starts your apps and opens
the devusher window next to them. devusher still only observes: Turbo starts and stops the apps,
devusher just shows them.

Both ways below were tried with Turborepo 2.11 and pnpm 10 on macOS, in a pnpm workspace with
two apps. Pick one.

### Option 1: a root task

Root `package.json`:

```json
{
  "scripts": {
    "dev": "turbo run dev //#devusher",
    "devusher": "devusher"
  }
}
```

`turbo.json`:

```json
{
  "tasks": {
    "dev": { "cache": false, "persistent": true },
    "//#devusher": { "cache": false, "persistent": true }
  }
}
```

Then start everything with:

```sh
turbo run dev //#devusher   # or: pnpm dev, with the "dev" script above
```

A root task runs in the repo root, so devusher reads `./devusher.json`. To use another file, put
the path in the script: `"devusher": "devusher config/devusher.json"`.

With this task in `turbo.json`, `turbo devusher` (or `turbo run //#devusher`) runs devusher alone,
and arguments go after `--`: `turbo devusher -- --list`. Without it, Turbo stops with
`Could not find task`.

### Option 2: a workspace package

A small package, for example `tools/devusher/package.json`, whose `dev` script runs devusher:

```json
{
  "name": "@acme/devusher",
  "private": true,
  "scripts": {
    "dev": "devusher"
  }
}
```

Add its directory to the workspace (`pnpm-workspace.yaml`, or `workspaces` in package.json):

```yaml
packages:
  - 'apps/*'
  - 'tools/*'
```

With the usual `dev` task in `turbo.json`:

```json
{
  "tasks": {
    "dev": { "cache": false, "persistent": true }
  }
}
```

a plain `turbo dev` starts it with the apps. The task runs in the package directory
(`tools/devusher`); devusher does not find a config there, so it looks in the parent directories
up to the repository root and uses the one two levels up (`../../devusher.json`). Giving the path
explicitly still works: `"dev": "devusher ../../devusher.json"`, relative to the package directory.
`devusher init` lists this package under "No port found"; that is expected, do not add it to
`devusher.json`.

### What happens

| You do | Result |
|---|---|
| `turbo dev` (or `turbo run dev //#devusher`) | The apps start and the devusher window opens next to them. Turbo does not complain about the persistent task. |
| Quit devusher (close its window, or `Cmd+Q` on macOS) | devusher exits with code 0, so only its task ends and Turbo counts it as successful. The apps keep running. Turbo does not restart devusher: run `pnpm devusher` in another terminal to open it again. |
| `Ctrl+C` in the Turbo terminal | Turbo stops every task, devusher included; devusher exits within about a second. |

Turbo's TUI (`--ui=tui`) works too (tried with option 2): devusher is one more task in its list.
`--ui=stream` gives plain prefixed lines.

### Caveats

- **A broken config stops everything.** If devusher exits with an error (for example exit code 1
  for an invalid `devusher.json`), Turbo treats it as a failed task and stops the whole run, apps
  included. Run `pnpm devusher --check` after editing the config, or start Turbo with `--continue`:
  the apps then keep running and Turbo prints `command finished with error, but continuing...`.
  `--continue` applies to every task, not only devusher's.
- **Turbo prefixes devusher's output.** Config errors, warnings and `--verbose` lines appear in
  the Turbo log as `//:devusher: devusher: ...` (root task) or `@acme/devusher:dev: devusher: ...`
  (package), like the output of any other task.
- **pnpm adds a few lines on Ctrl+C.** Each stopped task prints `ELIFECYCLE Command failed.`, and a
  package without dependencies such as `tools/devusher` can print `WARN Local package.json exists,
  but node_modules missing`. Both are harmless.

## With other tools

The forms below were tried with pnpm 10 and concurrently 9 on macOS, in a pnpm workspace with two
apps, with the command started from the repo root. In every one, `Ctrl+C` stops the apps and
devusher together.

### concurrently

With `concurrently` as a devDependency of the root package, the root `package.json`:

```json
{
  "scripts": {
    "dev": "concurrently \"pnpm -r --parallel dev\" \"devusher\""
  }
}
```

`pnpm dev` starts the apps and devusher. Quitting devusher ends only its command
(`[1] devusher exited with code 0`); the apps keep running. A broken config prints devusher's
error and the apps keep running too.

Leave out `-k` (`--kill-others`): with it, quitting devusher stops the apps as well
(`Sending SIGTERM to other processes..`). `--kill-others-on-fail` keeps the apps running when you
quit devusher, but stops them when devusher fails on a broken config.

### pnpm alone

No extra tool is needed. Either run devusher next to the apps from the root script (shell syntax,
`&` and `wait`):

```json
{
  "scripts": {
    "dev": "pnpm -r --parallel dev & devusher; wait"
  }
}
```

The `wait` matters: it keeps `pnpm dev` running after you quit devusher, so the apps stay up and
`Ctrl+C` still reaches them. A broken config ends only devusher.

This form needs a POSIX shell. On Windows, pnpm and npm run scripts with `cmd.exe` by default,
which has no `wait` and runs the commands around `&` one after the other; use another way there.

Or use the workspace package from [Option 2](#option-2-a-workspace-package) (`tools/devusher`,
with `"dev": "devusher"`, which finds `../../devusher.json`) and run every `dev` script:

```json
{
  "scripts": {
    "dev": "pnpm -r --parallel --no-bail dev"
  }
}
```

Quitting devusher ends only its script (`tools/devusher dev: Done`). Without `--no-bail`, a
broken config stops the apps too (`ERR_PNPM_RECURSIVE_RUN_FIRST_FAIL`).
