//! Files with passwords and tokens that an agent must not read nor change, by kind of project.
//!
//! Used for the agents' own permissions (OpenCode rules, the MCP instructions) and by
//! `propose_file`. These are the agent's rules: they avoid accidents, they are not a guarantee
//! while the agent runs as the application's user (see the manual).
use serde::Serialize;

/// What the application folder looks like (detected at the start of a session).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub laravel: bool,
    /// PHP Deployer: deploy.php / hosts.yml, or a `current` → releases/N layout.
    pub deployer: bool,
    pub node: bool,
}

impl Project {
    /// From the output of `detect_script` (one name per line).
    pub fn parse(out: &str) -> Project {
        let has = |n: &str| out.lines().any(|l| l.trim() == n);
        Project { laravel: has("artisan"), deployer: has("deploy.php") || has("hosts.yml") || has("deployer"), node: has("package.json") }
    }

    pub fn label(&self) -> String {
        let mut v = vec![];
        if self.laravel {
            v.push("Laravel");
        }
        if self.node {
            v.push("Node/Vue");
        }
        if self.deployer {
            v.push("Deployer");
        }
        v.join(", ")
    }
}

/// Shell: prints which markers exist in the folder (cwd), one per line.
pub const DETECT_SCRIPT: &str = "for f in artisan package.json deploy.php hosts.yml ../deploy.php ../hosts.yml; do [ -e \"$f\" ] && basename \"$f\"; done; \
     case \"$(pwd -P)\" in */releases/*) echo deployer;; esac; [ -d ../releases ] && [ -d ../shared ] && echo deployer; true";

/// Glob patterns (`*` also matches `/`), relative to the app folder, for every project.
const ALWAYS: &[&str] = &[
    ".env", "*/.env", ".env.*", "*/.env.*", "*.env", "auth.json", "*/auth.json", ".npmrc", "*/.npmrc", ".yarnrc", ".yarnrc.yml", "*/.yarnrc*", ".pypirc", ".netrc",
    ".git-credentials", "*/.git-credentials", ".my.cnf", ".pgpass", "id_rsa*", "*/id_rsa*", "id_ed25519*", "*/id_ed25519*", "*.pem", "*.key", "*.p12", "*.pfx",
    "*/.ssh/*", "*/.aws/*", "*/.docker/config.json", "*/.composer/auth.json", "*/.config/composer/auth.json",
];
const LARAVEL: &[&str] = &["bootstrap/cache/config.php", "*/bootstrap/cache/config.php", "storage/*.key", "*/storage/*.key"];
const DEPLOYER: &[&str] = &["deploy.php", "*/deploy.php", "hosts.yml", "*/hosts.yml", "*/shared/.env*"];
/// Never secrets despite the name.
const ALLOWED: &[&str] = &[".env.example", ".env.dist", ".env.sample", ".env.testing.example"];

/// The patterns for this project.
pub fn patterns(p: &Project) -> Vec<&'static str> {
    let mut v: Vec<&str> = ALWAYS.to_vec();
    if p.laravel {
        v.extend(LARAVEL);
    }
    if p.deployer {
        v.extend(DEPLOYER);
    }
    v
}

/// Same as OpenCode's matching: whole value, `*` any characters (also `/`), `?` one.
pub fn glob(pattern: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (pattern.chars().collect(), s.chars().collect());
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

/// Why `rel` (relative to the app folder) holds secrets, if it does.
pub fn secret(p: &Project, rel: &str) -> Option<&'static str> {
    let rel = rel.trim_start_matches("./");
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if ALLOWED.contains(&name) {
        return None;
    }
    // Every project: a Laravel config cache may sit in a project not recognized as Laravel.
    patterns(&Project { laravel: true, deployer: true, ..p.clone() }).into_iter().find(|g| glob(g, rel))
}

/// Folders an agent does not change: dependencies, runtime data, git itself.
pub fn protected_dir(rel: &str) -> Option<&'static str> {
    const DIRS: &[&str] = &[".git", "vendor", "node_modules", "storage", "bootstrap/cache", "public/build", "public/storage"];
    DIRS.iter().copied().find(|d| rel == *d || rel.starts_with(&format!("{d}/")) || rel.contains(&format!("/{d}/")))
}

/// Shell commands that print credentials whatever the file (OpenCode rules, `deny`).
pub const SHELL_DENY: &[&str] = &[
    "env", "env *", "printenv *", "set", "export -p", "declare -x *", "* tinker*", "* config:show*", "* env:decrypt*", "*/proc/*/environ*", "*.env*", "*auth.json*",
    "*.npmrc*", "*config.php*", "*.git-credentials*", "*.my.cnf*", "*.pgpass*", "*/.ssh/*", "*id_rsa*", "*id_ed25519*", "*deploy.php*", "*hosts.yml*", "* mysql *-p*",
];

/// Commands that print or search the content of the files they are given (OpenCode 1.x: no allow).
pub const PRINTS_FILES: &[&str] = &["cat ", "head ", "tail ", "less ", "grep ", "rg ", "find ", "file ", "git show "];

/// Read-only commands that need no confirmation (OpenCode rules, `allow`).
pub const SHELL_ALLOW: &[&str] = &[
    "ls *", "pwd", "cat *", "head *", "tail *", "less *", "grep *", "rg *", "find *", "wc *", "file *", "stat *", "du *", "df *", "date *", "whoami", "id", "uptime",
    "ps *", "free *", "git status *", "git diff *", "git log *", "git show *", "git blame *", "git branch *", "php -v", "php -l *", "php artisan --version",
    "php artisan route:list *", "php artisan about *", "php artisan migrate:status *", "php artisan queue:failed *", "php artisan schedule:list *", "node -v",
    "npm ls *", "composer show *", "journalctl *", "systemctl status *",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob("*.env", "a/b/.env"));
        assert!(glob("*/.env.*", "x/.env.production"));
        assert!(glob("git status *", "git status --short"));
        assert!(!glob("auth.json", "oauth.json"));
        assert!(glob("*/auth.json", "a/auth.json"));
        assert!(!glob("*/auth.json", "a/oauth.json"));
        assert!(glob("?b", "ab") && !glob("?b", "b"));
    }

    #[test]
    fn secrets() {
        let lv = Project { laravel: true, ..Default::default() };
        for f in [".env", ".env.production", "auth.json", "bootstrap/cache/config.php", "storage/oauth-private.key", "frontend/.npmrc", "deploy.php", "config/certs/server.pem"] {
            assert!(secret(&lv, f).is_some(), "{f}");
        }
        for f in [".env.example", "app/Http/Controllers/OrderController.php", "resources/js/App.vue", "config/app.php", "package.json"] {
            assert!(secret(&lv, f).is_none(), "{f}");
        }
        assert_eq!(protected_dir("vendor/laravel/x.php"), Some("vendor"));
        assert_eq!(protected_dir("app/vendor.php"), None);
        assert_eq!(protected_dir("frontend/node_modules/a.js"), Some("node_modules"));
        assert!(SHELL_DENY.iter().any(|g| glob(g, "cat .env")));
        assert!(SHELL_DENY.iter().any(|g| glob(g, "grep DB_ /srv/app/.env")));
        assert!(SHELL_DENY.iter().any(|g| glob(g, "php artisan tinker")));
        assert!(SHELL_DENY.iter().any(|g| glob(g, "env")));
        assert!(!SHELL_DENY.iter().any(|g| glob(g, "cat app/Models/Order.php")));
    }

    #[test]
    fn detection() {
        let p = Project::parse("artisan\npackage.json\ndeployer\n");
        assert!(p.laravel && p.node && p.deployer);
        assert_eq!(Project::parse(""), Project::default());
    }
}
