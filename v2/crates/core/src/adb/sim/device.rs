//! One simulated Android device: its packages, settings, properties and Home
//! state, and the device-side commands that read and change them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::faults::{FaultEffect, FaultRule, FaultScope};
use super::shell::{glob_match, printf, Exec, Out};
use crate::engine::launch::{LAUNCHER, LEANBACK_LAUNCHER};

/// An app's launch activity: `tv` for LEANBACK_LAUNCHER, otherwise LAUNCHER only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LaunchActivity {
    pub package: String,
    pub class: String,
    pub tv: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Package {
    pub system: bool,
    /// `false` once `pm disable-user` / `pm disable` ran.
    pub enabled: bool,
    /// `false` after `pm uninstall --user 0` on a system app: still on the
    /// image (`pm list packages -u` shows it), gone for the user.
    pub installed: bool,
    /// `true` when a system app has a downloaded update installed on `/data/app/`.
    #[serde(default)]
    pub updated_on_data: bool,
}

/// A component that declares `MAIN`/`HOME`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HomeComponent {
    pub package: String,
    /// Fully qualified activity class.
    pub class: String,
    /// Intent-filter priority. Settings' FallbackHome sits at -1000.
    pub priority: i32,
}

impl HomeComponent {
    /// `pkg/.Short` when the class lives under the package, as Android prints it.
    pub fn short(&self) -> String {
        match self.class.strip_prefix(&format!("{}.", self.package)) {
            Some(rest) => format!("{}/.{rest}", self.package),
            None => format!("{}/{}", self.package, self.class),
        }
    }

    fn matches(&self, component: &str) -> bool {
        let Some((pkg, class)) = component.split_once('/') else {
            return false;
        };
        let class = if let Some(rest) = class.strip_prefix('.') {
            format!("{pkg}.{rest}")
        } else {
            class.to_string()
        };
        pkg == self.package && class == self.class
    }
}

/// How the device decides which Home handler wins.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum HomePolicy {
    /// A preferred activity or role holder wins; with none and several
    /// handlers, the chooser (`ResolverActivity`) answers.
    #[default]
    Preference,
    /// An enabled stock launcher overrides every preference (Shield / Android
    /// 11 answers "Success" to set-home-activity and stays on stock). Only
    /// disabling stock hands Home over.
    StockOverrides,
    /// `resolve-activity` ranks HOME filters by priority and ignores the
    /// preferred activity and the role, while the Home key follows the HOME
    /// role. Google TV with Setup Wraith enabled (#122): the resolver names
    /// Setup Wraith even after the role, and Home, moved to Monet.
    PriorityResolver,
    /// Google TV with Setup Wraith enabled (#122): an enabled stock launcher
    /// overrides every preference, and once stock is disabled the highest
    /// priority HOME filter (Setup Wraith) takes Home back from the app that
    /// holds the role, until Setup Wraith is disabled too.
    StockThenPriority,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HomeState {
    pub components: Vec<HomeComponent>,
    /// `pkg/.Activity` set by `set-home-activity` (or the initial resolve).
    pub preferred: Option<String>,
    pub role_holder: Option<String>,
    pub policy: HomePolicy,
    /// A transient holder (Setup Wraith) the resolver reports for the next
    /// `transient_polls` reads before settling.
    pub transient_holder: Option<String>,
    pub transient_polls: u32,
}

/// Wireless debugging (Android 11+): a TLS connect service on a random port,
/// and while the pairing dialog is open, a pairing service with its own
/// random instance suffix and port.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Wireless {
    pub connect_port: u16,
    /// `adb-<serial>-<suffix>` for `_adb-tls-connect._tcp`.
    pub connect_instance: String,
    /// Open pairing dialog: `(instance, port, pin)`.
    pub pairing: Option<(String, u16, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Network {
    pub ip: String,
    /// Legacy "Network debugging" on :5555 (what the subnet sweep finds).
    pub legacy_port: Option<u16>,
    pub wireless: Option<Wireless>,
    /// Advertise `_adb._tcp` for the legacy port.
    #[serde(default)]
    pub advertise_legacy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Device {
    pub serial: String,
    pub props: BTreeMap<String, String>,
    /// `pm has-feature android.software.leanback`: `None` = the build has no
    /// answer (prints usage, exits 1).
    pub leanback: Option<bool>,
    /// Insertion-ordered package table.
    pub packages: Vec<(String, Package)>,
    pub settings: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub device_config: BTreeMap<String, BTreeMap<String, String>>,
    pub home: HomeState,
    /// Canned outputs for read-only commands, keyed by the exact command.
    pub texts: BTreeMap<String, String>,
    /// Device files `cat` can read (globs are matched against these).
    pub files: BTreeMap<String, String>,
    /// Binary device files (for example, signed APKs under `/data/app/...`)
    /// served by `adb pull` and `stat -c %s` in simulator tests.
    #[serde(default, skip)]
    pub binary_files: BTreeMap<String, Vec<u8>>,
    pub wm_size: (String, Option<String>),
    pub wm_density: (String, Option<String>),
    pub appops: BTreeMap<String, String>,
    pub permissions: BTreeMap<String, bool>,
    pub network: Option<Network>,
    /// This host's adb key is trusted by the device.
    pub authorized: bool,
    /// adb re-attaches the device by itself (paired + advertised).
    pub auto_attach: bool,
    /// After a disconnect, the transport comes back on the N-th `adb devices`.
    pub reattach_after_polls: Option<u32>,
    /// Keys and text sent with `input`, newest last.
    pub input_log: Vec<String>,
    /// Last `am start` intents.
    pub started: Vec<String>,
    /// Apps with a launch activity, for `query-activities` on the launcher
    /// categories and for `am start` of a package. Filled by `synthesize`.
    #[serde(default)]
    pub launch: Vec<LaunchActivity>,
    /// Packages declaring `BOOT_COMPLETED` receivers, for `query-receivers`.
    #[serde(default)]
    pub boot_receivers: Vec<String>,
    pub uptime_base: f64,
    #[serde(default = "default_data_avail_kb")]
    pub data_avail_kb: u64,
    #[serde(default = "default_mem_avail_kb")]
    pub mem_available_kb: u64,
}

fn default_data_avail_kb() -> u64 {
    2_516_582
}

fn default_mem_avail_kb() -> u64 {
    1_500_000
}

pub(crate) const NS: [&str; 3] = ["global", "secure", "system"];

impl Device {
    pub fn new(serial: &str) -> Self {
        Self {
            serial: serial.to_string(),
            props: BTreeMap::new(),
            leanback: None,
            packages: Vec::new(),
            settings: NS
                .iter()
                .map(|n| (n.to_string(), BTreeMap::new()))
                .collect(),
            device_config: BTreeMap::new(),
            home: HomeState::default(),
            texts: BTreeMap::new(),
            files: BTreeMap::new(),
            binary_files: BTreeMap::new(),
            wm_size: ("1920x1080".into(), None),
            wm_density: ("320".into(), None),
            appops: BTreeMap::new(),
            permissions: BTreeMap::new(),
            network: None,
            authorized: true,
            auto_attach: false,
            reattach_after_polls: None,
            input_log: Vec::new(),
            started: Vec::new(),
            launch: Vec::new(),
            boot_receivers: Vec::new(),
            uptime_base: 86_400.0,
            data_avail_kb: default_data_avail_kb(),
            mem_available_kb: default_mem_avail_kb(),
        }
    }

    pub fn package(&self, name: &str) -> Option<&Package> {
        self.packages
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p)
    }

    pub fn package_mut(&mut self, name: &str) -> Option<&mut Package> {
        self.packages
            .iter_mut()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p)
    }

    /// Install a user app that declares HOME with `class` at `priority`.
    pub fn add_home_app(&mut self, package: &str, class: &str, priority: i32) {
        self.add_package(
            package,
            Package {
                system: false,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        );
        self.home.components.retain(|c| c.package != package);
        self.home.components.push(HomeComponent {
            package: package.to_string(),
            class: class.to_string(),
            priority,
        });
    }

    pub fn add_package(&mut self, name: &str, pkg: Package) {
        match self.package_mut(name) {
            Some(existing) => *existing = pkg,
            None => self.packages.push((name.to_string(), pkg)),
        }
    }

    fn usable(&self, name: &str) -> bool {
        self.package(name).is_some_and(|p| p.installed && p.enabled)
    }

    pub fn prop(&self, key: &str) -> String {
        self.props.get(key).cloned().unwrap_or_default()
    }

    fn sdk(&self) -> u32 {
        self.prop("ro.build.version.sdk").parse().unwrap_or(30)
    }

    /// Enabled HOME handlers, highest priority first.
    pub fn home_handlers(&self) -> Vec<&HomeComponent> {
        let mut out: Vec<&HomeComponent> = self
            .home
            .components
            .iter()
            .filter(|c| self.usable(&c.package))
            .collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.priority));
        out
    }

    /// What `resolve-activity --brief … HOME` answers right now. `stock` is
    /// the catalog's stock launcher list.
    pub fn resolve_home(&mut self, stock: &[String]) -> Option<String> {
        if self.home.transient_polls > 0 {
            if let Some(holder) = self.home.transient_holder.clone() {
                self.home.transient_polls -= 1;
                return Some(holder);
            }
        }
        let handlers: Vec<HomeComponent> = self.home_handlers().into_iter().cloned().collect();
        let real: Vec<&HomeComponent> = handlers.iter().filter(|c| c.priority > -1000).collect();
        let policy = self.home.policy;
        if matches!(
            policy,
            HomePolicy::StockOverrides | HomePolicy::StockThenPriority
        ) {
            if let Some(s) = real.iter().find(|c| stock.contains(&c.package)) {
                return Some(s.short());
            }
        }
        if matches!(
            policy,
            HomePolicy::PriorityResolver | HomePolicy::StockThenPriority
        ) {
            if let Some(top) = real.first() {
                return Some(top.short());
            }
        }
        if let Some(pref) = &self.home.preferred {
            if let Some(c) = real.iter().find(|c| c.matches(pref)) {
                return Some(c.short());
            }
        }
        if let Some(holder) = &self.home.role_holder {
            if let Some(c) = real.iter().find(|c| &c.package == holder) {
                return Some(c.short());
            }
        }
        match real.as_slice() {
            [one] => Some(one.short()),
            [] => handlers.first().map(|c| c.short()),
            _ => Some("android/com.android.internal.app.ResolverActivity".to_string()),
        }
    }

    /// Enabled, installed apps with a launch activity in the category, as
    /// `--components` prints them, optionally for one package. Every TV app
    /// also answers LAUNCHER here.
    fn query_launch(&self, tv_only: bool, package: Option<&str>) -> String {
        self.launch
            .iter()
            .filter(|a| (a.tv || !tv_only) && self.usable(&a.package))
            .filter(|a| package.map_or(true, |p| p == a.package))
            .map(|a| format!("{}/{}\n", a.package, a.class))
            .collect()
    }

    /// `am start -n <component>` of an app the simulator models a launch
    /// activity for: starts it while the app is enabled, and answers as a TV
    /// does for a disabled app or a class it doesn't have. Any other `-n` is
    /// left to the generic `am start` answer.
    fn start_component(&mut self, args: &[String]) -> Option<Out> {
        let component = args
            .windows(2)
            .find(|w| w[0] == "-n")
            .map(|w| w[1].clone())?;
        let (pkg, class) = component.split_once('/')?;
        if !self.launch.iter().any(|a| a.package == pkg) {
            return None;
        }
        self.started.push(args[1..].join(" "));
        let known = self
            .launch
            .iter()
            .any(|a| a.package == pkg && a.class == class);
        Some(if known && self.usable(pkg) {
            Out::ok(format!("Starting: Intent {{ cmp={component} }}\n"))
        } else {
            Out::ok(format!(
                "Starting: Intent {{ cmp={component} }}\nError: Activity class {{{component}}} does not exist.\n"
            ))
        })
    }

    fn query_boot_receivers(&self) -> String {
        let lines: String = self
            .boot_receivers
            .iter()
            .filter(|pkg| self.usable(pkg))
            .map(|pkg| format!("{pkg}/.BootReceiver\n"))
            .collect();
        if lines.is_empty() {
            "No receivers found\n".to_string()
        } else {
            lines
        }
    }

    fn query_home(&self, components: bool) -> String {
        let handlers = self.home_handlers();
        if components {
            return handlers
                .iter()
                .map(|c| format!("{}\n", c.short()))
                .collect();
        }
        if handlers.is_empty() {
            return "No activities found\n".into();
        }
        let mut out = format!("{} activities found:\n", handlers.len());
        for (i, c) in handlers.iter().enumerate() {
            out.push_str(&format!(
                "  Activity #{i}:\n    priority={} preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true\n    ActivityInfo:\n      name={}\n      packageName={}\n      enabled=true exported=true directBootAware=false\n",
                c.priority, c.class, c.package
            ));
        }
        out
    }

    fn disable(&mut self, pkg: &str, how: &str) -> Out {
        match self.package_mut(pkg) {
            Some(p) if p.installed => {
                p.enabled = false;
                if self.home.role_holder.as_deref() == Some(pkg) {
                    self.home.role_holder = None;
                }
                Out::ok(format!("Package {pkg} new state: {how}\n"))
            }
            _ => unknown_package("disable-user", pkg),
        }
    }

    fn enable(&mut self, pkg: &str) -> Out {
        match self.package_mut(pkg) {
            Some(p) if p.installed => {
                p.enabled = true;
                Out::ok(format!("Package {pkg} new state: enabled\n"))
            }
            _ => unknown_package("enable", pkg),
        }
    }

    fn list_packages(&self, args: &[String]) -> Out {
        let flags: Vec<&str> = args
            .iter()
            .map(String::as_str)
            .filter(|a| a.starts_with('-'))
            .collect();
        let filter = args
            .iter()
            .map(String::as_str)
            .rfind(|a| !a.starts_with('-') && *a != "0");
        let has = |f: &str| flags.contains(&f);
        let mut out = String::new();
        for (name, p) in &self.packages {
            if !p.installed && !has("-u") {
                continue;
            }
            if has("-d") && p.enabled {
                continue;
            }
            if has("-e") && !p.enabled {
                continue;
            }
            if has("-3") && p.system {
                continue;
            }
            if has("-s") && !p.system {
                continue;
            }
            if let Some(f) = filter {
                if !name.contains(f) {
                    continue;
                }
            }
            if has("-f") {
                out.push_str(&format!("package:{}={name}\n", apk_path(name, p)));
            } else {
                out.push_str(&format!("package:{name}\n"));
            }
        }
        Out::ok(out)
    }

    /// `pm …` / `cmd package …`.
    fn pm(&mut self, args: &[String], stock: &[String]) -> Option<Out> {
        let sub = args.first()?.as_str();
        let rest = &args[1..];
        let target = |rest: &[String]| -> Option<String> {
            rest.iter()
                .rfind(|a| !a.starts_with('-') && *a != "0")
                .cloned()
        };
        Some(match sub {
            "list" if rest.first().map(String::as_str) == Some("packages") => {
                self.list_packages(&rest[1..])
            }
            "disable-user" => match target(rest) {
                Some(p) => self.disable(&p, "disabled-user"),
                None => Out::err("Error: no package specified\n", 1),
            },
            "disable" => match target(rest) {
                Some(p) => self.disable(&p, "disabled"),
                None => Out::err("Error: no package specified\n", 1),
            },
            "enable" => match target(rest) {
                Some(p) => self.enable(&p),
                None => Out::err("Error: no package specified\n", 1),
            },
            "uninstall" => match target(rest) {
                Some(p) => match self.package_mut(&p) {
                    Some(pkg) if pkg.installed => {
                        if pkg.system {
                            pkg.installed = false;
                        } else {
                            self.packages.retain(|(n, _)| n != &p);
                        }
                        Out::ok("Success\n")
                    }
                    _ => Out::with_code("Failure [DELETE_FAILED_INTERNAL_ERROR]\n".to_string(), 1),
                },
                None => Out::err("Error: no package specified\n", 1),
            },
            "install-existing" => match target(rest) {
                Some(p) => match self.package_mut(&p) {
                    Some(pkg) => {
                        pkg.installed = true;
                        Out::ok(format!("Package {p} installed for user: 0\n"))
                    }
                    None => Out::with_code(format!("Package {p} doesn't exist\n"), 1),
                },
                None => Out::err("Error: no package specified\n", 1),
            },
            "clear" => match target(rest) {
                Some(p) => match self.package(&p) {
                    Some(pkg) if pkg.installed => Out::ok("Success\n"),
                    _ => Out::with_code("Failed\n".to_string(), 1),
                },
                None => Out::err("Error: no package specified\n", 1),
            },
            "uninstall-system-updates" => match target(rest) {
                Some(p) => match self.package_mut(&p) {
                    Some(pkg) if pkg.installed && pkg.system && pkg.updated_on_data => {
                        pkg.updated_on_data = false;
                        // Model Android's real behavior: removing the /data/app update
                        // silently resets the base system package back to enabled.
                        pkg.enabled = true;
                        self.data_avail_kb = self.data_avail_kb.saturating_add(65_536);
                        Out::ok("Success\n")
                    }
                    _ => Out::with_code("Failure [NO_UPDATE]\n".to_string(), 1),
                },
                None => Out::err("Error: no package specified\n", 1),
            },
            "trim-caches" => {
                self.data_avail_kb = self.data_avail_kb.saturating_add(49_152);
                Out::ok("")
            }
            "help" => {
                if self.sdk() >= 29 {
                    Out::ok(
                        "  uninstall-system-updates [<PACKAGE_NAME>]\n    Remove updates to the given system application and fall back to its /system version.\n",
                    )
                } else {
                    Out::ok(
                        "  uninstall-system-updates\n    Remove updates to all system applications and fall back to their /system version.\n",
                    )
                }
            }
            "path" => match target(rest) {
                Some(p) => match self.package(&p) {
                    Some(pkg) if pkg.installed => {
                        Out::ok(format!("package:{}\n", apk_path(&p, pkg)))
                    }
                    _ => Out::with_code("", 1),
                },
                None => Out::err("Error: no package specified\n", 1),
            },
            "has-feature" => match rest.first().map(String::as_str) {
                Some("android.software.leanback") => match self.leanback {
                    Some(true) => Out::ok("true\n"),
                    Some(false) => Out::with_code("false\n", 1),
                    None => Out::err("Unknown command: has-feature\n", 1),
                },
                _ => Out::with_code("false\n", 1),
            },
            "grant" | "revoke" => {
                let (Some(pkg), Some(perm)) = (rest.first(), rest.get(1)) else {
                    return Some(Out::err("Error: no package specified\n", 1));
                };
                if self.package(pkg).is_none() {
                    return Some(unknown_package(sub, pkg));
                }
                self.permissions
                    .insert(format!("{pkg}|{perm}"), sub == "grant");
                Out::ok("")
            }
            "set-home-activity" => match target(rest) {
                Some(comp) => self.set_home_activity(&comp, stock),
                None => Out::err("Error: no component specified\n", 1),
            },
            "query-activities" => {
                let components = rest.iter().any(|a| a == "--components");
                if rest.iter().any(|a| a == "android.intent.category.HOME") {
                    Out::ok(self.query_home(components))
                } else if components && rest.iter().any(|a| a == LEANBACK_LAUNCHER) {
                    Out::ok(self.query_launch(true, launch_package(rest)))
                } else if components && rest.iter().any(|a| a == LAUNCHER) {
                    Out::ok(self.query_launch(false, launch_package(rest)))
                } else {
                    return None;
                }
            }
            "query-receivers" => {
                if !rest
                    .iter()
                    .any(|a| a == "android.intent.action.BOOT_COMPLETED")
                {
                    return None;
                }
                Out::ok(self.query_boot_receivers())
            }
            "resolve-activity" => {
                if !rest.iter().any(|a| a == "android.intent.category.HOME") {
                    return None;
                }
                match self.resolve_home(stock) {
                    Some(c) => Out::ok(format!(
                        "priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true\n{c}\n"
                    )),
                    None => Out::ok("No activity found\n"),
                }
            }
            _ => return None,
        })
    }

    fn set_home_activity(&mut self, comp: &str, _stock: &[String]) -> Out {
        let found = self
            .home
            .components
            .iter()
            .find(|c| c.matches(comp))
            .cloned();
        match found {
            Some(c) if self.usable(&c.package) => {
                self.home.preferred = Some(c.short());
                if self.sdk() >= 29 {
                    self.home.role_holder = Some(c.package.clone());
                }
                Out::ok("Success\n")
            }
            _ => Out::with_code(
                format!(
                    "Error: java.lang.IllegalArgumentException: Component {comp} is not a Home activity\n"
                ),
                255,
            ),
        }
    }

    fn role(&mut self, args: &[String]) -> Option<Out> {
        let (sub, args) = args.split_first()?;
        let args = if args.first().is_some_and(|flag| flag == "--user") {
            if args.get(1).map(String::as_str) != Some("0") {
                return Some(Out::err("Error: simulator requires user 0\n", 1));
            }
            &args[2..]
        } else {
            args
        };
        let sdk = self.sdk();
        Some(match sub.as_str() {
            "get-role-holders" if sdk >= 31 => {
                if args.first().map(String::as_str) != Some("android.app.role.HOME") {
                    return Some(Out::ok("\n"));
                }
                Out::ok(format!(
                    "{}\n",
                    self.home.role_holder.clone().unwrap_or_default()
                ))
            }
            "add-role-holder" if sdk >= 29 => {
                let Some(pkg) = args.get(1) else {
                    return Some(Out::err("Error: no package\n", 1));
                };
                let declares = self.home.components.iter().find(|c| &c.package == pkg);
                if let Some(c) = declares.cloned() {
                    if self.usable(pkg) {
                        self.home.role_holder = Some(pkg.clone());
                        self.home.preferred = Some(c.short());
                    }
                }
                Out::ok("")
            }
            other => Out::ok(format!("Unknown command: {other}\n")),
        })
    }

    fn settings(&mut self, args: &[String]) -> Out {
        let args: Vec<&String> = {
            let mut v = Vec::new();
            let mut skip = false;
            for a in args {
                if skip {
                    skip = false;
                    continue;
                }
                if a == "--user" {
                    skip = true;
                    continue;
                }
                v.push(a);
            }
            v
        };
        let usage = || Out::err("usage: settings [--user <USER_ID>] get namespace key\n", 1);
        let Some(verb) = args.first() else {
            return usage();
        };
        let Some(ns) = args.get(1).map(|s| s.as_str()) else {
            return usage();
        };
        if !NS.contains(&ns) {
            return Out::err(format!("Invalid namespace '{ns}'\n"), 1);
        }
        let table = self.settings.entry(ns.to_string()).or_default();
        match verb.as_str() {
            "get" => match args.get(2) {
                Some(k) => Out::ok(format!(
                    "{}\n",
                    table
                        .get(k.as_str())
                        .cloned()
                        .unwrap_or_else(|| "null".into())
                )),
                None => usage(),
            },
            "put" => match (args.get(2), args.get(3)) {
                (Some(k), Some(v)) => {
                    table.insert(k.to_string(), v.to_string());
                    Out::ok("")
                }
                _ => usage(),
            },
            "delete" => match args.get(2) {
                Some(k) => {
                    let n = usize::from(table.remove(k.as_str()).is_some());
                    Out::ok(format!("Deleted {n} rows\n"))
                }
                None => usage(),
            },
            "list" => Out::ok(
                table
                    .iter()
                    .map(|(k, v)| format!("{k}={v}\n"))
                    .collect::<String>(),
            ),
            _ => usage(),
        }
    }

    fn device_config(&mut self, args: &[String]) -> Out {
        if self.sdk() < 29 {
            return Out::err("/system/bin/sh: device_config: not found\n", 127);
        }
        let usage = || {
            Out::err(
                "usage: device_config [get|put|delete|list] NAMESPACE [KEY] [VALUE]\n",
                1,
            )
        };
        let Some(verb) = args.first().map(String::as_str) else {
            return usage();
        };
        match verb {
            "get" => match (args.get(1), args.get(2)) {
                (Some(ns), Some(key)) => {
                    let value = self
                        .device_config
                        .get(ns.as_str())
                        .and_then(|table| table.get(key.as_str()))
                        .cloned()
                        .unwrap_or_else(|| "null".into());
                    Out::ok(format!("{value}\n"))
                }
                _ => usage(),
            },
            "put" => match (args.get(1), args.get(2), args.get(3)) {
                (Some(ns), Some(key), Some(val)) => {
                    self.device_config
                        .entry(ns.clone())
                        .or_default()
                        .insert(key.clone(), val.clone());
                    Out::ok("")
                }
                _ => usage(),
            },
            "delete" => match (args.get(1), args.get(2)) {
                (Some(ns), Some(key)) => {
                    if let Some(table) = self.device_config.get_mut(ns.as_str()) {
                        table.remove(key.as_str());
                    }
                    Out::ok("")
                }
                _ => usage(),
            },
            "list" => match args.get(1) {
                Some(ns) => {
                    let body = self
                        .device_config
                        .get(ns.as_str())
                        .map(|table| {
                            table
                                .iter()
                                .map(|(k, v)| format!("{k}={v}\n"))
                                .collect::<String>()
                        })
                        .unwrap_or_default();
                    Out::ok(body)
                }
                None => {
                    let mut body = String::new();
                    for (ns, table) in &self.device_config {
                        for (k, v) in table {
                            body.push_str(&format!("{ns}/{k}={v}\n"));
                        }
                    }
                    Out::ok(body)
                }
            },
            _ => usage(),
        }
    }

    fn getprop(&self, args: &[String]) -> Out {
        match args.first() {
            Some(k) => Out::ok(format!("{}\n", self.prop(k))),
            None => Out::ok(
                self.props
                    .iter()
                    .map(|(k, v)| format!("[{k}]: [{v}]\n"))
                    .collect::<String>(),
            ),
        }
    }

    fn wm(&mut self, args: &[String]) -> Option<Out> {
        let (field, label) = match args.first()?.as_str() {
            "size" => (&mut self.wm_size, "size"),
            "density" => (&mut self.wm_density, "density"),
            _ => return None,
        };
        Some(match args.get(1).map(String::as_str) {
            None => {
                let mut out = format!("Physical {label}: {}\n", field.0);
                if let Some(o) = &field.1 {
                    out.push_str(&format!("Override {label}: {o}\n"));
                }
                Out::ok(out)
            }
            Some("reset") => {
                field.1 = None;
                Out::ok("")
            }
            Some(v) => {
                field.1 = Some(v.to_string());
                Out::ok("")
            }
        })
    }

    fn appops(&mut self, args: &[String]) -> Option<Out> {
        let sub = args.first()?.as_str();
        if sub == "write-settings" {
            return Some(Out::ok(""));
        }
        let mut pos = args[1..].iter().map(String::as_str);
        let mut positional: [&str; 3] = [""; 3];
        let mut count = 0;
        while let Some(arg) = pos.next() {
            if arg == "--user" {
                let _ = pos.next();
                continue;
            }
            if arg == "--uid" || arg.starts_with("--") {
                continue;
            }
            if count < positional.len() {
                positional[count] = arg;
                count += 1;
            }
        }
        if count < 2 {
            return None;
        }
        let pkg = positional[0];
        let op = positional[1];
        if self.sdk() < 28 && op == "RUN_ANY_IN_BACKGROUND" && matches!(sub, "get" | "set") {
            return Some(Out::err(
                format!("Error: Unknown operation string: {op}\n"),
                255,
            ));
        }
        let key = format!("{pkg}|{op}");
        Some(match sub {
            "get" => {
                let mode = self
                    .appops
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| "allow".into());
                Out::ok(format!("{op}: {mode}\n"))
            }
            "set" => {
                let mode = if count >= 3 {
                    positional[2].to_string()
                } else {
                    "allow".into()
                };
                self.appops.insert(key, mode);
                Out::ok("")
            }
            _ => return None,
        })
    }

    pub(super) fn dumpsys(&mut self, args: &[String], clock: f64) -> Option<Out> {
        let key = format!("dumpsys {}", args.join(" "));
        if let Some(text) = self.texts.get(&key) {
            let text = text.clone();
            return Some(Out::ok(match args.first().map(String::as_str) {
                Some("meminfo") if args.len() == 1 => self.without_stopped_processes(&text),
                Some("activity") if args.len() == 2 && args[1] == "settings" => {
                    self.render_activity_settings(&text)
                }
                _ => text,
            }));
        }
        let first = args.first()?.as_str();
        Some(Out::ok(match first {
            "package" if args.len() == 2 => self.dumpsys_package(&args[1]),
            "usagestats" => self.usagestats(clock),
            "procstats" => self.procstats(),
            // AOSP's default, served only for a profile with no capture, so a
            // generated profile never writes it out as if the device said it.
            "activity" if args.len() == 2 && args[1] == "settings" => self.render_activity_settings(
                "ACTIVITY MANAGER SETTINGS (dumpsys activity settings) activity_manager_constants:\n  max_cached_processes=32\n  power_check_interval=300000\n  power_check_max_cpu_1=25\n  power_check_max_cpu_2=25\n  power_check_max_cpu_3=10\n  power_check_max_cpu_4=2\n  service_restart_duration=1000\n  service_min_restart_time_between=10000\n\n  CUR_MAX_CACHED_PROCESSES=32\n  CUR_MAX_EMPTY_PROCESSES=16\nCachedAppOptimizer settings\n  use_compaction=false\n",
            ),
            "activity" if args.len() == 2 && args[1] == "activities" => {
                let resumed = self
                    .home
                    .role_holder
                    .as_deref()
                    .or_else(|| {
                        self.home
                            .preferred
                            .as_deref()
                            .and_then(|p| p.split('/').next())
                    })
                    .unwrap_or("com.google.android.tvlauncher");
                format!(
                    "ACTIVITY MANAGER ACTIVITIES (dumpsys activity activities)\n  mResumedActivity: ActivityRecord{{sim u0 {resumed}/.MainActivity t1}}\n"
                )
            }
            "wifi" if args.len() == 1 => {
                if self.network.is_some() {
                    "Wi-Fi is enabled\nmWifiInfo SSID: \"SimulatedWiFi\", BSSID: 02:00:00:00:00:00, Supplicant state: COMPLETED, RSSI: -52, Link speed: 866Mbps, Frequency: 5180MHz, Net ID: 0\n".into()
                } else {
                    "Wi-Fi is disabled\nmWifiInfo SSID: <unknown ssid>, Supplicant state: DISCONNECTED, RSSI: -127, Link speed: -1Mbps, Frequency: -1MHz\n".into()
                }
            }
            "dropbox" => {
                if args.get(1).map(String::as_str) == Some("--print") {
                    String::new()
                } else {
                    "Drop box contents: 0 entries\n".into()
                }
            }
            "diskstats" => {
                let updated: Vec<&str> = self
                    .packages
                    .iter()
                    .filter(|(_, p)| p.installed && (!p.system || p.updated_on_data))
                    .map(|(n, _)| n.as_str())
                    .collect();
                let names_json = serde_json::to_string(&updated).unwrap_or_else(|_| "[]".into());
                let sizes: Vec<u64> = updated
                    .iter()
                    .map(|n| {
                        if self.package(n).is_some_and(|p| p.updated_on_data) {
                            67_108_864
                        } else {
                            16_777_216
                        }
                    })
                    .collect();
                let sizes_json = serde_json::to_string(&sizes).unwrap_or_else(|_| "[]".into());
                format!("Data-Free: {}K / 11534336K\nPackage Names: {names_json}\nApp Sizes: {sizes_json}\n", self.data_avail_kb)
            }
            "alarm" if args.len() == 1 => self.render_alarm_settings(),
            "jobscheduler" if args.len() == 1 => self.render_jobscheduler_settings(),
            // Synthetic: see `webview_update`.
            "webviewupdate" if args.len() == 1 => self.webview_update(),
            _ => return None,
        }))
    }

    /// Overlay live `device_config` and `activity_manager_constants` changes
    /// onto `dumpsys activity settings` while continuing to ignore
    /// `global.background_process_limit` (#99).
    fn render_activity_settings(&self, base: &str) -> String {
        let cap_override = self
            .device_config
            .get("activity_manager")
            .and_then(|ns| ns.get("max_cached_processes"))
            .and_then(|v| v.parse::<u32>().ok());
        let compaction_override = self
            .device_config
            .get("activity_manager")
            .and_then(|ns| ns.get("use_compaction"))
            .filter(|v| matches!(v.as_str(), "true" | "false"))
            .cloned();
        let am_constants: BTreeMap<String, String> = self
            .settings
            .get("global")
            .and_then(|ns| ns.get("activity_manager_constants"))
            .map(|raw| {
                crate::engine::tuning::parse_constants_list(raw)
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();

        let mut out = String::new();
        for line in base.lines() {
            let indent_len = line.len() - line.trim_start().len();
            let indent = &line[..indent_len];
            let trimmed = line.trim_start();
            if trimmed.starts_with("CUR_MAX_CACHED_PROCESSES=") {
                if let Some(cap) = cap_override {
                    out.push_str(&format!("{indent}CUR_MAX_CACHED_PROCESSES={cap}\n"));
                    continue;
                }
            } else if trimmed.starts_with("max_cached_processes=") {
                if let Some(cap) = cap_override {
                    out.push_str(&format!("{indent}max_cached_processes={cap}\n"));
                    continue;
                }
            } else if trimmed.starts_with("use_compaction=") {
                if let Some(ref comp) = compaction_override {
                    out.push_str(&format!("{indent}use_compaction={comp}\n"));
                    continue;
                }
            } else if let Some((k, _)) = trimmed.split_once('=') {
                if let Some(val) = am_constants.get(k) {
                    out.push_str(&format!("{indent}{k}={val}\n"));
                    continue;
                }
            }
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    /// Render `dumpsys alarm` `Settings:` from the SDK-appropriate backend
    /// (`global.alarm_manager_constants` on API 26–30; `device_config alarm_manager`
    /// on API 31+).
    fn render_alarm_settings(&self) -> String {
        use crate::engine::tuning::{
            format_android_duration_ms, parse_android_duration_ms, parse_constants_list,
        };
        let sdk = self.sdk();
        if sdk < 26 {
            return "Current Alarm Manager state:\n".to_string();
        }
        if sdk <= 30 {
            let map: BTreeMap<String, String> = self
                .settings
                .get("global")
                .and_then(|ns| ns.get("alarm_manager_constants"))
                .map(|raw| parse_constants_list(raw).into_iter().collect())
                .unwrap_or_default();
            let min_interval = map
                .get("min_interval")
                .and_then(|v| parse_android_duration_ms(v))
                .unwrap_or(60_000);
            let allow_while_idle = map
                .get("allow_while_idle_long_time")
                .and_then(|v| parse_android_duration_ms(v))
                .unwrap_or(540_000);
            return format!(
                "Current Alarm Manager state:\n  Settings:\n    min_interval={}\n    allow_while_idle_long_time={}\n",
                format_android_duration_ms(min_interval),
                format_android_duration_ms(allow_while_idle),
            );
        }
        let min_interval = self
            .device_config
            .get("alarm_manager")
            .and_then(|ns| ns.get("min_interval"))
            .and_then(|v| parse_android_duration_ms(v))
            .unwrap_or(60_000);
        format!(
            "Current Alarm Manager state:\n  Settings:\n    min_interval={}\n",
            format_android_duration_ms(min_interval),
        )
    }

    /// Render `dumpsys jobscheduler` constants from the SDK-appropriate
    /// backend (`global.job_scheduler_constants` on API 29–30; `device_config
    /// jobscheduler` on API 31+).
    fn render_jobscheduler_settings(&self) -> String {
        use crate::engine::tuning::parse_constants_list;
        let sdk = self.sdk();
        if sdk < 29 {
            return "Settings:\n  min_ready_jobs_count=5\n".to_string();
        }
        if sdk <= 30 {
            let map: BTreeMap<String, String> = self
                .settings
                .get("global")
                .and_then(|ns| ns.get("job_scheduler_constants"))
                .map(|raw| parse_constants_list(raw).into_iter().collect())
                .unwrap_or_default();
            let int_or = |key: &str, default: u32| -> u32 {
                map.get(key)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(default)
            };
            let on_normal = int_or("max_job_max_bg_on_normal", 6);
            let off_normal = int_or("max_job_max_bg_off_normal", 6);
            if sdk == 29 {
                return format!(
                    "Settings:\n  max_job_max_bg_on_normal={on_normal}\n  max_job_max_bg_off_normal={off_normal}\n"
                );
            }
            let min_ready = int_or("min_ready_non_active_jobs_count", 5);
            return format!(
                "Settings:\n  min_ready_non_active_jobs_count={min_ready}\n  max_job_max_bg_on_normal={on_normal}\n  max_job_max_bg_off_normal={off_normal}\n"
            );
        }

        let dc_int_or = |key: &str, default: u32| -> u32 {
            self.device_config
                .get("jobscheduler")
                .and_then(|ns| ns.get(key))
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(default)
        };
        let min_ready = dc_int_or("min_ready_non_active_jobs_count", 5);
        if sdk <= 33 {
            let on_normal = dc_int_or("concurrency_max_bg_screen_on_normal", 6);
            let off_normal = dc_int_or("concurrency_max_bg_screen_off_normal", 10);
            format!(
                "Settings:\n  min_ready_non_active_jobs_count={min_ready}\nConcurrency:\n  concurrency_max_bg_screen_on_normal={on_normal} \n  concurrency_max_bg_screen_off_normal={off_normal} \n"
            )
        } else {
            format!("Settings:\n  min_ready_non_active_jobs_count={min_ready}\n")
        }
    }

    /// A disabled or uninstalled app has no process; drop its rows from the
    /// captured memory report so the Health tab sees what a real device would.
    fn without_stopped_processes(&self, text: &str) -> String {
        let stopped: Vec<&str> = self
            .packages
            .iter()
            .filter(|(_, p)| !p.enabled || !p.installed)
            .map(|(n, _)| n.as_str())
            .collect();
        text.lines()
            .filter(|line| {
                let Some((_, rest)) = line.split_once("K: ") else {
                    return true;
                };
                let process = rest.split([' ', ':']).next().unwrap_or("");
                !stopped.contains(&process)
            })
            .map(|l| format!("{l}\n"))
            .collect()
    }

    /// A synthetic WebViewUpdateService report in AOSP's format, for a
    /// profile with no capture of it (no checked-in profile has one; the
    /// capture script doesn't record it). It names the first enabled stock
    /// provider from a fixed list, which is the simulator's guess and not
    /// Android's choice: real devices pick by validity and the user's
    /// setting. It exists so role reads get an answer offline; a test of
    /// which provider is current must supply an explicit
    /// `dumpsys webviewupdate` text instead.
    fn webview_update(&self) -> String {
        let current = [
            "com.google.android.webview",
            "com.android.webview",
            "com.android.chrome",
        ]
        .into_iter()
        .find(|pkg| self.package(pkg).is_some_and(|p| p.installed && p.enabled));
        let line = match current {
            Some(pkg) => format!("  Current WebView package (name, version): ({pkg}, 1.0)\n"),
            None => "  Current WebView package is null\n".to_string(),
        };
        format!("Current WebView Update Service state\n  Multiprocess enabled: true\n{line}")
    }

    fn dumpsys_package(&self, pkg: &str) -> String {
        let Some(p) = self.package(pkg) else {
            return format!("Unable to find package: {pkg}\n");
        };
        let mut out = format!(
            "Packages:\n  Package [{pkg}] (5f1e2d3):\n    userId=10123\n    pkg=Package{{5f1e2d3 {pkg}}}\n    codePath={}\n    versionName=1.0\n    enabled={}\n    User 0: ceDataInode=0 installed={} hidden=false suspended=false stopped=false notLaunched=false enabled={}\n",
            apk_path(pkg, p).rsplit_once('/').map(|(d, _)| d).unwrap_or("/data/app"),
            if p.enabled { 0 } else { 3 },
            p.installed,
            if p.enabled { 0 } else { 3 },
        );
        let perms: Vec<(&str, bool)> = self
            .permissions
            .iter()
            .filter_map(|(k, v)| {
                let (kp, perm) = k.split_once('|')?;
                (kp == pkg).then_some((perm, *v))
            })
            .collect();
        if !perms.is_empty() {
            out.push_str("      runtime permissions:\n");
            for (perm, granted) in perms {
                out.push_str(&format!(
                    "        {perm}: granted={granted}, flags=[ USER_SET ]\n"
                ));
            }
        }
        out
    }

    fn usagestats(&self, _clock: f64) -> String {
        let mut out = String::from("user=0\n In-memory daily stats\n  timeRange=\"2026-09-29, 00:00 - 2026-09-30, 00:00\"\n  packages\n");
        for (i, (name, p)) in self.packages.iter().enumerate() {
            if !p.installed || p.system || i % 3 == 0 {
                continue;
            }
            out.push_str(&format!(
                "    package={name} totalTimeUsed=\"0{}:1{}\" lastTimeUsed=\"2026-09-2{} 20:1{}:00\" totalTimeVisible=\"00:10\" lastTimeVisible=\"2026-09-29 20:10:00\" lastTimeComponentUsed=\"2026-09-29 20:10:00\" totalTimeFS=\"00:00\" lastTimeFS=\"1970-01-01 00:00:00\" appLaunchCount={}\n",
                i % 9,
                i % 6,
                i % 9,
                i % 6,
                i % 7 + 1
            ));
        }
        out
    }

    fn procstats(&self) -> String {
        let mut out = String::from("AGGREGATED OVER LAST 3 HOURS:\n");
        let fg_candidate = "com.google.android.youtube.tv";
        if self.usable(fg_candidate) {
            out.push_str(&format!(
                "  * {fg_candidate} / u0a42 / v1:\n      TOTAL: 100%\n      Top: 82.0%\n      Cached: 18.0%\n"
            ));
        }
        let bg_candidates = [
            ("com.plexapp.android", 14.2, Some(10.0)),
            ("com.netflix.ninja", 4.5, Some(18.0)),
            ("com.google.android.feedback", 2.1, Some(14.5)),
            ("com.nvidia.shield.remote.server", 1.8, None),
        ];
        let mut emitted = false;
        for (pkg, bg, cached) in bg_candidates {
            if !self.usable(pkg) {
                continue;
            }
            emitted = true;
            out.push_str(&format!(
                "  * {pkg} / u0a48 / v1:\n      TOTAL: 100%\n      Bg: {bg:.1}%\n"
            ));
            if let Some(c) = cached {
                out.push_str(&format!("      Cached: {c:.1}%\n"));
            }
        }
        if !emitted {
            for (pkg, _) in self
                .packages
                .iter()
                .filter(|(n, _)| self.usable(n) && n != fg_candidate)
                .take(3)
            {
                out.push_str(&format!(
                    "  * {pkg} / u0a55 / v1:\n      TOTAL: 100%\n      Bg: 5.0%\n      Cached: 12.0%\n"
                ));
            }
        }
        out.push_str("\nRun time Stats:\n  SOff/Norm: +2h45m00s100ms (91.7%)\n");
        out
    }

    fn proc_file(&self, path: &str, clock: f64) -> Option<String> {
        let uptime = self.uptime_base + clock;
        let ticks = (uptime * 100.0) as u64;
        Some(match path {
            "/proc/uptime" => format!("{uptime:.2} {:.2}\n", uptime * 3.1),
            "/proc/meminfo" if !self.files.contains_key("/proc/meminfo") => format!(
                "MemTotal:        3000000 kB\nMemFree:          400000 kB\nMemAvailable:    {} kB\n",
                self.mem_available_kb
            ),
            "/proc/stat" => {
                let busy = ticks / 4;
                format!(
                    "cpu  {} 0 {} {} 0 0 0 0 0 0\ncpu0 {} 0 {} {} 0 0 0 0 0 0\n",
                    busy,
                    busy / 3,
                    ticks * 4 - busy,
                    busy / 4,
                    busy / 12,
                    ticks - busy / 4
                )
            }
            "/proc/net/dev" => {
                let rx = (uptime * 1_500_000.0) as u64;
                let tx = (uptime * 40_000.0) as u64;
                format!(
                    "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo:    1000      10    0    0    0     0          0         0     1000      10    0    0    0     0       0          0\n  eth0: {rx} {} 0 0 0 0 0 0 {tx} {} 0 0 0 0 0 0\n",
                    rx / 1400,
                    tx / 1400
                )
            }
            _ => return None,
        })
    }

    /// A MAC address derived from the serial, so every simulated TV has its
    /// own and it never changes between runs.
    fn sim_mac(&self) -> String {
        let h = self
            .serial
            .bytes()
            .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
        format!(
            "00:1a:11:{:02x}:{:02x}:{:02x}",
            (h >> 16) & 0xff,
            (h >> 8) & 0xff,
            h & 0xff
        )
    }

    /// Loopback, plus `wlan0` at the TV's LAN address when it has one.
    fn sysfs_net(&self) -> Vec<(String, String)> {
        let mut out = vec![(
            "/sys/class/net/lo/address".to_string(),
            "00:00:00:00:00:00".to_string(),
        )];
        if self.network.is_some() {
            out.push(("/sys/class/net/wlan0/address".into(), self.sim_mac()));
        }
        out
    }

    /// `ip -o -4 addr show`, `ip -o link show`, and `ip route get <target>`.
    fn ip(&self, args: &[String]) -> Option<Out> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let ip = self.network.as_ref().map(|n| n.ip.clone());
        let out = match args.as_slice() {
            ["-o", "-4", "addr", "show"] => {
                let mut out = "1: lo    inet 127.0.0.1/8 scope host lo\\       valid_lft forever preferred_lft forever\n".to_string();
                if let Some(ip) = ip {
                    out.push_str(&format!(
                        "3: wlan0    inet {ip}/24 scope global wlan0\\       valid_lft forever preferred_lft forever\n"
                    ));
                }
                out
            }
            ["-o", "link", "show"] => {
                let mut out = "1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536 qdisc noqueue state UNKNOWN mode DEFAULT\\    link/loopback 00:00:00:00:00:00 brd 00:00:00:00:00:00\n".to_string();
                if ip.is_some() {
                    out.push_str(&format!(
                        "3: wlan0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 qdisc mq state UP mode DORMANT\\    link/ether {} brd ff:ff:ff:ff:ff:ff\n",
                        self.sim_mac()
                    ));
                }
                out
            }
            ["route", "get", target] => {
                if let Some(ip) = ip {
                    format!("{target} via 192.0.2.254 dev wlan0 src {ip} uid 2000 \n    cache \n")
                } else {
                    return Some(Out::err("RTNETLINK answers: Network is unreachable\n", 2));
                }
            }
            _ => return None,
        };
        Some(Out::ok(out))
    }

    /// `grep [-H] PATTERN FILE…` over device files: `path:line` for each
    /// matching line. Only a literal pattern or `.` (any non-empty line).
    fn grep_files(&self, args: &[String], globbed: &[bool]) -> Out {
        let operands: Vec<(usize, &String)> = args
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.starts_with('-'))
            .collect();
        let pattern = operands[0].1.as_str();
        let mut files: Vec<(String, String)> = self.sysfs_net();
        files.extend(self.files.iter().map(|(p, b)| (p.clone(), b.clone())));
        let mut out = Out::default();
        let mut any = false;
        for (i, path) in &operands[1..] {
            let glob = globbed.get(i + 1).copied().unwrap_or(false);
            for (p, body) in &files {
                if !(if glob {
                    glob_match(path, p)
                } else {
                    p == *path
                }) {
                    continue;
                }
                for line in body.lines() {
                    if (pattern == "." && !line.is_empty())
                        || (pattern != "." && line.contains(pattern))
                    {
                        out.stdout.push_str(&format!("{p}:{line}\n"));
                        any = true;
                    }
                }
            }
        }
        if !any {
            out.code = 1;
        }
        out
    }

    fn cat(&self, args: &[String], globbed: &[bool], clock: f64) -> Out {
        let mut out = Out::default();
        for (i, path) in args.iter().enumerate() {
            if globbed.get(i + 1).copied().unwrap_or(false) {
                let mut any = false;
                for (p, body) in &self.files {
                    if glob_match(path, p) {
                        out.stdout.push_str(body);
                        any = true;
                    }
                }
                if !any {
                    out.stderr
                        .push_str(&format!("cat: {path}: No such file or directory\n"));
                    out.code = 1;
                }
                continue;
            }
            if let Some(body) = self
                .proc_file(path, clock)
                .or_else(|| self.files.get(path).cloned())
            {
                out.stdout.push_str(&body);
            } else {
                out.stderr
                    .push_str(&format!("cat: {path}: No such file or directory\n"));
                out.code = 1;
            }
        }
        out
    }

    fn ls(&self, args: &[String]) -> Out {
        let path = args
            .iter()
            .rfind(|a| !a.starts_with('-'))
            .cloned()
            .unwrap_or_else(|| "/".into());
        let path = path.trim_end_matches('/');
        let mut out = String::from("total 24\n");
        let mut found = false;
        for p in self.files.keys() {
            let Some(rest) = p.strip_prefix(&format!("{path}/")) else {
                continue;
            };
            if rest.contains('/') {
                continue;
            }
            found = true;
            let size = self.files[p].len();
            out.push_str(&format!(
                "-rw-rw---- 1 u0_a10 media_rw {size} 2026-09-20 12:00 {rest}\n"
            ));
        }
        let mut dirs: Vec<&str> = self
            .files
            .keys()
            .filter_map(|p| p.strip_prefix(&format!("{path}/")))
            .filter_map(|rest| rest.split_once('/').map(|(d, _)| d))
            .collect();
        dirs.dedup();
        for d in dirs {
            found = true;
            out.push_str(&format!(
                "drwxrwx--x 2 u0_a10 media_rw 3452 2026-09-20 12:00 {d}\n"
            ));
        }
        if !found && !matches!(path, "/sdcard" | "/storage/emulated/0" | "") {
            return Out::err(format!("ls: {path}: No such file or directory\n"), 1);
        }
        Out::ok(out)
    }

    fn am(&mut self, args: &[String]) -> Option<Out> {
        let sub = args.first()?.as_str();
        Some(match sub {
            "start" => {
                if let Some(out) = self.start_component(args) {
                    return Some(out);
                }
                let intent = args[1..].join(" ");
                self.started.push(intent.clone());
                let wait = args.iter().any(|a| a == "-W");
                let mut out = format!("Starting: Intent {{ {intent} }}\n");
                if wait {
                    out.push_str(
                        "Status: ok\nLaunchState: WARM\nTotalTime: 120\nWaitTime: 130\nComplete\n",
                    );
                }
                Out::ok(out)
            }
            "send-trim-memory" => {
                self.mem_available_kb = self.mem_available_kb.saturating_add(12_288);
                Out::ok("")
            }
            "force-stop" | "kill" | "kill-all" => Out::ok(""),
            _ => return None,
        })
    }

    fn ping(&self, args: &[String]) -> Out {
        let mut count: u32 = 1;
        let mut target: Option<&str> = None;
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "-c" => {
                    if let Some(val) = args.get(i + 1) {
                        if let Ok(n) = val.parse::<u32>() {
                            count = n.max(1);
                        }
                        i += 2;
                        continue;
                    }
                }
                "-i" | "-W" | "-w" | "-t" | "-s" => {
                    i += 2;
                    continue;
                }
                a if a.starts_with('-') => {}
                a => target = Some(a),
            }
            i += 1;
        }
        let Some(host) = target else {
            return Out::err("ping: usage error: Destination address required\n", 2);
        };
        if let Some(text) = self.texts.get(&format!("ping {host}")) {
            let code = if text.contains("unknown host")
                || text.contains("Temporary failure")
                || text.contains("Network is unreachable")
            {
                2
            } else if text.contains("100% packet loss") {
                1
            } else {
                0
            };
            return Out::with_code(text.clone(), code);
        }
        if self.network.is_none() {
            if host.parse::<std::net::Ipv4Addr>().is_ok() {
                return Out::with_code("connect: Network is unreachable\n", 2);
            }
            return Out::with_code(format!("ping: unknown host {host}\n"), 2);
        }
        let resolved_ip = if host.parse::<std::net::Ipv4Addr>().is_ok() {
            host
        } else {
            "142.250.80.4"
        };
        let ms = if host == "192.0.2.254" || host.starts_with("192.168.") || host.starts_with("10.")
        {
            "1.4"
        } else {
            "12.3"
        };
        Out::ok(format!(
            "PING {host} ({resolved_ip}) 56(84) bytes of data.\n\
             64 bytes from {resolved_ip}: icmp_seq=1 ttl=64 time={ms} ms\n\
             --- {host} ping statistics ---\n\
             {count} packets transmitted, {count} received, 0% packet loss, time 100ms\n\
             rtt min/avg/max/mdev = {ms}/{ms}/{ms}/0.1 ms\n"
        ))
    }
}

/// The package a `query-activities` call is narrowed to: its last argument,
/// when that isn't a flag, an action or a category.
fn launch_package(args: &[String]) -> Option<&str> {
    let last = args.last()?.as_str();
    (!last.starts_with('-') && !last.starts_with("android.intent.") && args.len() > 1)
        .then_some(last)
}

fn apk_path(name: &str, p: &Package) -> String {
    if !p.system || p.updated_on_data {
        format!("/data/app/~~sim/{name}-1/base.apk")
    } else {
        format!("/system/priv-app/{name}/{name}.apk")
    }
}

fn unknown_package(verb: &str, pkg: &str) -> Out {
    Out {
        stdout: String::new(),
        stderr: format!(
            "Exception occurred while executing '{verb}':\njava.lang.IllegalArgumentException: Unknown package: {pkg}\n"
        ),
        code: 255,
    }
}

/// Shell execution context: a device plus the run's faults and gap log.
pub(crate) struct DeviceShell<'a> {
    pub dev: &'a mut Device,
    pub faults: &'a mut Vec<FaultRule>,
    pub gaps: &'a mut Vec<String>,
    pub stock: &'a [String],
    pub clock: &'a mut f64,
    pub timeout: Option<u64>,
    pub delay_ms: u64,
}

impl Exec for DeviceShell<'_> {
    fn aborted(&self) -> bool {
        self.timeout.is_some()
    }

    fn exec(&mut self, argv: &[String], globbed: &[bool], stdin: Option<&str>) -> Out {
        let text = argv.join(" ");
        let serial = self.dev.serial.clone();
        if let Some(effect) = super::faults::take(self.faults, FaultScope::Shell, &serial, &text) {
            match effect {
                FaultEffect::Fail {
                    stdout,
                    stderr,
                    exit_code,
                } => {
                    return Out {
                        stdout,
                        stderr,
                        code: exit_code,
                    }
                }
                FaultEffect::Ignore { stdout } => return Out::ok(stdout),
                FaultEffect::Output { stdout, exit_code } => {
                    return Out::with_code(stdout, exit_code)
                }
                FaultEffect::Timeout { delay_ms } => {
                    self.timeout = Some(delay_ms);
                    return Out::default();
                }
                FaultEffect::Delay { ms } => self.delay_ms += ms,
            }
        }
        let out = self.exec_inner(argv, globbed, stdin);
        match out {
            Some(o) => o,
            None => {
                self.gaps.push(text.clone());
                Out::err(
                    format!("/system/bin/sh: simulated device has no handler for: {text}\n"),
                    127,
                )
            }
        }
    }
}

impl DeviceShell<'_> {
    fn exec_inner(
        &mut self,
        argv: &[String],
        globbed: &[bool],
        stdin: Option<&str>,
    ) -> Option<Out> {
        let args = &argv[1..];
        let dev = &mut *self.dev;
        Some(match argv[0].as_str() {
            "true" | ":" => Out::ok(""),
            "false" => Out::with_code("", 1),
            "echo" => Out::ok(format!("{}\n", args.join(" "))),
            "printf" => Out::ok(printf(
                args.first().map(String::as_str).unwrap_or(""),
                &args[1.min(args.len())..],
            )),
            "sleep" => {
                *self.clock += args
                    .first()
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.0);
                Out::ok("")
            }
            "getprop" => dev.getprop(args),
            "settings" => dev.settings(args),
            "device_config" => dev.device_config(args),
            "pm" => return dev.pm(args, self.stock),
            "cmd" => match args.first().map(String::as_str) {
                Some("package") => return dev.pm(&args[1..], self.stock),
                Some("role") => return dev.role(&args[1..]),
                Some("appops") => return dev.appops(&args[1..]),
                Some("device_config") => dev.device_config(&args[1..]),
                _ => return None,
            },
            "appops" => return dev.appops(args),
            "dumpsys" => return dev.dumpsys(args, *self.clock),
            "wm" => return dev.wm(args),
            "am" => return dev.am(args),
            "content" => {
                if args.iter().any(|a| a.contains("SystemAppUninstall")) {
                    if let Some(reply) = dev.texts.get("SystemAppUninstall") {
                        Out::ok(reply.clone())
                    } else {
                        Out {
                            stdout: String::new(),
                            stderr: "Error while accessing provider:com.amazon.provider.SystemAppUninstall\nCould not find provider\n".into(),
                            code: 1,
                        }
                    }
                } else {
                    Out::ok("")
                }
            }
            "du" => {
                let target = args.last().map(String::as_str).unwrap_or("");
                Out::ok(format!("4096\t{target}\n"))
            }
            "monkey" => Out::ok("Events injected: 1\n"),
            "input" => {
                dev.input_log.push(args.join(" "));
                Out::ok("")
            }
            "top" => Out::ok(dev.texts.get("top -b -n 1")?.clone()),
            "df" => {
                let exact = format!("df {}", args.join(" "));
                if let Some(text) = dev.texts.get(&exact) {
                    Out::ok(text.clone())
                } else if args.iter().any(|a| a == "-k") {
                    let total_kb: u64 = 11_534_336;
                    let used_kb = total_kb.saturating_sub(dev.data_avail_kb);
                    Out::ok(format!(
                        "Filesystem     1K-blocks    Used Available Use% Mounted on\n/dev/block/dm-5 {total_kb} {used_kb} {} 78% /data\n",
                        dev.data_avail_kb
                    ))
                } else {
                    Out::ok(
                        dev.texts
                            .get("df -h /data")
                            .cloned()
                            .unwrap_or_else(|| "Filesystem       Size Used Avail Use% Mounted on\n/dev/block/dm-5   11G 8.4G  2.4G  78% /data\n".into()),
                    )
                }
            }
            "cat" if !args.is_empty() => dev.cat(args, globbed, *self.clock),
            "cat" => Out::ok(stdin.unwrap_or("").to_string()),
            "ls" => dev.ls(args),
            "rm" => {
                for a in args.iter().filter(|a| !a.starts_with('-')) {
                    let prefix = format!("{a}/");
                    dev.files.retain(|p, _| p != a && !p.starts_with(&prefix));
                }
                Out::ok("")
            }
            "find" => {
                let pattern = args
                    .iter()
                    .position(|a| a == "-name")
                    .and_then(|i| args.get(i + 1))
                    .cloned()
                    .unwrap_or_else(|| "*".into());
                let roots: Vec<&String> = args.iter().take_while(|a| !a.starts_with('-')).collect();
                let hits: String = dev
                    .files
                    .keys()
                    .filter(|p| roots.iter().any(|r| p.starts_with(r.as_str())))
                    .filter(|p| glob_match(&pattern, p.rsplit('/').next().unwrap_or(p)))
                    .map(|p| format!("{p}\n"))
                    .collect();
                Out::ok(hits)
            }
            "head" | "tail" => {
                let n: usize = args
                    .iter()
                    .find_map(|a| {
                        a.trim_start_matches('-')
                            .trim_start_matches('n')
                            .parse()
                            .ok()
                    })
                    .unwrap_or(10);
                let lines: Vec<&str> = stdin.unwrap_or("").lines().collect();
                let pick: Vec<&str> = if argv[0] == "head" {
                    lines.into_iter().take(n).collect()
                } else {
                    let skip = lines.len().saturating_sub(n);
                    lines.into_iter().skip(skip).collect()
                };
                Out::ok(pick.iter().map(|l| format!("{l}\n")).collect::<String>())
            }
            "ip" => return dev.ip(args),
            "ping" => dev.ping(args),
            "grep" if args.iter().filter(|a| !a.starts_with('-')).count() >= 2 => {
                dev.grep_files(args, globbed)
            }
            "grep" => {
                let extended = args.iter().any(|a| a == "-E");
                let pattern = args.iter().rfind(|a| !a.starts_with('-'))?.clone();
                let re = if extended {
                    regex::Regex::new(&pattern).ok()
                } else {
                    None
                };
                if extended && re.is_none() {
                    return Some(Out::err(format!("grep: invalid regex: {pattern}\n"), 2));
                }
                let hits: String = stdin
                    .unwrap_or("")
                    .lines()
                    .filter(|l| match &re {
                        Some(r) => r.is_match(l),
                        None => l.contains(&pattern),
                    })
                    .map(|l| format!("{l}\n"))
                    .collect();
                let code = i32::from(hits.is_empty());
                Out::with_code(hits, code)
            }
            "sed" => return run_sed(args, stdin.unwrap_or("")),
            "[" | "test" => return run_test(argv[0] == "[", args),
            "wc" => Out::ok(format!("{}\n", stdin.unwrap_or("").lines().count())),
            "stat" if args.first().map(String::as_str) == Some("-c") => Out::ok(
                args.iter()
                    .skip(2)
                    .map(|p| {
                        let size = self
                            .dev
                            .binary_files
                            .get(p)
                            .map(|b| b.len() as u64)
                            .or_else(|| self.dev.files.get(p).map(|s| s.len() as u64))
                            .unwrap_or_else(|| 4_000_000 + p.len() as u64 * 131_072);
                        format!("{size}\n")
                    })
                    .collect::<String>(),
            ),
            "id" => Out::ok("uid=2000(shell) gid=2000(shell)\n"),
            // No USB drive is plugged into a simulated TV.
            "sm" if matches!(
                args.first().map(String::as_str),
                Some("list-volumes") | Some("fstrim")
            ) =>
            {
                Out::ok("")
            }
            "reboot" => Out::ok(""),
            "screencap" => Out::ok(""),
            _ => return None,
        })
    }
}

fn bre_to_regex(pat: &str) -> String {
    let mut out = String::with_capacity(pat.len());
    let chars: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                '(' => out.push('('),
                ')' => out.push(')'),
                '{' => out.push('{'),
                '}' => out.push('}'),
                '+' => out.push('+'),
                '?' => out.push('?'),
                '|' => out.push('|'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
            i += 2;
        } else {
            if "(){}+?|".contains(chars[i]) {
                out.push('\\');
            }
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn sed_repl_to_regex(repl: &str) -> String {
    let mut out = String::with_capacity(repl.len());
    let chars: Vec<char> = repl.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            out.push_str(&format!("${{{}}}", chars[i + 1]));
            i += 2;
        } else if chars[i] == '$' {
            out.push_str("$$");
            i += 1;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn run_sed(args: &[String], stdin: &str) -> Option<Out> {
    let quiet = args.iter().any(|a| a == "-n");
    let mut script: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-n" {
            i += 1;
        } else if args[i] == "-e" {
            script = args.get(i + 1).map(String::as_str);
            break;
        } else if !args[i].starts_with('-') {
            script = Some(args[i].as_str());
            break;
        } else {
            i += 1;
        }
    }
    let script = script?.trim();
    let rest = script.strip_prefix('s')?;
    let mut chars = rest.chars();
    let delim = chars.next()?;
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in chars {
        if escaped {
            cur.push('\\');
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delim {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    parts.push(cur);
    if parts.len() < 2 {
        return None;
    }
    let pat = bre_to_regex(&parts[0]);
    let repl = sed_repl_to_regex(&parts[1]);
    let flags = parts.get(2).map(String::as_str).unwrap_or("");
    let re = regex::Regex::new(&pat).ok()?;
    let print_on_match = flags.contains('p');
    let global = flags.contains('g');

    let mut out = String::new();
    for line in stdin.lines() {
        if re.is_match(line) {
            let replaced = if global {
                re.replace_all(line, repl.as_str())
            } else {
                re.replace(line, repl.as_str())
            };
            if !quiet || print_on_match {
                out.push_str(&replaced);
                out.push('\n');
            }
        } else if !quiet {
            out.push_str(line);
            out.push('\n');
        }
    }
    Some(Out::ok(out))
}

fn run_test(bracket: bool, args: &[String]) -> Option<Out> {
    let expr = if bracket {
        if args.last().map(String::as_str) != Some("]") {
            return Some(Out::err("[: missing ]\n", 2));
        }
        &args[..args.len() - 1]
    } else {
        args
    };
    let ok = match expr {
        [] => false,
        [s] => !s.is_empty(),
        [op, s] if op == "-n" => !s.is_empty(),
        [op, s] if op == "-z" => s.is_empty(),
        [a, op, b] if op == "=" => a == b,
        [a, op, b] if op == "!=" => a != b,
        _ => return None,
    };
    Some(Out::with_code("", i32::from(!ok)))
}
