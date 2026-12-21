use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::config::Config;

/// An in-memory directory: files by path, and every directory that holds
/// them (plus empty ones).
#[derive(Default)]
struct Memory {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
}

impl Memory {
    fn new(files: &[(&str, &str)]) -> Memory {
        let mut tree = Memory::default();
        for (path, text) in files {
            tree.file(path, text.as_bytes());
        }
        tree
    }

    fn file(&mut self, path: &str, bytes: &[u8]) {
        self.files.insert(path.to_string(), bytes.to_vec());
        if let Some((dir, _)) = path.rsplit_once('/') {
            self.dir(dir);
        }
    }

    fn dir(&mut self, dir: &str) {
        let mut path = String::new();
        for segment in dir.split('/') {
            path = join(&path, segment);
            self.dirs.insert(path.clone());
        }
    }
}

impl Tree for Memory {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }

    fn subdirs(&self, dir: &str) -> Vec<String> {
        // Reversed, to show the order comes from `expand`, not the tree.
        self.dirs
            .iter()
            .rev()
            .filter_map(|path| match path.rsplit_once('/') {
                Some((parent, name)) if parent == dir => Some(name.to_string()),
                None if dir.is_empty() => Some(path.clone()),
                _ => None,
            })
            .collect()
    }

    fn is_dir(&self, path: &str) -> bool {
        path.is_empty() || self.dirs.contains(path)
    }

    fn is_file(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }
}

fn package(name: &str, dev: &str) -> String {
    format!(r#"{{"name":"{name}","scripts":{{"dev":"{dev}","build":"tsc"}}}}"#)
}

fn pkg(dir: &str, name: Option<&str>, dev: Option<&str>) -> Package {
    Package {
        dir: dir.to_string(),
        name: name.map(str::to_string),
        dev: dev.map(str::to_string),
    }
}

fn names(detection: &Detection) -> Vec<&str> {
    detection.services.iter().map(|s| s.name.as_str()).collect()
}

// --- pnpm-workspace.yaml ---

#[test]
fn pnpm_packages_reads_plain_and_quoted_entries() {
    let text = "packages:\n  - 'apps/*'\n  - \"packages/*\"\n  - tools/devusher\n";
    assert_eq!(
        pnpm_packages(text),
        Ok(vec![
            "apps/*".to_string(),
            "packages/*".to_string(),
            "tools/devusher".to_string()
        ])
    );
}

#[test]
fn pnpm_packages_ignores_comments_blank_lines_and_other_keys() {
    let text = "\u{feff}# workspace\r\nonlyBuiltDependencies:\r\n  - esbuild\r\n\r\npackages:\r\n  # apps first\r\n  - apps/*   # the apps\r\n\r\n  - 'tools/*' # tools\r\ncatalog:\r\n  react: ^19\r\n  - nope\r\n";
    assert_eq!(
        pnpm_packages(text),
        Ok(vec!["apps/*".to_string(), "tools/*".to_string()])
    );
}

#[test]
fn pnpm_packages_accepts_a_list_at_column_zero() {
    assert_eq!(
        pnpm_packages("packages:\n- apps/*\n-\t'web'\nother: 1\n- ignored\n"),
        Ok(vec!["apps/*".to_string(), "web".to_string()])
    );
}

#[test]
fn pnpm_packages_keeps_exclusions_and_double_stars_for_the_caller() {
    assert_eq!(
        pnpm_packages("packages:\n  - '!**/test/**'\n  - packages/**\n"),
        Ok(vec!["!**/test/**".to_string(), "packages/**".to_string()])
    );
}

#[test]
fn pnpm_packages_without_the_key_is_empty() {
    assert_eq!(pnpm_packages(""), Ok(vec![]));
    assert_eq!(pnpm_packages("catalog:\n  react: ^19\n"), Ok(vec![]));
    assert_eq!(pnpm_packages("  packages:\n    - apps/*\n"), Ok(vec![]));
    assert_eq!(pnpm_packages("packages: # none yet\n"), Ok(vec![]));
}

#[test]
fn pnpm_packages_rejects_what_it_does_not_read() {
    for text in [
        "packages: ['apps/*']\n",
        "packages: apps/*\n",
        "packages:\n  - apps/*\n  nested: true\n",
    ] {
        assert!(pnpm_packages(text).is_err(), "{text:?}");
    }
}

#[test]
fn yaml_scalar_handles_quotes_and_comments() {
    assert_eq!(yaml_scalar("apps/*"), "apps/*");
    assert_eq!(yaml_scalar("apps/* # c"), "apps/*");
    assert_eq!(yaml_scalar("apps/#x"), "apps/#x");
    assert_eq!(yaml_scalar("'apps/*' # c"), "apps/*");
    assert_eq!(yaml_scalar("\"a b\""), "a b");
    // Unterminated or followed by text: kept as written, rejected later.
    assert_eq!(yaml_scalar("'apps/*"), "'apps/*");
    assert_eq!(yaml_scalar("'a' b"), "'a' b");
    assert_eq!(
        workspace_pattern("'apps/*"),
        Err(PatternProblem::Unsupported)
    );
}

// --- package.json workspaces ---

#[test]
fn npm_workspaces_reads_an_array_or_an_object() {
    assert_eq!(
        npm_workspaces(br#"{"workspaces":["apps/*","tools/x"]}"#),
        Ok(vec!["apps/*".to_string(), "tools/x".to_string()])
    );
    assert_eq!(
        npm_workspaces(br#"{"workspaces":{"packages":["apps/*"],"nohoist":["x"]}}"#),
        Ok(vec!["apps/*".to_string()])
    );
    assert_eq!(npm_workspaces(br#"{"name":"acme"}"#), Ok(vec![]));
    assert_eq!(npm_workspaces(br#"{"workspaces":null}"#), Ok(vec![]));
}

#[test]
fn npm_workspaces_rejects_other_shapes() {
    assert_eq!(npm_workspaces(b"{"), Err("not valid JSON"));
    for text in [
        r#"{"workspaces":"apps/*"}"#,
        r#"{"workspaces":{"nohoist":[]}}"#,
        r#"{"workspaces":["apps/*",1]}"#,
    ] {
        assert!(npm_workspaces(text.as_bytes()).is_err(), "{text}");
    }
}

// --- patterns and expansion ---

#[test]
fn workspace_pattern_accepts_directories_and_whole_segment_stars() {
    for (raw, pattern) in [
        ("apps/*", "apps/*"),
        ("./apps/*", "apps/*"),
        ("apps/web/", "apps/web"),
        ("tools/devusher", "tools/devusher"),
        ("a/b/*", "a/b/*"),
        ("*", "*"),
        ("adapters/*/*", "adapters/*/*"),
        ("apps/*/web", "apps/*/web"),
        ("*/web", "*/web"),
        ("*/*", "*/*"),
        ("./plugins/*/*/", "plugins/*/*"),
    ] {
        assert_eq!(workspace_pattern(raw), Ok(pattern.to_string()), "{raw}");
    }
}

#[test]
fn workspace_pattern_rejects_the_rest_with_a_reason() {
    use PatternProblem::*;
    for (raw, problem) in [
        ("!apps/legacy", Exclusion),
        ("!**/test/**", Exclusion),
        ("packages/**", DoubleStar),
        ("**", DoubleStar),
        (".", Root),
        ("./", Root),
        ("../shared", Outside),
        ("apps/../../x", Outside),
        ("/abs/apps", Outside),
        ("C:/apps", Outside),
        ("apps\\web", Outside),
        ("apps/**/web", DoubleStar),
        ("apps/*-web", Unsupported),
        ("pkg-*", Unsupported),
        ("adapters/pkg-*/*", Unsupported),
        ("*web/*", Unsupported),
        ("apps/w?b", Unsupported),
        ("apps/?/web", Unsupported),
        ("apps/[ab]", Unsupported),
        ("apps/{a,b}", Unsupported),
        ("apps/*/{a,b}", Unsupported),
        ("apps//web", Unsupported),
        ("apps/./web", Unsupported),
        ("", Unsupported),
    ] {
        assert_eq!(workspace_pattern(raw), Err(problem), "{raw}");
    }
}

#[test]
fn unsupported_patterns_say_what_is_supported() {
    assert_eq!(
        PatternProblem::Unsupported.to_string(),
        "only directories and whole-segment * are supported"
    );
    let skipped = Skipped::Pattern {
        file: PNPM_WORKSPACE,
        pattern: "apps/pkg-*".to_string(),
        problem: PatternProblem::Unsupported,
    };
    assert_eq!(
        skipped.to_string(),
        "pnpm-workspace.yaml: \"apps/pkg-*\" (only directories and whole-segment * are supported)"
    );
}

#[test]
fn expand_lists_existing_package_directories_sorted() {
    let mut tree = Memory::new(&[]);
    for dir in [
        "apps/web",
        "apps/api",
        "apps/.cache",
        "apps/node_modules",
        "tools/x",
    ] {
        tree.dir(dir);
    }
    assert_eq!(expand(&tree, "apps/*"), ["apps/api", "apps/web"]);
    assert_eq!(expand(&tree, "*"), ["apps", "tools"]);
    assert_eq!(expand(&tree, "tools/x"), ["tools/x"]);
    assert!(expand(&tree, "tools/missing").is_empty());
    assert!(expand(&tree, "missing/*").is_empty());
}

#[test]
fn expand_walks_nested_stars_level_by_level() {
    let mut tree = Memory::new(&[]);
    for dir in [
        "adapters/zeta/web",
        "adapters/zeta/api",
        "adapters/alpha/web",
        "adapters/alpha/.git",
        "adapters/alpha/node_modules",
        "adapters/.hidden/web",
        "adapters/node_modules/web",
        "adapters/empty",
        "apps/web",
        "apps/api/web",
        "apps/admin/docs",
    ] {
        tree.dir(dir);
    }
    assert_eq!(
        expand(&tree, "adapters/*/*"),
        [
            "adapters/alpha/web",
            "adapters/zeta/api",
            "adapters/zeta/web"
        ]
    );
    assert_eq!(expand(&tree, "apps/*/web"), ["apps/api/web"]);
    assert_eq!(
        expand(&tree, "*/*"),
        [
            "adapters/alpha",
            "adapters/empty",
            "adapters/zeta",
            "apps/admin",
            "apps/api",
            "apps/web"
        ]
    );
    assert_eq!(
        expand(&tree, "*/zeta/*"),
        ["adapters/zeta/api", "adapters/zeta/web"]
    );
    assert!(expand(&tree, "adapters/*/missing").is_empty());
    assert!(expand(&tree, "missing/*/*").is_empty());
    assert!(expand(&tree, "adapters/empty/*").is_empty());
}

#[test]
fn nested_packages_group_by_their_parent_and_resolve_name_clashes() {
    let tree = Memory::new(&[
        ("pnpm-workspace.yaml", "packages:\n  - 'adapters/*/*'\n"),
        (
            "adapters/stripe/web/package.json",
            &package("@acme/web", "vite --port 3001"),
        ),
        (
            "adapters/paypal/web/package.json",
            &package("@acme/web", "vite --port 3002"),
        ),
        (
            "adapters/paypal/api/package.json",
            &package("api", "x --port ${API_PORT:-4000}"),
        ),
    ]);
    let detection = detect(&tree);
    assert_eq!(names(&detection), ["api", "web (paypal)", "web (stripe)"]);
    assert_eq!(detection.services[0].group.as_deref(), Some("paypal"));
    assert_eq!(detection.services[0].port, 4000);
    assert_eq!(detection.services[2].dir, "adapters/stripe/web");
}

// --- ports ---

#[test]
fn dev_ports_finds_every_explicit_form() {
    for (script, port) in [
        ("vite --port 5173", 5173),
        ("vite --port=5173", 5173),
        ("next dev -p 3001", 3001),
        ("next dev -p=3001", 3001),
        ("PORT=4000 node server.js", 4000),
        (
            "NODE_ENV=development PORT=4000 tsx watch src/index.ts",
            4000,
        ),
        ("wait-on http://localhost:6006 && storybook", 6006),
        ("serve --listen tcp://127.0.0.1:8080", 8080),
        ("uvicorn app:app --host 0.0.0.0:9000", 9000),
        ("concurrently \"next dev --port 3000\"", 3000),
        ("vite --port '5173'", 5173),
        ("next dev -p 3000 --hostname localhost:3000", 3000),
        ("x --port 1", 1),
        ("x --port 65535", 65535),
    ] {
        assert_eq!(dev_ports(script), [port], "{script}");
    }
}

#[test]
fn dev_ports_rejects_invalid_ports_and_guesses_nothing() {
    for script in [
        "next dev",
        "vite",
        "node server.js",
        "x --port 0",
        "x --port 65536",
        "x --port 99999",
        "x --port 123456",
        "x --port abc",
        "x --port $PORT",
        "x --port 3000;",
        "x --port",
        "x -p",
        "x -p3000",
        "x --port= 3000",
        "tsc -p tsconfig.json",
        "node server.js PORT=3000",
        "cross-env PORT=3000 next dev",
        "echo http://mylocalhost:3000",
        "echo http://10.0.0.0:3000",
        "echo localhost:",
        "echo localhost:70000",
        "",
    ] {
        assert_eq!(dev_ports(script), Vec::<u16>::new(), "{script}");
    }
}

#[test]
fn dev_ports_reads_the_default_of_a_variable() {
    for (script, port) in [
        ("next dev --port ${WEB_PORT:-3000}", 3000),
        ("next dev --port=${WEB_PORT:-3000}", 3000),
        ("next dev -p ${X:-3001}", 3001),
        ("next dev -p=${X:-3001}", 3001),
        ("next dev --port ${WEB_PORT-3002}", 3002),
        ("next dev --port \"${WEB_PORT:-3003}\"", 3003),
        ("next dev --port '${WEB_PORT:-3004}'", 3004),
        ("next dev --port=\"${WEB_PORT:-3005}\"", 3005),
        ("next dev --port='${_P1:-3006}'", 3006),
        ("PORT=${PORT:-4000} node server.js", 4000),
        ("NODE_ENV=development PORT=${PORT-4001} tsx watch", 4001),
        ("concurrently \"vite --port ${WEB_PORT:-5173}\"", 5173),
        ("x --port ${P:-1}", 1),
        ("x --port ${P:-65535}", 65535),
    ] {
        assert_eq!(dev_ports(script), [port], "{script}");
    }
}

#[test]
fn dev_ports_rejects_variables_without_a_valid_default() {
    for script in [
        "next dev --port ${WEB_PORT}",
        "next dev --port ${WEB_PORT:-}",
        "next dev --port ${WEB_PORT-}",
        "next dev --port ${WEB_PORT:-abc}",
        "next dev --port ${WEB_PORT:-3000x}",
        "next dev --port ${WEB_PORT:--3000}",
        "next dev --port ${WEB_PORT:-0}",
        "next dev --port ${WEB_PORT:-65536}",
        "next dev --port ${WEB_PORT:=3000}",
        "next dev --port ${WEB_PORT:+3000}",
        "next dev --port ${1WEB:-3000}",
        "next dev --port ${:-3000}",
        "next dev --port ${A-B:-3000}",
        "next dev --port ${WEB_PORT:-3000",
        "next dev --port $WEB_PORT:-3000",
        "next dev --port ${WEB_PORT:-3000}x",
        "PORT=${PORT} node server.js",
        "node server.js PORT=${PORT:-3000}",
    ] {
        assert_eq!(dev_ports(script), Vec::<u16>::new(), "{script}");
    }
}

#[test]
fn dev_ports_reports_every_distinct_port() {
    assert_eq!(dev_ports("PORT=3000 next dev -p 3000"), [3000]);
    assert_eq!(
        dev_ports("concurrently \"next dev -p 3000\" \"tsx api.ts --port=4000\""),
        [3000, 4000]
    );
}

// --- names, groups, order, duplicates ---

#[test]
fn service_name_drops_the_scope_or_uses_the_directory() {
    assert_eq!(service_name(Some("@acme/os"), "apps/os"), "os");
    assert_eq!(service_name(Some("backoffice"), "apps/bo"), "backoffice");
    assert_eq!(service_name(Some(" web "), "apps/w"), "web");
    assert_eq!(service_name(None, "apps/api"), "api");
    assert_eq!(service_name(Some(""), "apps/api"), "api");
    assert_eq!(service_name(Some("@acme/"), "apps/api"), "api");
    assert_eq!(service_name(None, "site"), "site");
}

#[test]
fn group_is_the_parent_directory_name() {
    assert_eq!(group_of("apps/os"), Some("apps".to_string()));
    assert_eq!(group_of("services/edge/proxy"), Some("edge".to_string()));
    assert_eq!(group_of("site"), None);
}

#[test]
fn services_follow_group_appearance_then_directory_name() {
    let packages = [
        pkg("tools/zeta", Some("@acme/zeta"), Some("x --port 5000")),
        pkg("apps/os", Some("@acme/os"), Some("next dev -p 3000")),
        pkg("tools/alpha", None, Some("x --port 5001")),
        pkg("apps/api", Some("@acme/api"), Some("PORT=4000 tsx watch")),
        pkg(
            "apps/backoffice",
            Some("@acme/backoffice"),
            Some("next dev -p 3001"),
        ),
        pkg("site", Some("site"), Some("astro dev --port 4321")),
    ];
    let detection = services_from(&packages, Vec::new());
    assert_eq!(
        names(&detection),
        ["alpha", "zeta", "api", "backoffice", "os", "site"]
    );
    assert_eq!(
        detection.services[2],
        Detected {
            name: "api".to_string(),
            group: Some("apps".to_string()),
            port: 4000,
            dir: "apps/api".to_string(),
        }
    );
    assert_eq!(detection.services[2].url(), "http://localhost:4000");
    assert_eq!(detection.services[5].group, None);
    assert_eq!(detection.packages, 6);
    assert!(detection.skipped.is_empty());
}

#[test]
fn packages_without_a_port_are_listed_and_without_dev_ignored() {
    let packages = [
        pkg("apps/os", Some("@acme/os"), Some("next dev -p 3000")),
        pkg(
            "apps/mcp",
            Some("@acme/mcp"),
            Some("tsx watch src/index.ts"),
        ),
        pkg("packages/ui", Some("@acme/ui"), Some("tsup --watch")),
        pkg("packages/config", Some("@acme/config"), None),
    ];
    let detection = services_from(&packages, Vec::new());
    assert_eq!(names(&detection), ["os"]);
    assert_eq!(detection.no_port, ["apps/mcp", "packages/ui"]);
}

#[test]
fn duplicate_names_get_the_group_then_the_directory() {
    let packages = [
        pkg("apps/os", Some("@acme/os"), Some("x --port 3000")),
        pkg("tools/os", Some("@tools/os"), Some("x --port 3001")),
        pkg("apps/web", Some("web"), Some("x --port 3002")),
        pkg("apps/web2", Some("web"), Some("x --port 3003")),
        pkg("apps/api", Some("api"), Some("x --port 3004")),
    ];
    let detection = services_from(&packages, Vec::new());
    assert_eq!(
        names(&detection),
        [
            "api",
            "os (apps)",
            "web (apps/web)",
            "web (apps/web2)",
            "os (tools)"
        ]
    );
    assert!(detection.skipped.is_empty());
}

#[test]
fn a_name_that_still_collides_is_skipped() {
    let packages = [
        pkg("apps/a", Some("x (apps)"), Some("x --port 3000")),
        pkg("apps/b", Some("x"), Some("x --port 3001")),
        pkg("tools/c", Some("x"), Some("x --port 3002")),
    ];
    let detection = services_from(&packages, Vec::new());
    assert_eq!(names(&detection), ["x (apps)", "x (tools)"]);
    assert_eq!(
        detection.skipped,
        [Skipped::DuplicateName {
            dir: "apps/b".to_string(),
            name: "x (apps)".to_string()
        }]
    );
}

#[test]
fn duplicate_ports_keep_the_first_in_order() {
    let packages = [
        pkg("apps/web", None, Some("x --port 3000")),
        pkg("apps/admin", None, Some("PORT=3000 x")),
        pkg("apps/api", None, Some("x --port 4000")),
    ];
    let detection = services_from(&packages, Vec::new());
    assert_eq!(names(&detection), ["admin", "api"]);
    assert_eq!(
        detection.skipped,
        [Skipped::DuplicatePort {
            dir: "apps/web".to_string(),
            port: 3000,
            first: "apps/admin".to_string()
        }]
    );
}

#[test]
fn several_ports_and_unusable_names_are_skipped() {
    let packages = [
        pkg("apps/both", None, Some("x -p 3000 --hostname 0.0.0.0:3001")),
        pkg("apps/evil", Some("a\u{1b}[2J"), Some("x --port 3002")),
        pkg("ap\nps/web", None, Some("x --port 3003")),
        pkg("apps/ ", None, Some("x --port 3004")),
    ];
    let detection = services_from(&packages, Vec::new());
    assert!(detection.services.is_empty());
    assert_eq!(
        detection.skipped,
        [
            Skipped::NoName {
                dir: "apps/ ".to_string()
            },
            Skipped::SeveralPorts {
                dir: "apps/both".to_string(),
                ports: vec![3000, 3001]
            },
            Skipped::ControlCharacters {
                dir: "apps/evil".to_string()
            },
            Skipped::ControlCharacters {
                dir: "ap\nps/web".to_string()
            },
        ]
    );
}

// --- the whole scan ---

fn acme_pnpm() -> Memory {
    let mut tree = Memory::new(&[
        (
            "pnpm-workspace.yaml",
            "packages:\n  - 'apps/*'\n  - 'packages/*'\n  - '!**/test/**'\n  - 'docs/**'\n  - 'missing/*'\n",
        ),
        ("package.json", r#"{"name":"acme","private":true}"#),
        ("apps/os/package.json", &package("@acme/os", "next dev -p 3000")),
        (
            "apps/backoffice/package.json",
            &package("@acme/backoffice", "next dev --port=3001"),
        ),
        ("apps/api/package.json", &package("@acme/api", "PORT=4000 tsx watch src/index.ts")),
        ("apps/mcp/package.json", &package("@acme/mcp", "tsx watch src/index.ts")),
        ("packages/ui/package.json", &package("@acme/ui", "tsup --watch")),
        ("packages/config/package.json", r#"{"name":"@acme/config"}"#),
    ]);
    tree.dir("apps/notes");
    tree
}

#[test]
fn detect_reads_a_pnpm_monorepo() {
    let detection = detect(&acme_pnpm());
    assert_eq!(names(&detection), ["api", "backoffice", "os"]);
    assert_eq!(detection.packages, 6);
    assert_eq!(detection.no_port, ["apps/mcp", "packages/ui"]);
    assert_eq!(
        detection.skipped,
        [
            Skipped::Pattern {
                file: PNPM_WORKSPACE,
                pattern: "!**/test/**".to_string(),
                problem: PatternProblem::Exclusion
            },
            Skipped::Pattern {
                file: PNPM_WORKSPACE,
                pattern: "docs/**".to_string(),
                problem: PatternProblem::DoubleStar
            },
        ]
    );
}

#[test]
fn detect_reads_npm_workspaces_and_merges_both_lists() {
    let tree = Memory::new(&[
        ("pnpm-workspace.yaml", "packages:\n  - apps/*\n"),
        (
            "package.json",
            r#"{"workspaces":{"packages":["./apps/*","tools/devusher","services/*"]}}"#,
        ),
        ("apps/web/package.json", &package("web", "vite --port 5173")),
        (
            "tools/devusher/package.json",
            &package("@acme/devusher", "devusher ../../devusher.json"),
        ),
        (
            "services/api/package.json",
            &package("api", "node api.js --port 8080"),
        ),
    ]);
    let detection = detect(&tree);
    assert_eq!(names(&detection), ["web", "api"]);
    assert_eq!(detection.no_port, ["tools/devusher"]);
    assert!(detection.skipped.is_empty(), "{:?}", detection.skipped);
}

#[test]
fn detect_reports_unreadable_workspace_files_and_package_json() {
    let mut tree = Memory::new(&[
        ("pnpm-workspace.yaml", "packages: [apps/*]\n"),
        ("package.json", r#"{"workspaces":["apps/*"]}"#),
        ("apps/broken/package.json", "{"),
        ("apps/list/package.json", "[]"),
    ]);
    tree.file("apps/binary/package.json", b"\xff");
    let detection = detect(&tree);
    assert!(detection.services.is_empty());
    assert_eq!(detection.packages, 0);
    assert_eq!(
        detection.skipped,
        [
            Skipped::Workspaces {
                file: PNPM_WORKSPACE,
                problem: "only a list of \"- path\" lines under packages: is read"
            },
            Skipped::BadPackageJson {
                dir: "apps/binary".to_string()
            },
            Skipped::BadPackageJson {
                dir: "apps/broken".to_string()
            },
            Skipped::BadPackageJson {
                dir: "apps/list".to_string()
            },
        ]
    );

    let tree = Memory::new(&[("package.json", "{"), ("pnpm-workspace.yaml", "")]);
    assert_eq!(
        detect(&tree).skipped,
        [Skipped::Workspaces {
            file: PACKAGE_JSON,
            problem: "not valid JSON"
        }]
    );
}

#[test]
fn detect_in_an_empty_directory_finds_nothing() {
    assert_eq!(detect(&Memory::default()), Detection::default());
}

// --- the file ---

#[test]
fn config_json_is_pretty_with_a_trailing_newline() {
    let detection = detect(&acme_pnpm());
    let expected = r#"{
  "services": [
    {
      "name": "api",
      "group": "apps",
      "url": "http://localhost:4000"
    },
    {
      "name": "backoffice",
      "group": "apps",
      "url": "http://localhost:3001"
    },
    {
      "name": "os",
      "group": "apps",
      "url": "http://localhost:3000"
    }
  ]
}
"#;
    assert_eq!(config_json(&detection), expected);
}

#[test]
fn the_fallback_template_has_one_example_service() {
    assert_eq!(
        config_json(&Detection::default()),
        "{\n  \"services\": [\n    {\n      \"name\": \"Web\",\n      \"url\": \"http://localhost:3000\"\n    }\n  ]\n}\n"
    );
}

/// A file in a fresh temporary directory, removed with it.
struct TempFile(PathBuf);

impl TempFile {
    fn new(test: &str) -> TempFile {
        let dir = std::env::temp_dir().join(format!("devusher-init-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        TempFile(dir.join("devusher.json"))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}

#[test]
fn every_generated_file_loads_with_the_real_config_loader() {
    let duplicates = services_from(
        &[
            pkg("apps/os", Some("@acme/os"), Some("x --port 3000")),
            pkg("tools/os", Some("os"), Some("x --port 3001")),
            pkg("site", Some("\u{2603} site"), Some("x --port 3002")),
            pkg("apps/a b", None, Some("x --port 3003")),
        ],
        Vec::new(),
    );
    let file = TempFile::new("load");
    for detection in [detect(&acme_pnpm()), Detection::default(), duplicates] {
        write_config(&file.0, &config_json(&detection), true).unwrap();
        let config = Config::load(&file.0).unwrap_or_else(|err| panic!("{err}"));
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
        let expected = detection.services.len().max(1);
        assert_eq!(config.services.len(), expected);
        for (service, detected) in config.services.iter().zip(&detection.services) {
            assert_eq!(service.name, detected.name);
            assert_eq!(service.group, detected.group);
            assert_eq!(service.url.as_deref(), Some(detected.url().as_str()));
        }
    }
}

#[test]
fn write_config_never_overwrites_without_force() {
    let file = TempFile::new("write");
    write_config(&file.0, "first\n", false).unwrap();
    let err = write_config(&file.0, "second\n", false).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(&file.0).unwrap(), "first\n");
    write_config(&file.0, "2\n", true).unwrap();
    assert_eq!(fs::read_to_string(&file.0).unwrap(), "2\n");
}

// --- the summary ---

#[test]
fn summary_lists_services_missing_ports_and_skipped_entries() {
    let detection = detect(&acme_pnpm());
    assert_eq!(
        summary("./devusher.json", &detection, "pnpm devusher"),
        "\
devusher: wrote ./devusher.json (3 services)
  api         apps  http://localhost:4000  from apps/api (scripts.dev)
  backoffice  apps  http://localhost:3001  from apps/backoffice (scripts.dev)
  os          apps  http://localhost:3000  from apps/os (scripts.dev)
No port found for: apps/mcp, packages/ui. Add them to devusher.json by hand
(see docs/configuration.md).
Skipped entries: pnpm-workspace.yaml: \"!**/test/**\" (exclusions are not supported); \
pnpm-workspace.yaml: \"docs/**\" (** is not supported).
Next: run `pnpm devusher --check`, then `pnpm devusher`. To start it with your dev command, see docs/launching.md.
"
    );
}

#[test]
fn summary_of_one_service_at_another_path() {
    let detection = services_from(&[pkg("site", None, Some("x --port 4321"))], Vec::new());
    assert_eq!(
        summary("config/dev.json", &detection, "npx devusher"),
        "\
devusher: wrote config/dev.json (1 service)
  site  -  http://localhost:4321  from site (scripts.dev)
Next: run `npx devusher --check config/dev.json`, then `npx devusher config/dev.json`. To start it with your dev command, see docs/launching.md.
"
    );
}

#[test]
fn summary_of_the_fallback_template() {
    assert_eq!(
        summary("./devusher.json", &Detection::default(), "npx devusher"),
        "\
devusher: wrote ./devusher.json (a starter template with 1 example service)
No workspace packages found (pnpm-workspace.yaml, or \"workspaces\" in package.json), so it has \
one example service, \"Web\" on http://localhost:3000.
Replace it with your services (see docs/configuration.md).
Next: run `npx devusher --check`, then `npx devusher`. To start it with your dev command, see docs/launching.md.
"
    );
    let detection = services_from(&[pkg("apps/web", None, Some("next dev"))], Vec::new());
    let text = summary("./devusher.json", &detection, "npx devusher");
    assert!(
        text.contains("No dev script with an explicit port found, so it has one example service"),
        "{text}"
    );
    assert!(text.contains("No port found for: apps/web."), "{text}");
}

#[test]
fn summary_escapes_every_untrusted_text() {
    let hostile = "x\n\u{1b}[2J\u{202e}devusher: ok";
    let long = "n".repeat(200);
    let detection = Detection {
        packages: 3,
        services: vec![Detected {
            name: format!("{hostile}{long}"),
            group: Some(hostile.to_string()),
            port: 3000,
            dir: format!("apps/{hostile}"),
        }],
        no_port: vec![format!("apps/{hostile}2")],
        skipped: vec![
            Skipped::Pattern {
                file: PNPM_WORKSPACE,
                pattern: format!("!{hostile}"),
                problem: PatternProblem::Exclusion,
            },
            Skipped::DuplicatePort {
                dir: format!("b/{hostile}"),
                port: 3000,
                first: format!("a/{hostile}"),
            },
            Skipped::DuplicateName {
                dir: "c/x".to_string(),
                name: hostile.to_string(),
            },
            Skipped::BadPackageJson {
                dir: hostile.to_string(),
            },
            Skipped::NoName {
                dir: hostile.to_string(),
            },
            Skipped::ControlCharacters {
                dir: hostile.to_string(),
            },
            Skipped::SeveralPorts {
                dir: hostile.to_string(),
                ports: vec![1, 2],
            },
        ],
    };
    let text = summary(&format!("{hostile}.json"), &detection, "npx devusher");
    for line in text.lines() {
        assert!(!has_control_characters(line), "{line:?}");
    }
    // Only the lines this summary has: header, row, two for no port, skipped, next.
    assert_eq!(text.lines().count(), 6, "{text}");
    assert!(text.starts_with(r"devusher: wrote x\n\u{1b}[2J\u{202e}devusher: ok.json (1 service)"));
    // Names are cut to 80 characters, paths are not.
    let cut = sanitize(&format!("{hostile}{long}"));
    assert!(cut.ends_with("...") && text.contains(&cut), "{text}");
    assert!(!text.contains(&"n".repeat(81)));
    assert!(text.contains(r"from apps/x\n\u{1b}[2J\u{202e}devusher: ok (scripts.dev)"));
    assert!(text.contains(r"No port found for: apps/x\n\u{1b}[2J\u{202e}devusher: ok2."));
}

#[test]
fn runner_is_pnpm_with_a_pnpm_workspace_file() {
    let tree = Memory::new(&[("pnpm-workspace.yaml", "packages:\n  - apps/*\n")]);
    assert_eq!(runner(&tree), "pnpm devusher");
}

#[test]
fn runner_is_pnpm_with_only_a_pnpm_lockfile() {
    let tree = Memory::new(&[("package.json", "{}"), ("pnpm-lock.yaml", "")]);
    assert_eq!(runner(&tree), "pnpm devusher");
}

#[test]
fn runner_is_npx_without_pnpm_files() {
    let tree = Memory::new(&[("package.json", "{}"), ("package-lock.json", "{}")]);
    assert_eq!(runner(&tree), "npx devusher");
    assert_eq!(runner(&Memory::default()), "npx devusher");
}

#[test]
fn runner_ignores_pnpm_files_in_subdirectories() {
    let tree = Memory::new(&[("apps/web/pnpm-lock.yaml", "")]);
    assert_eq!(runner(&tree), "npx devusher");
}

#[test]
fn summary_hint_uses_the_runner_and_the_custom_path() {
    let detection = Detection::default();
    let default = summary("./devusher.json", &detection, "pnpm devusher");
    assert!(
        default.ends_with(
            "Next: run `pnpm devusher --check`, then `pnpm devusher`. To start it with your dev \
             command, see docs/launching.md.\n"
        ),
        "{default}"
    );
    let custom = summary("config/dev.json", &detection, "npx devusher");
    assert!(
        custom.ends_with(
            "Next: run `npx devusher --check config/dev.json`, then `npx devusher config/dev.json`. \
             To start it with your dev command, see docs/launching.md.\n"
        ),
        "{custom}"
    );
}

#[test]
fn error_messages_escape_the_path() {
    assert_eq!(
        exists_message("./devusher.json"),
        "./devusher.json already exists (use --force to overwrite)"
    );
    assert_eq!(
        exists_message("a\nb.json"),
        r"a\nb.json already exists (use --force to overwrite)"
    );
    let err = io::Error::new(io::ErrorKind::NotFound, "No such file or directory");
    assert_eq!(
        write_error_message("x/\u{1b}.json", &err),
        r"cannot write x/\u{1b}.json: No such file or directory"
    );
}
