//! Launcher catalog + set-default commands.

use serde::Serialize;
use tauri::State;

use crate::engine::{
    active_fire_os_launcher, active_role_reason, add_accessibility_service, components_match,
    fire_os_evidence, format_accessibility_services, is_last_enabled_home_handler,
    is_valid_component_name, is_valid_package_name, launcher_rows, paired_transient_holders,
    parse_accessibility_enabled, parse_accessibility_services, pick_current_home,
    registered_fire_os_launchers, remove_accessibility_service,
    should_restore_accessibility_disabled, system_accessibility_use, ActiveRoles, DeviceProperties,
    FireOsEvidence, HomeReading, LauncherCatalog, LauncherStatus, SystemAccessibilityUse,
    ACCESSIBILITY_SHORTCUT_TARGET_KEY, SYSTEM_ACCESSIBILITY_FEATURES,
};
use crate::license::Feature;

use super::loader::launchers;
use super::{home_tracking, AppState};

/// Public so the desktop diagnostics bundle asks the device the *same*
/// question the launcher tab does — a bug report that used a different query
/// would describe a state the app never saw.
pub const HOME_HANDLER_QUERY: &str =
    "cmd package query-activities -a android.intent.action.MAIN -c android.intent.category.HOME --user 0";

/// Per-step progress sink for `set_default_launcher`. The multi-strategy
/// switch can take a few seconds (enable → role → set-home-activity → verify,
/// with backoff polls in between), so the frontend passes a Channel to narrate
/// each step. Internal callers (snapshot apply, tests) use `Progress::Silent`.
pub enum Progress {
    Channel(tauri::ipc::Channel<String>),
    Silent,
}

impl Progress {
    fn step(&self, msg: &str) {
        if let Progress::Channel(ch) = self {
            let _ = ch.send(msg.to_string());
        }
    }
}

#[tauri::command]
pub async fn list_launchers(
    state: State<'_, AppState>,
    serial: String,
) -> Result<Vec<LauncherStatus>, String> {
    list_launchers_impl(state.inner(), &serial).await
}

/// Device-free core of `list_launchers` so it can run against a mock driver.
pub async fn list_launchers_impl(
    state: &AppState,
    serial: &str,
) -> Result<Vec<LauncherStatus>, String> {
    // Installed + disabled package lists and HOME handlers in one round-trip.
    // Separate reads would buy no concurrency on the mobile transport, which
    // serializes every shell behind one connection.
    let adb = state.adb_snapshot().await;
    let cmd = [
        super::LIST_PACKAGES,
        super::LIST_DISABLED_PACKAGES,
        HOME_HANDLER_QUERY,
        HARDWARE_ID_READ,
    ];
    let out = crate::adb::shell_checked_batch(&*adb, serial, &cmd)
        .await
        .map_err(|e| format!("pm list packages: {e}"))?;
    let sections = crate::adb::parse_checked_batch(&out.stdout, 4, &[0, 1])?;

    let installed_pkgs = crate::adb::parse_installed_packages_output(&sections[0]);
    // An empty installed list must not hide every launcher's Enable path.
    if installed_pkgs.is_empty() {
        return Err("pm list packages: no packages reported".to_string());
    }
    let disabled_pkgs = crate::adb::parse_disabled_packages_output(&sections[1]);
    // The HOME query only adds "other handler" rows — an empty section (builds
    // where `cmd package` is limited) degrades to none rather than blanking
    // the whole list.
    if sections[2].is_empty() {
        tracing::warn!("query-activities returned nothing; listing catalog launchers only");
    }
    // HOME handlers only. Every TV app's launch activity declares
    // LEANBACK_LAUNCHER — that category is how an app gets a tile on the home
    // screen, not a claim to *be* the home screen — so listing it would turn
    // YouTube, Plex and the Play Store into "Home apps". An app that doesn't
    // declare HOME can still be tried from the Advanced picker, which says
    // honestly when Android won't accept it.
    let handler_pkgs = parse_home_handler_packages(&sections[2]);

    // Disabled handlers don't answer the HOME query — the tracker is what
    // keeps their rows (and the Enable path back) alive. Prune entries that
    // were re-enabled or uninstalled out-of-band.
    let device = home_tracking::TrackedDevice {
        serial,
        hardware_id: Some(sections[3].trim()),
    };
    let tracked = home_tracking::prune(&state.data_dir, device, &disabled_pkgs).await;

    Ok(launcher_rows(
        launchers(),
        &installed_pkgs,
        &disabled_pkgs,
        &handler_pkgs,
        &tracked,
    ))
}

/// `disable_launcher` — `disable_package` plus the launcher-specific guard:
/// refuses to disable the last enabled HOME handler, which would leave the
/// device with nowhere to land on Home. Non-catalog handlers are recorded in
/// the tracker so their row survives being disabled.
#[tauri::command]
pub async fn disable_launcher(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<crate::commands::apps::ActionResult, String> {
    let outcome = disable_launcher_impl(state.inner(), &serial, &package).await;
    match &outcome {
        Ok(r) => tracing::info!(%serial, %package, ok = r.ok, "disable launcher finished"),
        Err(e) => {
            tracing::info!(%serial, %package, ok = false, error = %e, "disable launcher finished")
        }
    }
    outcome
}

pub async fn disable_launcher_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<crate::commands::apps::ActionResult, String> {
    let refuse = |message: String| {
        Ok(crate::commands::apps::ActionResult {
            ok: false,
            message,
            partial: false,
        })
    };
    let adb = state.adb_snapshot().await;
    let Some(enabled_handlers) = read_enabled_home_handlers(&*adb, serial).await else {
        return refuse(format!(
            "Refusing to disable {package}: this TV's Home apps couldn't be read, so it can't \
             be proven another launcher stays enabled. Nothing was disabled."
        ));
    };
    if is_last_enabled_home_handler(package, &enabled_handlers, launchers()) {
        return refuse(format!(
            "Refusing to disable {package}: it's the only enabled launcher left on this \
             device. Enable another launcher first."
        ));
    }
    // Disabling a launcher is always Pro — never eligible for the Free trial disable.
    state.require_pro(Feature::CuratedDebloat)?;

    let result = crate::commands::apps::disable_package_impl(state, serial, package).await?;

    if result.ok && !launchers().contains(package) {
        let hardware_id = match adb.shell(serial, HARDWARE_ID_READ).await {
            Ok(out) if out.success() && !out.shell_reported_failure() => {
                Some(out.stdout.trim().to_string())
            }
            _ => None,
        };
        let device = home_tracking::TrackedDevice {
            serial,
            hardware_id: hardware_id.as_deref(),
        };
        home_tracking::record(&state.data_dir, device, package).await;
    }
    Ok(result)
}

/// The hardware id the disabled-launcher tracker keys entries by.
const HARDWARE_ID_READ: &str = "getprop ro.serialno";

/// The enabled HOME handlers, or `None` when the device didn't answer: a
/// failed or refused query, failure text, or an empty list. Android 8 has no
/// `query-activities` and answers "Unknown command", which lists nothing.
/// Every last-Home guard reads `None` as "can't be proven safe".
pub(crate) async fn read_enabled_home_handlers(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Option<Vec<String>> {
    let out = adb.shell(serial, HOME_HANDLER_QUERY).await.ok()?;
    if !out.success() || out.shell_reported_failure() {
        return None;
    }
    let handlers = parse_home_handler_packages(&out.stdout);
    (!handlers.is_empty()).then_some(handlers)
}

/// What `set_home_any` observed. It never disables anything, so a refusal
/// here always leaves the TV exactly as it was, plus the target enabled.
#[derive(Serialize)]
pub struct SetHomeAnyResult {
    pub ok: bool,
    /// Active launcher after the attempt; `None` when the device couldn't say.
    pub current_launcher: Option<String>,
    /// Whether the package declares a Home screen. `None` when the device
    /// can't answer the question (`query-activities` is Android 9+) — unknown
    /// claims nothing either way.
    pub declares_home: Option<bool>,
    /// The stock launcher still holds Home after the polite setters. On these
    /// builds only disabling stock hands Home over, which is the separate,
    /// confirmed "Disable stock launcher" step — never done here.
    pub stock_holds_home: bool,
    pub message: String,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

/// `set_home_any` — the Advanced picker's "set this app as Home". Enables the
/// package and tries the role API and set-home-activity, then verifies. Unlike
/// `set_default_launcher` it has no stock-takeover path at all: picking an app
/// must never imply disabling the stock launcher.
#[tauri::command]
pub async fn set_home_any(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    activity: Option<String>,
) -> Result<SetHomeAnyResult, String> {
    state.require_pro(Feature::LauncherTakeover)?;
    let result = set_home_any_impl(state.inner(), &serial, &package, activity.as_deref()).await;
    match &result {
        Ok(r) => tracing::info!(
            %serial,
            %package,
            ok = r.ok,
            current_launcher = r.current_launcher.as_deref().unwrap_or("unknown"),
            declares_home = ?r.declares_home,
            stock_holds_home = r.stock_holds_home,
            "set home (any app) finished"
        ),
        Err(e) => tracing::info!(
            %serial,
            %package,
            ok = false,
            error = %e,
            "set home (any app) finished"
        ),
    }
    result
}

/// An activity name as the picker may pass it: `.Main`, `Main` or a fully
/// qualified class. Interpolated into a shell command, so strict.
fn is_valid_activity_name(activity: &str) -> bool {
    let body = activity.strip_prefix('.').unwrap_or(activity);
    !body.is_empty()
        && body.split('.').all(|seg| {
            seg.chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && seg
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        })
}

pub async fn set_home_any_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    activity: Option<&str>,
) -> Result<SetHomeAnyResult, String> {
    // Picking a disabled stock launcher here enables it, so its paired setup
    // helper follows, once stock is confirmed back on (#158).
    let stock_was_disabled = stock_is_disabled_with_helper(state, serial, package).await;
    let mut result = set_home_any_core(state, serial, package, activity).await?;
    if stock_was_disabled {
        if let Some(warning) =
            restore_helper_if_stock_enabled(state, serial, package, &mut result.diagnostics).await
        {
            result.message = format!("{} {warning}", result.message);
        }
    }
    Ok(result)
}

/// Whether the helper may need restoring after this operation: a stock
/// launcher with a paired setup helper that is disabled, or whose state
/// couldn't be read (unknown is treated as "may need it", never as "no").
async fn stock_is_disabled_with_helper(state: &AppState, serial: &str, package: &str) -> bool {
    if !launchers().is_stock(package) || launchers().disable_with_for(package).is_empty() {
        return false;
    }
    let adb = state.adb_snapshot().await;
    match adb
        .shell(serial, &super::list_disabled_package(package))
        .await
    {
        Ok(out) if out.success() && !out.shell_reported_failure() => out
            .stdout
            .lines()
            .any(|l| l.trim() == format!("package:{package}")),
        _ => true,
    }
}

/// Re-enable `stock`'s paired helpers only once stock is confirmed enabled;
/// the helper on with stock off is the state that takes the Home button.
async fn restore_helper_if_stock_enabled(
    state: &AppState,
    serial: &str,
    stock: &str,
    diagnostics: &mut Vec<String>,
) -> Option<String> {
    let adb = state.adb_snapshot().await;
    let stock_now_enabled = match adb
        .shell(serial, &super::list_disabled_package(stock))
        .await
    {
        Ok(out) if out.success() && !out.shell_reported_failure() => Some(
            !out.stdout
                .lines()
                .any(|l| l.trim() == format!("package:{stock}")),
        ),
        _ => None,
    };
    match stock_now_enabled {
        Some(true) => reenable_paired_helpers(&*adb, serial, stock, diagnostics).await,
        Some(false) => None,
        None => Some(
            "Couldn't confirm the stock launcher is re-enabled, so Google TV's setup helper \
             was left disabled. Use Re-enable Setup Wraith once it is."
                .to_string(),
        ),
    }
}

async fn set_home_any_core(
    state: &AppState,
    serial: &str,
    package: &str,
    activity: Option<&str>,
) -> Result<SetHomeAnyResult, String> {
    let mut diagnostics = Vec::new();
    let refuse = |message: String, diagnostics: Vec<String>| SetHomeAnyResult {
        ok: false,
        current_launcher: None,
        declares_home: None,
        stock_holds_home: false,
        message,
        diagnostics,
    };
    if !is_valid_package_name(package) {
        return Ok(refuse(
            format!("Invalid package name: {package:?}"),
            diagnostics,
        ));
    }
    let activity = activity.map(str::trim).filter(|a| !a.is_empty());
    if let Some(a) = activity {
        if !is_valid_activity_name(a) {
            return Ok(refuse(format!("Invalid activity name: {a:?}"), diagnostics));
        }
    }

    let adb = state.adb_snapshot().await;
    let enable_result = adb.shell(serial, &format!("pm enable {package}")).await;
    if let Some(failure) = command_failure(&enable_result) {
        diagnostics.push(format!("pm enable {package} -> {failure}"));
        return Ok(refuse(
            format!("Couldn't enable {package}: {failure}"),
            diagnostics,
        ));
    }
    diagnostics.push(format!("pm enable {package} -> ok"));

    // Does it declare a Home screen? Only a query that listed at least one
    // component answers that; an empty or refused query leaves it unknown.
    let declared = adb
        .shell(
            serial,
            "cmd package query-activities --components -a android.intent.action.MAIN -c android.intent.category.HOME",
        )
        .await
        .ok()
        .filter(|out| out.success() && !out.shell_reported_failure())
        .map(|out| {
            out.stdout
                .lines()
                .map(str::trim)
                .filter(|l| l.contains('/'))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|components| !components.is_empty());
    let needle = format!("{package}/");
    let declared_component = declared
        .as_ref()
        .and_then(|c| c.iter().find(|l| l.starts_with(&needle)).cloned());
    let declares_home = declared.as_ref().map(|_| declared_component.is_some());
    diagnostics.push(format!(
        "query-activities HOME -> {}",
        match declares_home {
            Some(true) => "declares Home",
            Some(false) => "does not declare Home",
            None => "unavailable",
        }
    ));

    let mut candidates = Vec::new();
    if let Some(a) = activity {
        let class = if a.starts_with('.') || !a.contains('.') {
            format!(".{}", a.trim_start_matches('.'))
        } else {
            a.to_string()
        };
        candidates.push(format!("{package}/{class}"));
    }
    if let Some(c) = declared_component {
        if !candidates.contains(&c) {
            candidates.push(c);
        }
    }
    if activity.is_none() && declares_home != Some(true) {
        for guess in [
            ".MainActivity",
            ".Main",
            ".LauncherActivity",
            ".HomeActivity",
        ] {
            candidates.push(format!("{package}/{guess}"));
        }
    }

    let role = adb
        .shell(
            serial,
            &format!("cmd role add-role-holder android.app.role.HOME {package}"),
        )
        .await;
    diagnostics.push(match command_failure(&role) {
        Some(failure) => format!("cmd role add-role-holder HOME {package} -> {failure}"),
        None => format!("cmd role add-role-holder HOME {package} -> ok"),
    });
    let setters = try_home_setters(&*adb, serial, &candidates).await;
    diagnostics.extend(setters.attempts.iter().cloned());

    if verify_active(&*adb, serial, package, &mut diagnostics)
        .await
        .confirmed
    {
        focus_home(&*adb, serial, &Progress::Silent).await;
        return Ok(SetHomeAnyResult {
            ok: true,
            current_launcher: Some(package.to_string()),
            declares_home,
            stock_holds_home: false,
            message: format!("{package} is now the Home app."),
            diagnostics,
        });
    }

    let current = read_current_home(&*adb, serial)
        .await
        .ok()
        .and_then(|r| r.package);
    let now = current
        .as_deref()
        .map(|c| format!("Home is still {c}"))
        .unwrap_or_else(|| "Android didn't report which app holds Home".to_string());
    let stock_holds_home =
        declares_home != Some(false) && current.as_deref().is_some_and(|c| launchers().is_stock(c));
    let message = if declares_home == Some(false) {
        format!(
            "Android didn't accept {package} as Home; it doesn't declare a Home screen. \
             Nothing was disabled. {now}."
        )
    } else if stock_holds_home {
        format!(
            "Android took the request, but the stock launcher still holds Home. On this TV \
             only disabling the stock launcher hands Home over; that is the separate \
             \"Disable stock launcher\" step. Nothing was disabled. {now}."
        )
    } else if setters.accepted {
        format!(
            "Android accepted {package} as Home but hasn't switched yet. Press Home on the \
             TV, then Refresh. {now}."
        )
    } else {
        format!("Android didn't accept {package} as Home. Nothing was disabled. {now}.")
    };
    Ok(SetHomeAnyResult {
        ok: false,
        current_launcher: current,
        declares_home,
        stock_holds_home,
        message,
        diagnostics,
    })
}

/// `disable_stock_launcher` — the explicit, confirmed step that hands Home
/// from the stock launcher to `target`. Separate from every "set as Home"
/// action so it is never implied by picking an app.
///
/// Refuses unless `target` is an enabled Home handler, so disabling stock
/// always leaves somewhere for the Home key to land. When stock holds Home it
/// runs the same verify-or-restore takeover `set_default_launcher` uses; when
/// `target` already holds Home it disables the enabled stock launchers behind
/// it and restores them if Home moves.
#[tauri::command]
pub async fn disable_stock_launcher(
    state: State<'_, AppState>,
    serial: String,
    target: String,
) -> Result<SetLauncherResult, String> {
    state.require_pro(Feature::LauncherTakeover)?;
    let result =
        disable_stock_launcher_impl(state.inner(), &serial, &target, &Progress::Silent).await;
    log_launcher_result("disable stock launcher finished", &serial, &target, &result);
    result
}

/// One info line per launcher switch, where the outcome is final.
fn log_launcher_result(
    what: &'static str,
    serial: &str,
    package: &str,
    result: &Result<SetLauncherResult, String>,
) {
    match result {
        Ok(r) => tracing::info!(
            serial,
            package,
            ok = r.ok,
            strategy = r.strategy.as_deref().unwrap_or("none"),
            current_launcher = r.current_launcher.as_deref().unwrap_or("unknown"),
            stock_takeover_available = r.stock_takeover_available,
            "{what}"
        ),
        Err(e) => tracing::info!(serial, package, ok = false, error = %e, "{what}"),
    }
}

pub async fn disable_stock_launcher_impl(
    state: &AppState,
    serial: &str,
    target: &str,
    progress: &Progress,
) -> Result<SetLauncherResult, String> {
    let mut diagnostics = Vec::new();
    let refuse =
        |current: Option<String>, error: String, diagnostics: Vec<String>| SetLauncherResult {
            ok: false,
            strategy: None,
            current_launcher: current,
            last_error: Some(error),
            stock_takeover_available: false,
            diagnostics,
        };
    if !is_valid_package_name(target) {
        return Ok(refuse(
            None,
            format!("Invalid package name: {target:?}"),
            diagnostics,
        ));
    }
    if launchers().is_stock(target) {
        return Ok(refuse(
            None,
            format!("{target} is a stock launcher; pick the app that should take over Home."),
            diagnostics,
        ));
    }
    // Settings declares HOME only as a recovery hatch. Handing Home to it and
    // disabling stock would "verify" and leave the TV with no home screen.
    if crate::engine::launcher::safe_home_handlers().contains(&target) {
        return Ok(refuse(
            None,
            format!(
                "{target} is the Settings recovery fallback, not a launcher; pick a real launcher to take over Home."
            ),
            diagnostics,
        ));
    }

    if launchers().is_transient_home_holder(target) {
        return Ok(refuse(
            None,
            format!(
                "{target} is Google TV's setup helper, not a launcher; pick a real launcher to take over Home."
            ),
            diagnostics,
        ));
    }

    let adb = state.adb_snapshot().await;
    let handlers = match adb.shell(serial, HOME_HANDLER_QUERY).await {
        Ok(out) if out.success() && !out.shell_reported_failure() => {
            parse_home_handler_packages(&out.stdout)
        }
        _ => {
            return Ok(refuse(
                None,
                "Couldn't read this TV's Home apps, so disabling the stock launcher can't be \
                 proven safe. Nothing was disabled."
                    .to_string(),
                diagnostics,
            ))
        }
    };
    diagnostics.push(format!("query-activities HOME -> {}", handlers.join(", ")));

    if !handlers.iter().any(|h| h == target) {
        return Ok(refuse(
            None,
            format!(
                "{target} doesn't declare a Home screen, so disabling the stock launcher would \
                 leave the TV without one. Nothing was disabled."
            ),
            diagnostics,
        ));
    }
    let stocks: Vec<String> = handlers
        .iter()
        .filter(|h| launchers().is_stock(h))
        .filter(|h| {
            !matches!(
                crate::engine::classify_safety(h),
                crate::engine::Safety::NeverDisable { .. }
            )
        })
        .cloned()
        .collect();
    let protected_stocks: Vec<String> = handlers
        .iter()
        .filter(|h| launchers().is_stock(h))
        .filter(|h| {
            matches!(
                crate::engine::classify_safety(h),
                crate::engine::Safety::NeverDisable { .. }
            )
        })
        .cloned()
        .collect();
    if stocks.is_empty() {
        let message = if let Some(protected) = protected_stocks.first() {
            format!(
                "Refusing to disable {protected}: it is on the protected list and stays enabled \
                 on Fire OS. Use a supported launcher's accessibility service instead. Nothing \
                 was disabled."
            )
        } else {
            "No enabled stock launcher to disable.".to_string()
        };
        return Ok(refuse(None, message, diagnostics));
    }
    // Disabling every stock launcher in turn must never take the last Home.
    let mut remaining = handlers.clone();
    for stock in &stocks {
        if is_last_enabled_home_handler(stock, &remaining, launchers()) {
            return Ok(refuse(
                None,
                format!(
                    "Refusing to disable {stock}: it's the only enabled launcher left on this \
                     device. Nothing was disabled."
                ),
                diagnostics,
            ));
        }
        remaining.retain(|h| h != stock);
    }
    let roles = super::apps::fresh_active_roles(state, serial).await;
    if let Some((stock, reason)) = stocks
        .iter()
        .find_map(|stock| active_role_reason(stock, &roles).map(|reason| (stock, reason)))
    {
        return Ok(refuse(
            None,
            format!("Refusing to disable {stock}: {reason} Nothing was disabled."),
            diagnostics,
        ));
    }

    let reading = read_current_home(&*adb, serial).await.unwrap_or_default();
    diagnostics.push(match reading.package.as_deref() {
        Some(a) => format!("current Home -> {a}"),
        None => "current Home -> unavailable".to_string(),
    });
    diagnostics.extend(reading.note.clone());
    let active = reading.package;
    match active.as_deref() {
        Some(a) if stocks.iter().any(|s| s == a) => {
            if let Some(result) = stock_takeover(
                &*adb,
                serial,
                target,
                a,
                true,
                &roles,
                progress,
                &mut diagnostics,
            )
            .await
            {
                return Ok(result);
            }
            Ok(refuse(
                active.clone(),
                format!("{a} can't be disabled safely. Nothing was disabled."),
                diagnostics,
            ))
        }
        Some(a) if a == target => {
            let mut disabled = Vec::new();
            let mut failure = None;
            let mut protected_rejection = None;
            for stock in &stocks {
                progress.step(&format!("Disabling the stock launcher ({stock})"));
                let result = adb
                    .shell(serial, &format!("pm disable-user --user 0 {stock}"))
                    .await;
                match command_failure(&result) {
                    Some(f) => {
                        if protected_package_rejection(&result, stock) {
                            protected_rejection = Some(stock.clone());
                        }
                        diagnostics.push(format!("pm disable-user {stock} -> {f}"));
                        // An errored disable may still have landed; restore it too.
                        disabled.push(stock.clone());
                        failure = Some(format!("Stock-disable command failed for {stock}: {f}"));
                        break;
                    }
                    None => {
                        diagnostics.push(format!("pm disable-user {stock} -> ok"));
                        disabled.push(stock.clone());
                    }
                }
            }
            if failure.is_none() {
                let verification = verify_active(&*adb, serial, target, &mut diagnostics).await;
                if let Some(home) = verification.paired_target(target, &disabled) {
                    let empty = std::collections::HashSet::new();
                    match disable_paired_holders(
                        &*adb,
                        serial,
                        home,
                        &disabled,
                        Some(&handlers),
                        &roles,
                        &empty,
                        progress,
                        &mut diagnostics,
                    )
                    .await
                    {
                        Ok(held) => {
                            // A successful switch carries `last_error` only
                            // as a follow-up note.
                            return Ok(SetLauncherResult {
                                ok: true,
                                strategy: Some("disable_stock_takeover".into()),
                                current_launcher: Some(target.to_string()),
                                last_error: (!held.is_empty()).then(|| held_helpers_note(&held)),
                                stock_takeover_available: false,
                                diagnostics,
                            });
                        }
                        Err(reason) => failure = Some(reason),
                    }
                }
            }
            let mut unrestored: Vec<String> = Vec::new();
            for stock in &disabled {
                let restore = adb.shell(serial, &format!("pm enable {stock}")).await;
                if protected_package_rejection(&restore, stock) {
                    protected_rejection = Some(stock.clone());
                }
                diagnostics.push(match command_failure(&restore) {
                    Some(f) => {
                        unrestored.push(stock.clone());
                        format!("pm enable {stock} (restore) -> {f}")
                    }
                    None => format!("pm enable {stock} (restore) -> ok"),
                });
            }
            let current = read_current_home(&*adb, serial)
                .await
                .ok()
                .and_then(|r| r.package);
            Ok(refuse(
                current,
                format!(
                    "{}{}. {}",
                    protected_rejection
                        .as_deref()
                        .map(protected_package_guidance)
                        .unwrap_or_default(),
                    failure.unwrap_or_else(|| format!(
                        "Home moved away from {target} after the stock launcher was disabled"
                    )),
                    if unrestored.is_empty() {
                        "The stock launcher was re-enabled.".to_string()
                    } else {
                        format!(
                            "Re-enabling the stock launcher failed ({}); it may still be disabled. \
                             Use Emergency recovery or re-enable it from the launcher list.",
                            unrestored.join(", ")
                        )
                    }
                ),
                diagnostics,
            ))
        }
        other => Ok(refuse(
            active.clone(),
            format!(
                "Set {target} as Home first; Home is currently {}. Nothing was disabled.",
                other.unwrap_or("unknown")
            ),
            diagnostics,
        )),
    }
}

#[derive(Serialize)]
pub struct CurrentLauncher {
    pub package: Option<String>,
    pub activity: Option<String>,
    /// Why the answer differs from what `resolve-activity` said, when it does.
    /// For the diagnostics transcript only.
    pub note: Option<String>,
}

#[tauri::command]
pub async fn current_launcher(
    state: State<'_, AppState>,
    serial: String,
) -> Result<CurrentLauncher, String> {
    let adb = state.adb_snapshot().await;
    let reading = read_current_home(&*adb, &serial).await?;
    Ok(CurrentLauncher {
        package: reading.package,
        activity: reading.activity,
        note: reading.note,
    })
}

const RESOLVE_HOME: &str =
    "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME --user 0";
const HOME_ROLE_HOLDERS: &str = "cmd role get-role-holders android.app.role.HOME";

/// The current Home app, read the one way every caller uses: the launcher
/// rows' ACTIVE tag, snapshot capture and the restore plan, the disable-stock
/// preconditions and the diagnostics bundle. The HOME role holder wins,
/// unless the resolver names a stock launcher that overrides it (Android 10+);
/// `resolve-activity` is the fallback for builds without the
/// role command. See `engine::pick_current_home` for why.
///
/// `Err` only when neither source could be read at all.
pub async fn read_current_home(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
) -> Result<HomeReading, String> {
    let role = home_role_holders(adb, serial).await;
    let component = match adb.shell(serial, RESOLVE_HOME).await {
        Ok(out) if out.success() && !out.shell_reported_failure() => out
            .stdout
            .lines()
            .map(str::trim)
            .find(|l| l.contains('/'))
            .map(str::to_string),
        Ok(_) => None,
        Err(e) if role.is_none() => return Err(format!("resolve-activity: {e}")),
        Err(_) => None,
    };
    let reading = pick_current_home(role.as_deref(), component.as_deref(), launchers());
    if let Some(note) = &reading.note {
        tracing::info!(serial, note = note.as_str(), "current Home read");
    }
    Ok(reading)
}

/// `cmd role get-role-holders android.app.role.HOME`, or `None` when the
/// build has no such command, it failed, or it named no one.
async fn home_role_holders(adb: &dyn crate::adb::AdbDriver, serial: &str) -> Option<Vec<String>> {
    let out = adb.shell(serial, HOME_ROLE_HOLDERS).await.ok()?;
    if !out.success() || out.shell_reported_failure() {
        return None;
    }
    let holders: Vec<String> = out
        .stdout
        .lines()
        .flat_map(|l| l.split(','))
        .map(str::trim)
        .filter(|h| is_valid_package_name(h))
        .map(str::to_string)
        .collect();
    (!holders.is_empty()).then_some(holders)
}

#[derive(Serialize)]
pub struct SetLauncherResult {
    pub ok: bool,
    /// Identifier of the strategy that worked (or the last one tried on failure).
    /// One of: "role_api", "set_home_activity", "home_intent_kick",
    /// "disable_stock_takeover" (stock launcher disabled to hand HOME over —
    /// the only method that works on builds whose role/set-home-activity
    /// commands accept-but-ignore).
    pub strategy: Option<String>,
    /// Active launcher after the attempt — useful for the UI to render
    /// the post-action state.
    pub current_launcher: Option<String>,
    /// Verbatim ADB error from the last failed attempt, if relevant.
    pub last_error: Option<String>,
    /// True when the polite strategies failed but disabling the active
    /// *stock* launcher would hand HOME to the target (the only working
    /// method on accept-but-ignore builds). The UI asks the user and retries
    /// with `allow_stock_disable` — it is never done silently.
    pub stock_takeover_available: bool,
    /// Every command this attempt issued and what the device said back, in
    /// order. Launcher behavior varies enough between builds that a failure
    /// report is only actionable with the per-stage record; the UI offers it
    /// as copyable detail rather than showing it inline.
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

/// `set_default_launcher` — port of v1's multi-strategy promotion (PR #17/#18).
/// Strategy:
///   1. `pm enable <pkg>` — unblock a previously-disabled launcher.
///   2. Stock fast path: if a *stock* launcher currently holds HOME, try the
///      polite setters (role + set-home-activity) once and, if HOME still
///      resolves to stock, go straight to the opt-in disable-stock takeover.
///      An enabled stock launcher overrides set-home-activity / the role API
///      (they answer "Success" but HOME stays on stock; verified live on
///      Shield / Android 11), so the only reliable switch is to disable stock —
///      v1's Launcher-Wizard move. Other launchers are never touched.
///   3. Otherwise (switching between non-stock launchers) run the full ladder:
///      role API → set-home-activity over discovered/guessed HOME activities →
///      HOME-intent kick → disable-stock takeover as a last resort.
/// Every attempt is verified by re-resolving the active launcher, and the
/// takeover is gated on the caller's explicit `allow_stock_disable` opt-in.
#[tauri::command]
pub async fn set_default_launcher(
    state: State<'_, AppState>,
    serial: String,
    package: String,
    allow_stock_disable: Option<bool>,
    on_progress: tauri::ipc::Channel<String>,
) -> Result<SetLauncherResult, String> {
    state.require_pro(Feature::LauncherTakeover)?;
    let result = set_default_launcher_impl(
        state.inner(),
        &serial,
        &package,
        allow_stock_disable.unwrap_or(false),
        &Progress::Channel(on_progress),
    )
    .await;
    log_launcher_result("set default launcher finished", &serial, &package, &result);
    result
}

/// Reusable implementation — callable from inside other commands without
/// the `State<'_, T>` lifetime constraint getting in the way.
/// `allow_stock_disable` opts into the disable-stock-takeover last resort;
/// without it the caller gets `stock_takeover_available` back and decides.
pub async fn set_default_launcher_impl(
    state: &AppState,
    serial: &str,
    package: &str,
    allow_stock_disable: bool,
    progress: &Progress,
) -> Result<SetLauncherResult, String> {
    // "Enable & set default" on a disabled stock launcher: once stock is back
    // on, its paired setup helper comes back too (#158). Decided from the
    // package state before the switch, not from the switch's transcript.
    let stock_was_disabled = stock_is_disabled_with_helper(state, serial, package).await;
    let mut result =
        set_default_launcher_core(state, serial, package, allow_stock_disable, progress).await?;
    if stock_was_disabled {
        // On a successful switch `last_error` is otherwise empty, so the UI
        // shows this as a note beside the success message.
        if let Some(warning) =
            restore_helper_if_stock_enabled(state, serial, package, &mut result.diagnostics).await
        {
            result.last_error = Some(match result.last_error.take() {
                Some(e) => format!("{e} {warning}"),
                None => warning,
            });
        }
    }
    Ok(result)
}

/// The switch alone. Snapshot restore calls this directly: it only ever sets
/// an enabled launcher, and must not re-enable a setup helper on the way.
pub(crate) async fn set_default_launcher_core(
    state: &AppState,
    serial: &str,
    package: &str,
    allow_stock_disable: bool,
    progress: &Progress,
) -> Result<SetLauncherResult, String> {
    // Per-stage record of what was issued and what came back. A launcher
    // failure is only diagnosable with this: the same sequence succeeds on one
    // build and is silently ignored on another, and the difference is only
    // visible in the individual command results (GitHub #87).
    let mut diagnostics: Vec<String> = Vec::new();

    // `package` can come from a custom-launcher entry the user typed, so it's
    // interpolated into shell commands below — validate it first.
    if !is_valid_package_name(package) {
        return Ok(SetLauncherResult {
            ok: false,
            strategy: None,
            current_launcher: None,
            last_error: Some(format!("Invalid package name: {package:?}")),
            stock_takeover_available: false,
            diagnostics,
        });
    }

    // Setup Wraith declares HOME, but it is the setup wizard. Handing Home to
    // it, possibly with the stock launcher disabled, leaves no home screen.
    if launchers().is_transient_home_holder(package) {
        return Ok(SetLauncherResult {
            ok: false,
            strategy: None,
            current_launcher: None,
            last_error: Some(format!(
                "{package} is Google TV's setup helper, not a launcher; it can't be the default."
            )),
            stock_takeover_available: false,
            diagnostics,
        });
    }

    let adb = state.adb_snapshot().await;

    // 1. Enable the package — no-op for already-enabled.
    progress.step("Enabling this launcher");
    let enable_result = adb.shell(serial, &format!("pm enable {package}")).await;
    diagnostics.push(match command_failure(&enable_result) {
        Some(ref failure) => format!("pm enable {package} -> {failure}"),
        None => format!("pm enable {package} -> ok"),
    });
    if let Some(failure) = command_failure(&enable_result) {
        return Ok(SetLauncherResult {
            ok: false,
            strategy: None,
            current_launcher: None,
            last_error: Some(format!("Couldn't enable {package}: {failure}")),
            stock_takeover_available: false,
            diagnostics,
        });
    }

    // Stock fast path: when the launcher currently holding HOME is *stock*, the
    // polite setters can't win — an enabled stock launcher overrides
    // set-home-activity and the role API (they return "Success" but HOME keeps
    // resolving to stock; verified live on Shield / Android 11). So try the
    // cheap setters exactly once, and if HOME still resolves to stock go
    // straight to the opt-in disable-stock takeover rather than grinding the
    // full strategy ladder with its multi-second verify back-offs. Switches
    // between non-stock launchers fall through to the normal ladder below,
    // which works for them.
    let mut known_roles = ActiveRoles::default();
    let active_before = active_launcher(&*adb, serial).await;
    diagnostics.push(match active_before.as_deref() {
        Some(active) => format!("resolve-activity HOME -> {active}"),
        None => "resolve-activity HOME -> unavailable".to_string(),
    });
    if let Some(active) = active_before.clone() {
        let active_is_stock = launchers().is_stock(&active);
        if active_is_stock && active != package {
            progress.step("Assigning the Home role to it");
            let role_result = adb
                .shell(
                    serial,
                    &format!("cmd role add-role-holder android.app.role.HOME {package}"),
                )
                .await;
            diagnostics.push(match command_failure(&role_result) {
                Some(ref failure) => {
                    format!("cmd role add-role-holder HOME {package} -> {failure}")
                }
                None => format!("cmd role add-role-holder HOME {package} -> ok"),
            });
            progress.step("Registering it as the Home app");
            let candidates = home_activity_candidates(&*adb, serial, package).await;
            let setters = try_home_setters(&*adb, serial, &candidates).await;
            diagnostics.extend(setters.attempts.iter().cloned());
            // When the setters work they take effect immediately; when stock
            // overrides them they never will — one quick check is enough.
            progress.step("Checking whether Home switched over");
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            if active_launcher(&*adb, serial).await.as_deref() == Some(package) {
                focus_home(&*adb, serial, progress).await;
                return Ok(SetLauncherResult {
                    ok: true,
                    strategy: Some("set_home_activity".into()),
                    current_launcher: Some(package.to_string()),
                    last_error: None,
                    stock_takeover_available: false,
                    diagnostics,
                });
            }
            let roles = takeover_roles(state, serial, package, &active, &mut known_roles).await;
            if let Some(result) = stock_takeover(
                &*adb,
                serial,
                package,
                &active,
                allow_stock_disable,
                &roles,
                progress,
                &mut diagnostics,
            )
            .await
            {
                return Ok(result);
            }
            // Stock is on the NEVER_DISABLE list — fall through to the ladder,
            // which will at least try the polite strategies and report cleanly.
        }
    }

    let mut last_error: Option<String> = None;
    // Set when a strategy was acknowledged by the device ("Success" or a clean
    // silent exit) even if the active-HOME resolver never confirmed the switch
    // — that combination means "accepted, press Home" rather than "failed".
    let mut device_accepted = false;

    // 2. Role API.
    progress.step("Assigning the Home role to it");
    let role_out = adb
        .shell(
            serial,
            &format!("cmd role add-role-holder android.app.role.HOME {package}"),
        )
        .await;
    match role_out {
        Ok(out) if !out.stdout.contains("Unknown command") => {
            if verify_active(&*adb, serial, package, &mut diagnostics)
                .await
                .confirmed
            {
                focus_home(&*adb, serial, progress).await;
                return Ok(SetLauncherResult {
                    ok: true,
                    strategy: Some("role_api".into()),
                    current_launcher: Some(package.to_string()),
                    last_error: None,
                    stock_takeover_available: false,
                    diagnostics,
                });
            }
            let msg = if out.stdout.trim().is_empty() {
                out.stderr.trim().to_string()
            } else {
                out.stdout.trim().to_string()
            };
            if is_success_ack(&msg) || msg.is_empty() {
                device_accepted = true;
            } else {
                last_error = Some(msg);
            }
        }
        Ok(_) => { /* Unknown command — fall through. */ }
        Err(e) => last_error = Some(e.to_string()),
    }

    // 3. Register the target as the HOME activity. Same candidate list and
    // both command spellings as the stock fast path — one implementation.
    progress.step("Registering it as the Home app");
    let candidates = home_activity_candidates(&*adb, serial, package).await;
    let setters = try_home_setters(&*adb, serial, &candidates).await;
    diagnostics.extend(setters.attempts.iter().cloned());
    if let Some(error) = setters.last_error {
        last_error = Some(error);
    }
    if setters.accepted {
        device_accepted = true;
        if verify_active(&*adb, serial, package, &mut diagnostics)
            .await
            .confirmed
        {
            focus_home(&*adb, serial, progress).await;
            return Ok(SetLauncherResult {
                ok: true,
                strategy: Some("set_home_activity".into()),
                current_launcher: Some(package.to_string()),
                last_error: None,
                stock_takeover_available: false,
                diagnostics,
            });
        }
        // Accepted but the resolver didn't confirm: the preference is now set
        // to a real component of `package`, so the HOME-intent kick below is
        // what finishes it.
    }

    // 4. HOME-intent kick — system will resolve to the only remaining HOME app
    // if everything else got disabled. Verified the same way as the earlier
    // steps (poll + role check) rather than a single quick read, so a device
    // that's still settling through a transient holder (Setup Wraith, #122)
    // gets the same chance to land before this is called a failure.
    progress.step("Switching Home over to it");
    let _ = adb
        .shell(
            serial,
            "am start -W -a android.intent.action.MAIN -c android.intent.category.HOME",
        )
        .await;
    let kick_verification = verify_active(&*adb, serial, package, &mut diagnostics).await;
    if kick_verification.confirmed {
        return Ok(SetLauncherResult {
            ok: true,
            strategy: Some("home_intent_kick".into()),
            current_launcher: Some(package.to_string()),
            last_error: None,
            stock_takeover_available: false,
            diagnostics,
        });
    }
    let now_active = kick_verification.last_active;

    // 5. Last resort: if the launcher still holding HOME is *stock*, disable it
    // (the same takeover the stock fast path uses). This catches the case where
    // HOME wasn't stock at the start but resolved back to it after the polite
    // strategies. Gated, never touches other launchers, attempts to restore on failure.
    if let Some(active) = now_active.clone() {
        let roles = takeover_roles(state, serial, package, &active, &mut known_roles).await;
        if let Some(result) = stock_takeover(
            &*adb,
            serial,
            package,
            &active,
            allow_stock_disable,
            &roles,
            progress,
            &mut diagnostics,
        )
        .await
        {
            return Ok(result);
        }
    }

    // The device acknowledged the change but the resolver never confirmed it.
    // That's "accepted, not yet visible" — common on builds that only apply
    // the preference on the next physical Home press. Say so instead of
    // surfacing the raw "Success" ack as a failure reason. When the resolver
    // is stuck on a transient holder (Setup Wraith, #122) that's worth
    // calling out explicitly — it isn't a stuck state, just Android mid
    // hand-off.
    if device_accepted {
        let holder = now_active.as_deref();
        let settling_note = if holder.is_some_and(|h| launchers().is_transient_home_holder(h)) {
            " That's a transient hand-off screen, not a stuck state — it's normal to see it \
             briefly while Android settles on the new default."
        } else {
            ""
        };
        last_error = Some(format!(
            "The device accepted the launcher change but still reports {} as the active Home app.{settling_note} \
             Press Home on the TV, then Refresh — some devices only switch on the next Home press.",
            holder.unwrap_or("the previous launcher")
        ));
    }

    Ok(SetLauncherResult {
        ok: false,
        strategy: None,
        current_launcher: now_active,
        last_error,
        stock_takeover_available: false,
        diagnostics,
    })
}

enum PairedHomeTarget<'a> {
    Confirmed(&'a str),
    BlockedByHelper { target: &'a str, helper: &'a str },
}

/// With `stocks` disabled, also disable
/// the transient HOME holders the catalog pairs with those stock launchers
/// (Setup Wraith on Google TV, #122): with stock gone they take the Home button
/// back. Some TVs resolve only the helper until it is off and the target is
/// selected again (#239).
///
/// Every guard of the stock takeover applies: the do-not-disable gate, the
/// last-Home-handler check, and a second verification that `target` still holds
/// Home. On failure this attempts to re-enable the helpers it touched, then
/// the caller attempts to restore stock.
#[allow(clippy::too_many_arguments)]
async fn disable_paired_holders(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    home: PairedHomeTarget<'_>,
    stocks: &[String],
    inventory: Option<&[String]>,
    roles: &ActiveRoles,
    skipped_helpers: &std::collections::HashSet<String>,
    progress: &Progress,
    diagnostics: &mut Vec<String>,
) -> Result<Vec<HeldHelper>, String> {
    let (target, blocking_helper) = match home {
        PairedHomeTarget::Confirmed(target) => (target, None),
        PairedHomeTarget::BlockedByHelper { target, helper } => (target, Some(helper)),
    };
    if stocks
        .iter()
        .all(|s| launchers().disable_with_for(s).is_empty())
    {
        return Ok(Vec::new());
    }
    let refreshed;
    let enabled = if blocking_helper.is_some() {
        // The target may have disappeared while the first resolver poll was
        // settling. Recheck that it can take Home before removing the helper.
        refreshed = read_enabled_home_handlers(adb, serial).await;
        refreshed.as_deref()
    } else {
        inventory
    };
    let Some(enabled) = enabled else {
        diagnostics.push("query-activities HOME (setup helper) -> unavailable".to_string());
        return Err("Couldn't read this TV's Home apps to check the setup helper".to_string());
    };
    let holders: Vec<String> = paired_transient_holders(launchers(), stocks, enabled)
        .into_iter()
        .filter(|h| !skipped_helpers.contains(h.as_str()))
        .collect();
    if let Some(helper) = blocking_helper {
        if !holders.iter().any(|holder| holder == helper) {
            return Err(format!(
                "Couldn't confirm {helper} in the Home app list before trying the switch"
            ));
        }
    }
    let mut disabled: Vec<String> = Vec::new();
    let mut held: Vec<HeldHelper> = Vec::new();
    let mut failure = None;
    for holder in holders {
        if let Some(helper) = protected_helper(&holder, roles) {
            diagnostics.push(format!("{holder} skipped: {}", helper.reason));
            held.push(helper);
            continue;
        }
        let remaining: Vec<String> = enabled
            .iter()
            .filter(|h| !stocks.contains(h))
            .cloned()
            .collect();
        if is_last_enabled_home_handler(&holder, &remaining, launchers())
            || !remaining.iter().any(|h| h == target)
        {
            diagnostics.push(format!("{holder} skipped: it would leave no Home app"));
            held.push(HeldHelper {
                package: holder,
                reason: "Disabling it would leave no Home app.".to_string(),
                protected: false,
            });
            continue;
        }
        progress.step("Disabling Google TV's setup helper");
        let result = adb
            .shell(serial, &format!("pm disable-user --user 0 {holder}"))
            .await;
        // An errored disable may still have landed; restore it too.
        disabled.push(holder.clone());
        match command_failure(&result) {
            Some(f) => {
                diagnostics.push(format!("pm disable-user {holder} -> {f}"));
                failure = Some(format!(
                    "Setup-helper disable command failed for {holder}: {f}"
                ));
                break;
            }
            None => diagnostics.push(format!("pm disable-user {holder} -> ok")),
        }
    }
    if let Some(helper) = blocking_helper {
        if !disabled.iter().any(|holder| holder == helper) && failure.is_none() {
            failure = Some(format!("Couldn't disable the setup helper {helper} safely"));
        }
    } else if disabled.is_empty() {
        return Ok(held);
    }
    if failure.is_none() {
        if blocking_helper.is_some() {
            progress.step("Selecting the new launcher again");
            let command =
                format!("cmd role add-role-holder --user 0 android.app.role.HOME {target}");
            let selected = adb.shell(serial, &command).await;
            let status = command_failure(&selected).unwrap_or_else(|| "accepted".to_string());
            diagnostics.push(format!("{command} -> {status}"));
        }
        let _ = adb
            .shell(
                serial,
                "am start -W -a android.intent.action.MAIN -c android.intent.category.HOME",
            )
            .await;
        if poll_home(adb, serial, target, blocking_helper.is_none(), diagnostics)
            .await
            .confirmed
        {
            return Ok(held);
        }
        failure = Some(format!(
            "Home moved away from {target} after the setup helper was disabled"
        ));
    }
    let mut unrestored: Vec<String> = Vec::new();
    for holder in &disabled {
        let restore = adb.shell(serial, &format!("pm enable {holder}")).await;
        diagnostics.push(match command_failure(&restore) {
            Some(f) => {
                unrestored.push(holder.clone());
                format!("pm enable {holder} (restore) -> {f}")
            }
            None => format!("pm enable {holder} (restore) -> ok"),
        });
    }
    let mut reason = failure.unwrap_or_default();
    if !unrestored.is_empty() {
        reason.push_str(&format!(
            ". Setup Wraith may still be disabled ({}). Use Re-enable Setup Wraith or Emergency recovery",
            unrestored.join(", ")
        ));
    }
    Err(reason)
}

/// A paired setup helper [`disable_paired_holders`] left on, and why.
pub(crate) struct HeldHelper {
    pub package: String,
    /// A display-ready sentence.
    pub reason: String,
    /// Held by the protected list or a role it holds, rather than to keep a
    /// Home app.
    pub protected: bool,
}

/// A paired helper that must stay on whatever holds Home: on the
/// do-not-disable list, or the keyboard or WebView the TV reports in use.
fn protected_helper(holder: &str, roles: &ActiveRoles) -> Option<HeldHelper> {
    let reason = if matches!(
        crate::engine::classify_safety(holder),
        crate::engine::Safety::NeverDisable { .. }
    ) {
        "It's on the do-not-disable list."
    } else {
        active_role_reason(holder, roles)?
    };
    Some(HeldHelper {
        package: holder.to_string(),
        reason: reason.to_string(),
        protected: true,
    })
}

/// The follow-up note for a helper left on because no other launcher holds
/// Home. A protected helper also names why it stays on, and Disable Setup
/// Wraith isn't offered while it would be refused.
pub(crate) fn left_on_note(protected: &[HeldHelper]) -> String {
    if protected.is_empty() {
        return "Google TV's setup helper (Setup Wraith) is still enabled and can take the Home \
                button. Set another launcher as Home, then use Disable Setup Wraith in Launcher."
            .to_string();
    }
    let helpers = protected
        .iter()
        .map(|h| {
            format!(
                "Google TV's setup helper (Setup Wraith, {}) is still enabled and can take the \
                 Home button. It stays on because no other launcher holds Home, and because it \
                 can't be disabled: {}",
                h.package, h.reason
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("{helpers} Set another launcher as Home.")
}

/// The follow-up note for helpers left on: with stock off, each can take the
/// Home button back (#157).
pub(crate) fn held_helpers_note(held: &[HeldHelper]) -> String {
    held.iter()
        .map(|h| {
            format!(
                "Google TV's setup helper (Setup Wraith, {}) was left on, so it can still take \
                 the Home button. {}",
                h.package, h.reason
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What happened to a stock launcher's paired setup helper after that stock
/// launcher was disabled outside the takeover (App List, Optimize, the
/// Launcher tab's Disable). Setup Wraith left on with stock off grabs the Home
/// button back (#157), so the helper follows stock whenever another launcher
/// already holds Home.
pub(crate) enum PairedHelperOutcome {
    /// No paired helper, or none enabled: nothing to do.
    Untouched,
    /// The helper was turned off too and Home stayed on `target`.
    Disabled { target: String },
    /// Home is on another launcher, but a helper stayed on: protected, the
    /// keyboard or WebView in use, or the last Home app. It can take the Home
    /// button back.
    Held { held: Vec<HeldHelper> },
    /// Turning the helper off failed, so stock was turned back on.
    RolledBack { reason: String },
    /// No other launcher holds Home yet, so the helper was left on; the
    /// Launcher tab warns about it and offers the fix. `protected` lists
    /// helpers that would stay on even then, with why.
    LeftOn { protected: Vec<HeldHelper> },
}

pub(crate) async fn settle_paired_helpers_after_stock_disable(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    stock: &str,
    inventory: Option<&[String]>,
    roles: &ActiveRoles,
    diagnostics: &mut Vec<String>,
) -> PairedHelperOutcome {
    let empty = std::collections::HashSet::new();
    settle_paired_helpers_after_stock_disable_excluding(
        adb,
        serial,
        stock,
        inventory,
        roles,
        &empty,
        diagnostics,
    )
    .await
}

pub(crate) async fn settle_paired_helpers_after_stock_disable_excluding(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    stock: &str,
    inventory: Option<&[String]>,
    roles: &ActiveRoles,
    skipped_helpers: &std::collections::HashSet<String>,
    diagnostics: &mut Vec<String>,
) -> PairedHelperOutcome {
    let catalog = launchers();
    let stocks = vec![stock.to_string()];
    let paired: Vec<String> = match inventory {
        Some(enabled) => paired_transient_holders(catalog, &stocks, enabled),
        None => catalog.disable_with_for(stock).to_vec(),
    }
    .into_iter()
    .filter(|h| !skipped_helpers.contains(h.as_str()))
    .collect();
    if paired.is_empty() {
        return PairedHelperOutcome::Untouched;
    }
    let target = read_current_home(adb, serial)
        .await
        .ok()
        .and_then(|r| r.package)
        .filter(|p| p != stock && !catalog.is_stock(p) && !catalog.is_transient_home_holder(p));
    let Some(target) = target else {
        diagnostics.push("setup helper left on: no other launcher holds Home".to_string());
        let protected = paired
            .iter()
            .filter_map(|holder| protected_helper(holder, roles))
            .collect();
        return PairedHelperOutcome::LeftOn { protected };
    };
    match disable_paired_holders(
        adb,
        serial,
        PairedHomeTarget::Confirmed(&target),
        &stocks,
        inventory,
        roles,
        skipped_helpers,
        &Progress::Silent,
        diagnostics,
    )
    .await
    {
        Ok(held) if held.is_empty() => PairedHelperOutcome::Disabled { target },
        Ok(held) => PairedHelperOutcome::Held { held },
        Err(reason) => {
            let restore = adb.shell(serial, &format!("pm enable {stock}")).await;
            let reason = match command_failure(&restore) {
                None => format!("{reason}. The stock launcher was re-enabled"),
                Some(f) => format!(
                    "{reason}. Re-enabling the stock launcher also failed ({f}); use Emergency recovery"
                ),
            };
            PairedHelperOutcome::RolledBack { reason }
        }
    }
}

/// Turn a stock launcher's paired setup helpers back on after stock itself
/// was re-enabled (#158). `Some(warning)` when one could not be re-enabled;
/// an unreadable state is reported, never assumed fine.
pub(crate) async fn reenable_paired_helpers(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    stock: &str,
    diagnostics: &mut Vec<String>,
) -> Option<String> {
    let mut failures = Vec::new();
    for holder in launchers().disable_with_for(stock) {
        let state = adb
            .shell(serial, &super::list_disabled_package(holder))
            .await;
        let disabled = match &state {
            Ok(out) if out.success() && !out.shell_reported_failure() => out
                .stdout
                .lines()
                .any(|l| l.trim() == format!("package:{holder}")),
            _ => {
                diagnostics.push(format!("pm list packages -d {holder} -> unreadable"));
                failures.push(format!("{holder} (state unreadable)"));
                continue;
            }
        };
        if !disabled {
            continue;
        }
        let result = adb.shell(serial, &format!("pm enable {holder}")).await;
        match command_failure(&result) {
            None => diagnostics.push(format!("pm enable {holder} (paired helper) -> ok")),
            Some(f) => {
                diagnostics.push(format!("pm enable {holder} (paired helper) -> {f}"));
                failures.push(format!("{holder}: {f}"));
            }
        }
    }
    (!failures.is_empty()).then(|| {
        format!(
            "Couldn't confirm Google TV's setup helper is re-enabled ({}). Use Re-enable Setup Wraith.",
            failures.join("; ")
        )
    })
}

/// `disable_setup_helper` — the Launcher tab's one-click fix for an enabled
/// transient HOME holder (Setup Wraith) that is live while stock is already
/// disabled. Same shape as the takeover's own step: the do-not-disable gate,
/// the last-Home-handler check, a verification that Home still resolves, and a
/// re-enable if it doesn't.
#[tauri::command]
pub async fn disable_setup_helper(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<crate::commands::apps::ActionResult, String> {
    state.require_pro(Feature::LauncherTakeover)?;
    let result = disable_setup_helper_impl(state.inner(), &serial, &package).await;
    match &result {
        Ok(r) => tracing::info!(%serial, %package, ok = r.ok, "disable setup helper finished"),
        Err(e) => {
            tracing::info!(%serial, %package, ok = false, error = %e, "disable setup helper finished")
        }
    }
    result
}

pub async fn disable_setup_helper_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<crate::commands::apps::ActionResult, String> {
    let refuse = |message: String| {
        Ok(crate::commands::apps::ActionResult {
            ok: false,
            message,
            partial: false,
        })
    };
    if !is_valid_package_name(package) || !launchers().is_transient_home_holder(package) {
        return refuse(format!("{package} is not a setup helper this app knows."));
    }
    if matches!(
        crate::engine::classify_safety(package),
        crate::engine::Safety::NeverDisable { .. }
    ) {
        return refuse(format!("{package} is on the do-not-disable list."));
    }
    let roles = super::apps::fresh_active_roles(state, serial).await;
    if let Some(reason) = active_role_reason(package, &roles) {
        return refuse(format!(
            "Refusing to disable {package}: {reason} Nothing was changed."
        ));
    }
    let adb = state.adb_snapshot().await;
    let enabled = match adb.shell(serial, HOME_HANDLER_QUERY).await {
        Ok(out) if out.success() && !out.shell_reported_failure() => {
            parse_home_handler_packages(&out.stdout)
        }
        _ => {
            return refuse(
                "Couldn't read this TV's Home apps, so disabling the setup helper can't be \
                 proven safe. Nothing was changed."
                    .to_string(),
            )
        }
    };
    if is_last_enabled_home_handler(package, &enabled, launchers()) {
        return refuse(format!(
            "Refusing to disable {package}: no real launcher is enabled, so it would leave the \
             TV without a Home app. Re-enable a launcher first."
        ));
    }
    let result = adb
        .shell(serial, &format!("pm disable-user --user 0 {package}"))
        .await;
    let failed = command_failure(&result);
    let _ = adb
        .shell(
            serial,
            "am start -W -a android.intent.action.MAIN -c android.intent.category.HOME",
        )
        .await;
    let home_ok = failed.is_none()
        && read_current_home(&*adb, serial)
            .await
            .ok()
            .and_then(|r| r.package)
            .is_some_and(|p| p != package);
    if home_ok {
        return Ok(crate::commands::apps::ActionResult {
            ok: true,
            message: "Setup Wraith is disabled.".to_string(),
            partial: false,
        });
    }
    let restore = adb.shell(serial, &format!("pm enable {package}")).await;
    if let Some(f) = command_failure(&restore) {
        return refuse(format!(
            "Couldn't confirm {package} is re-enabled ({f}). Setup Wraith may still be disabled. Use \
             Re-enable Setup Wraith or Emergency recovery."
        ));
    }
    refuse(match failed {
        Some(f) => format!("Couldn't disable {package}: {f}. It was left enabled."),
        None => format!(
            "Home didn't stay on a launcher after {package} was disabled, so it was re-enabled."
        ),
    })
}

/// The roles [`stock_takeover`] checks, read fresh only when `active` is a
/// stock launcher it might disable. `known` carries what earlier reads in the
/// same Set as Home found: a role a successful read named stays named until
/// another successful read shows it moved, so a failed re-read late in the
/// ladder never lifts a refusal the action already established.
async fn takeover_roles(
    state: &AppState,
    serial: &str,
    package: &str,
    active: &str,
    known: &mut ActiveRoles,
) -> ActiveRoles {
    if active != package && launchers().is_stock(active) {
        let read = super::apps::fresh_active_roles(state, serial).await;
        *known = read.read_after(known);
    }
    known.clone()
}

/// Disable the active *stock* launcher so HOME resolves to `package`. On builds
/// where an enabled stock launcher overrides set-home-activity / the role API
/// (they answer "Success" but HOME keeps resolving to stock — verified live on
/// Shield / Android 11), this is the only switch that sticks. It's v1's proven
/// Launcher-Wizard move: leave the *other* launchers alone, just take stock out
/// of the way. Gated on `allow_stock_disable`; without it, returns
/// `stock_takeover_available` so the UI can confirm. Never disables a
/// NEVER_DISABLE package, and attempts to restore stock if the switch doesn't verify.
/// Returns `None` when `active` isn't a disable-able stock launcher — the
/// caller then falls through to its normal failure path.
#[allow(clippy::too_many_arguments)]
async fn stock_takeover(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
    active: &str,
    allow_stock_disable: bool,
    roles: &ActiveRoles,
    progress: &Progress,
    diagnostics: &mut Vec<String>,
) -> Option<SetLauncherResult> {
    let active_is_stock = launchers().is_stock(active);
    let blocked = matches!(
        crate::engine::classify_safety(active),
        crate::engine::Safety::NeverDisable { .. }
    );
    if active == package || !active_is_stock || blocked {
        return None;
    }
    // Like a protected stock: the caller's other strategies still run.
    if let Some(reason) = active_role_reason(active, roles) {
        diagnostics.push(format!("{active} not disabled: {reason}"));
        return None;
    }
    if !allow_stock_disable {
        return Some(SetLauncherResult {
            ok: false,
            strategy: None,
            current_launcher: Some(active.to_string()),
            last_error: Some(format!(
                "Switching to {package} means disabling the stock launcher ({active}) — on this \
                 device that's the only way to hand Home over. Your other launchers aren't changed, \
                 and the stock launcher can be re-enabled from this list at any time."
            )),
            stock_takeover_available: true,
            diagnostics: std::mem::take(diagnostics),
        });
    }
    let inventory = if launchers().disable_with_for(active).is_empty() {
        Some(Vec::new())
    } else {
        match adb.shell(serial, HOME_HANDLER_QUERY).await {
            // A device with a stock launcher always has Home handlers, so an
            // empty list is an unreadable answer, not an inventory.
            Ok(out) if out.success() && !out.shell_reported_failure() => {
                Some(parse_home_handler_packages(&out.stdout)).filter(|h| !h.is_empty())
            }
            _ => None,
        }
    };
    progress.step(&format!(
        "Disabling the stock launcher ({active}) to hand Home over"
    ));
    let disable_result = adb
        .shell(serial, &format!("pm disable-user --user 0 {active}"))
        .await;
    diagnostics.push(match command_failure(&disable_result) {
        Some(ref failure) => format!("pm disable-user {active} -> {failure}"),
        None => format!("pm disable-user {active} -> ok"),
    });
    let primary_failure = if let Some(failure) = command_failure(&disable_result) {
        format!("Stock-disable command failed for {active}: {failure}")
    } else {
        let _ = adb
            .shell(
                serial,
                "am start -W -a android.intent.action.MAIN -c android.intent.category.HOME",
            )
            .await;
        progress.step("Checking whether Home switched over");
        let verification = verify_active(adb, serial, package, diagnostics).await;
        let stocks = [active.to_string()];
        let mut paired_failure = None;
        if let Some(home) = verification.paired_target(package, &stocks) {
            let empty = std::collections::HashSet::new();
            match disable_paired_holders(
                adb,
                serial,
                home,
                &stocks,
                inventory.as_deref(),
                roles,
                &empty,
                progress,
                diagnostics,
            )
            .await
            {
                Ok(held) => {
                    return Some(SetLauncherResult {
                        ok: true,
                        strategy: Some("disable_stock_takeover".into()),
                        current_launcher: Some(package.to_string()),
                        last_error: (!held.is_empty()).then(|| held_helpers_note(&held)),
                        stock_takeover_available: false,
                        diagnostics: std::mem::take(diagnostics),
                    });
                }
                Err(reason) => paired_failure = Some(reason),
            }
        }
        // Stock only gets re-enabled below when it *positively* still holds
        // HOME at the end of the window, or when the resolver never answered
        // at all — an unavailable resolver proves nothing, so it is treated
        // like "still stock", not like a real replacement. Only a holder we
        // actually observed and that isn't stock itself — the target (a race
        // with the last poll), a transient holder still settling, or some
        // third app — means disabling stock is not what's keeping the switch
        // from landing, so restoring it would only undo real progress
        // (GitHub #122: on the onn 4K Pro that reports a working switch as a
        // failure and rolls stock back).
        if let Some(reason) = paired_failure {
            reason
        } else if let Some(holder) = verification
            .last_active
            .as_deref()
            .filter(|holder| *holder != active)
        {
            let settling = launchers().is_transient_home_holder(holder);
            let holder_note = if settling {
                format!(" (it currently shows {holder}, a transient hand-off screen)")
            } else {
                format!(" (it currently shows {holder})")
            };
            return Some(SetLauncherResult {
                ok: false,
                strategy: None,
                current_launcher: verification.last_active.clone(),
                last_error: Some(format!(
                    "{active} was disabled, but Android hasn't confirmed {package} as the Home \
                     app yet{holder_note}. The stock launcher was left disabled rather than \
                     re-enabled, since it no longer holds Home. Press Home on the TV, then Refresh."
                )),
                stock_takeover_available: false,
                diagnostics: std::mem::take(diagnostics),
            });
        } else {
            format!(
                "Takeover verification failed: Android did not report {package} as the Home app after the stock-disable command completed for {active}"
            )
        }
    };

    // A transport or shell error cannot prove that the disable had no effect.
    // Once issued, every non-verified takeover attempts to restore this same stock package.
    progress.step("Re-enabling the stock launcher");
    let restore_result = adb.shell(serial, &format!("pm enable {active}")).await;
    diagnostics.push(match command_failure(&restore_result) {
        Some(ref failure) => format!("pm enable {active} (restore) -> {failure}"),
        None => format!("pm enable {active} (restore) -> ok"),
    });
    let restoration = match command_failure(&restore_result) {
        Some(failure) => format!("Stock-restore command failed for {active}: {failure}"),
        None => format!(
            "Restore command completed for {active}; enabled state was not independently verified"
        ),
    };
    let current = active_launcher(adb, serial).await;
    let observation = match current.as_deref() {
        Some(observed) => format!("Android reports {observed} as the Home app"),
        None => "Android's Home resolver was unavailable after the restore attempt".to_string(),
    };

    Some(SetLauncherResult {
        ok: false,
        strategy: None,
        current_launcher: current,
        last_error: Some(format!(
            "{}{primary_failure}. {restoration}. {observation}.",
            if protected_package_rejection(&disable_result, active)
                || protected_package_rejection(&restore_result, active)
            {
                protected_package_guidance(active)
            } else {
                String::new()
            }
        )),
        stock_takeover_available: false,
        diagnostics: std::mem::take(diagnostics),
    })
}

fn protected_package_rejection(
    result: &crate::adb::AdbResult<crate::adb::AdbOutput>,
    package: &str,
) -> bool {
    if command_failure(result).is_none() {
        return false;
    }
    let detail = match result {
        Ok(output) => output.combined(),
        Err(error) => error.to_string(),
    };
    let lower = detail.to_ascii_lowercase();
    if !lower.contains("securityexception") && !lower.contains("security exception:") {
        return false;
    }
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i:cannot (?:disable|enable) a protected package):[ \t]*([A-Za-z][A-Za-z0-9_.]*)",
        )
        .unwrap()
    });
    RE.captures_iter(&detail)
        .any(|capture| capture[1].trim_end_matches('.') == package)
}

fn protected_package_guidance(package: &str) -> String {
    format!(
        "This firmware explicitly rejected changing protected package {package}. \
         Stock-launcher takeover through this action is restricted on this build. \
         Do not repeat the takeover to bypass that restriction. For support, share the \
         Optimizer version, OS/build and redacted diagnostics; no further disable attempt is needed. \
         A restore error alone does not prove the disable succeeded. \
         The precautionary restore result and Home readback are separate observations. "
    )
}

fn command_failure(result: &crate::adb::AdbResult<crate::adb::AdbOutput>) -> Option<String> {
    match result {
        Err(error) => Some(format!("ADB call failed: {error}")),
        Ok(output) if !output.success() => {
            let detail = command_output_detail(output);
            // `{:?}` on an Option renders as `Some(13)` / `None`, and this
            // string goes straight into the launcher error banner and a
            // confirm() body, so it must read as a bare number.
            let code = match output.exit_code {
                Some(code) => format!("exit code {code}"),
                None => "no exit code".to_string(),
            };
            Some(format!("the command failed ({code}){detail}"))
        }
        Ok(output) if output.shell_reported_failure() => Some(format!(
            "device reported failure: {}",
            command_output_detail(output).trim_start_matches(": ")
        )),
        Ok(_) => None,
    }
}

fn command_output_detail(output: &crate::adb::AdbOutput) -> String {
    let detail = output.combined().trim().to_string();
    if detail.is_empty() {
        String::new()
    } else {
        format!(": {detail}")
    }
}

/// `cmd package set-home-activity` / `pm set-home-activity` acknowledge with a
/// bare "Success" line on many builds (and stay silent on others). That's an
/// acceptance, not a diagnostic — surfacing it as an error would read
/// "Failed: Success".
fn is_success_ack(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("success")
}

/// Foreground the now-default launcher so the TV actually shows it the moment
/// we report success — otherwise the screen sits on whatever was up (or the
/// screensaver) until the user presses Home. HOME resolves to the default we
/// just set, so this brings the new launcher forward. Fire-and-forget; the
/// takeover and HOME-intent-kick paths already do this inline.
async fn focus_home(adb: &dyn crate::adb::AdbDriver, serial: &str, progress: &Progress) {
    progress.step("Opening the new launcher");
    let _ = adb
        .shell(
            serial,
            "am start -a android.intent.action.MAIN -c android.intent.category.HOME",
        )
        .await;
}

/// Backoff schedule for [`verify_active`], summing to ~5s — long enough for
/// Android to settle after a role/set-home-activity change on real hardware
/// (GitHub #122: the onn 4K Pro can take longer than ~1.6s to finish
/// switching). Tiny under `cfg(test)` so the polling loop doesn't make the
/// test suite slow.
#[cfg(not(test))]
fn verify_poll_delays() -> &'static [u64] {
    &[200, 300, 500, 800, 1200, 2000]
}
#[cfg(test)]
fn verify_poll_delays() -> &'static [u64] {
    &[1, 1, 1, 1, 1, 1]
}

/// What a `verify_active` poll established.
struct VerifyOutcome {
    /// `true` once the resolver or the HOME role named `package`.
    confirmed: bool,
    /// Whatever the last poll observed HOME resolving to, when not
    /// confirmed — so a caller deciding whether to roll back a takeover
    /// doesn't have to re-query (and risk a different, racier answer than
    /// what was actually logged).
    last_active: Option<String>,
}

impl VerifyOutcome {
    fn paired_target<'a>(
        &'a self,
        target: &'a str,
        stocks: &[String],
    ) -> Option<PairedHomeTarget<'a>> {
        if self.confirmed {
            return Some(PairedHomeTarget::Confirmed(target));
        }
        let helper = self.last_active.as_deref()?;
        stocks
            .iter()
            .any(|stock| {
                launchers()
                    .disable_with_for(stock)
                    .iter()
                    .any(|paired| paired == helper)
            })
            .then_some(PairedHomeTarget::BlockedByHelper { target, helper })
    }
}

/// Poll the active-HOME resolver — and the HOME role's holder list — until
/// one names `package`, with backoff. Propagation after set-home-activity /
/// role changes isn't instant on every build — a single immediate check
/// reports false "failed" results even when the device has accepted the
/// change.
///
/// A device may hand HOME through a transient holder while it settles on the
/// real default (Google TV's Setup Wraith, GitHub #122) — seeing one here is
/// "not decided yet", so the loop just keeps polling through it rather than
/// treating it as a mismatch. Every check made is appended to `diagnostics`.
async fn verify_active(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
    diagnostics: &mut Vec<String>,
) -> VerifyOutcome {
    poll_home(adb, serial, package, true, diagnostics).await
}

async fn poll_home(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
    accept_role: bool,
    diagnostics: &mut Vec<String>,
) -> VerifyOutcome {
    let mut last_active = None;
    for delay_ms in verify_poll_delays() {
        tokio::time::sleep(std::time::Duration::from_millis(*delay_ms)).await;
        if accept_role && role_names_target(adb, serial, package, diagnostics).await {
            return VerifyOutcome {
                confirmed: true,
                last_active: Some(package.to_string()),
            };
        }
        let active = active_launcher(adb, serial).await;
        diagnostics.push(match active.as_deref() {
            Some(a) if a == package => format!("resolve-activity HOME -> {a}"),
            Some(a) if launchers().is_transient_home_holder(a) => {
                format!("resolve-activity HOME -> {a} (transient, still settling)")
            }
            Some(a) => format!("resolve-activity HOME -> {a}"),
            None => "resolve-activity HOME -> unavailable".to_string(),
        });
        if active.as_deref() == Some(package) {
            return VerifyOutcome {
                confirmed: true,
                last_active: active,
            };
        }
        last_active = active;
    }
    VerifyOutcome {
        confirmed: false,
        last_active,
    }
}

/// True when `cmd role get-role-holders android.app.role.HOME` names
/// `package` as a current holder. Some builds update the role's holder list
/// before the HOME resolver catches up, so this is an earlier, independent
/// success signal alongside `resolve-activity` — never a replacement for it,
/// since older builds don't support the role command at all.
async fn role_names_target(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
    diagnostics: &mut Vec<String>,
) -> bool {
    let out = adb.shell(serial, HOME_ROLE_HOLDERS).await;
    match out {
        Ok(o) if o.success() && !o.shell_reported_failure() => {
            let holders = o.stdout.trim();
            let matched = holders
                .lines()
                .flat_map(|l| l.split(','))
                .map(str::trim)
                .any(|h| h == package);
            diagnostics.push(format!(
                "cmd role get-role-holders HOME -> {}",
                if holders.is_empty() {
                    "(none)"
                } else {
                    holders
                }
            ));
            matched
        }
        Ok(o) => {
            diagnostics.push(format!(
                "cmd role get-role-holders HOME -> {}",
                command_output_detail(&o).trim_start_matches(": ")
            ));
            false
        }
        Err(_) => false,
    }
}

/// The package `resolve-activity` names for HOME now, or `None` when the
/// device couldn't say. Only the switch and verify logic reads the resolver
/// alone, because an enabled stock launcher that overrides the role shows up
/// there; anything reporting the current launcher uses `read_current_home`.
async fn active_launcher(adb: &dyn crate::adb::AdbDriver, serial: &str) -> Option<String> {
    let out = adb.shell(serial, RESOLVE_HOME).await.ok()?;
    if !out.success() || out.shell_reported_failure() {
        return None;
    }
    out.stdout
        .lines()
        .map(str::trim)
        .find(|l| l.contains('/'))
        .and_then(|c| c.split_once('/'))
        .map(|(p, _)| p.to_string())
}

/// Components to try registering as the HOME activity, best first.
///
/// The discovered component is authoritative when we can get one, but
/// `discover_home_activity` depends on `cmd package query-activities`, which
/// does not exist before Android 9. On older builds it returns nothing, so the
/// conventional entry-point names are the only thing left to try — without
/// them, such a device never gets a set-home-activity call at all.
async fn home_activity_candidates(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(activity) = discover_home_activity(adb, serial, package).await {
        candidates.push(activity);
    }
    for guess in [
        ".MainActivity",
        ".Main",
        ".LauncherActivity",
        ".HomeActivity",
    ] {
        candidates.push(format!("{package}/{guess}"));
    }
    candidates
}

/// What a run of the set-home-activity ladder observed.
#[derive(Default)]
struct HomeSetterOutcome {
    /// The device acknowledged one of the commands ("Success" or a clean
    /// silent exit). That is acceptance, not proof that HOME moved.
    accepted: bool,
    /// Real error text from the last command that reported one.
    last_error: Option<String>,
    /// Each command issued and what it reported, for the diagnostic report.
    attempts: Vec<String>,
}

/// Try `set-home-activity` over `candidates`, both the `cmd package` and the
/// older `pm` spelling, stopping at the first acknowledgement.
///
/// Both spellings matter: `cmd package` is the modern one, `pm` is what older
/// builds answer to, and which of the two works is exactly the kind of thing
/// that differs between the devices in bug reports.
async fn try_home_setters(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    candidates: &[String],
) -> HomeSetterOutcome {
    let mut outcome = HomeSetterOutcome::default();
    for comp in candidates {
        for cmd in [
            format!("cmd package set-home-activity --user 0 {comp}"),
            format!("pm set-home-activity --user 0 {comp}"),
        ] {
            let Ok(out) = adb.shell(serial, &cmd).await else {
                outcome.attempts.push(format!("{cmd} -> transport error"));
                continue;
            };
            // set-home-activity prints a bare "Success" on many builds and
            // nothing on others — both are acceptance, NOT diagnostics. Only
            // real error text goes into last_error; recording the ack would
            // read "Failed: Success".
            let msg = if out.stderr.trim().is_empty() {
                out.stdout.trim()
            } else {
                out.stderr.trim()
            };
            if is_success_ack(msg) || msg.is_empty() {
                outcome.accepted = true;
                outcome.attempts.push(format!("{cmd} -> accepted"));
                // Accepted: the preference now points at a real component of
                // this package. Running the remaining guesses could only
                // overwrite it with a worse one.
                return outcome;
            }
            outcome.attempts.push(format!("{cmd} -> {msg}"));
            outcome.last_error = Some(msg.to_string());
        }
    }
    outcome
}

/// Find a HOME activity for `package` via `cmd package query-activities`.
/// Returns a `pkg/activity` component string ready for set-home-activity.
async fn discover_home_activity(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    package: &str,
) -> Option<String> {
    let out = adb
        .shell(
            serial,
            "cmd package query-activities --components -a android.intent.action.MAIN -c android.intent.category.HOME",
        )
        .await
        .ok()?;
    let needle = format!("{package}/");
    out.stdout
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with(&needle))
        .map(str::to_string)
}

/// Parse `cmd package query-activities` output for `packageName=<pkg>` rows.
/// Each Activity block exposes one packageName line. Strict regex (real
/// package names start with a letter and only contain `[a-zA-Z0-9_.]`)
/// avoids matching anything that happens to contain the string.
///
/// Activity blocks whose `ActivityInfo` `name=` ends in `FallbackHome` (the
/// placeholder Android or vendor firmware shows when no real launcher is
/// enabled) are skipped so they never masquerade as a usable launcher.
///
/// Public so desktop's diagnostics bundle (`commands::diagnostics` in the
/// `atv-optimizer` crate) reuses this parser instead of assuming
/// `HOME_HANDLER_QUERY`'s `name=` field is a flattened `pkg/activity`
/// component — it isn't; `name=` is the bare class and `packageName=` is the
/// separate field this parses.
pub fn parse_home_handler_packages(stdout: &str) -> Vec<String> {
    static PKG_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^\s*packageName=([a-zA-Z][a-zA-Z0-9_.]+)\s*$").unwrap()
    });
    static NAME_RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^\s*name=([^\s]+)\s*$").unwrap());

    let mut out = Vec::new();
    let mut in_application_info = false;
    let mut skip_fallback_activity = false;

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Activity #") || trimmed == "ActivityInfo:" {
            in_application_info = false;
            skip_fallback_activity = false;
            continue;
        }
        if trimmed == "ApplicationInfo:" {
            in_application_info = true;
            continue;
        }
        if !in_application_info {
            if let Some(cap) = NAME_RE.captures(line) {
                let name = &cap[1];
                if name == "FallbackHome"
                    || name.ends_with(".FallbackHome")
                    || name.ends_with("/FallbackHome")
                {
                    skip_fallback_activity = true;
                }
                continue;
            }
        }
        if skip_fallback_activity {
            continue;
        }
        if let Some(cap) = PKG_RE.captures(line) {
            out.push(cap[1].to_string());
        }
    }
    out
}

/// `channel_provider_disabled` — fast check used by the Launcher tab to warn
/// users that disabling `com.android.providers.tv` will break Watch Next rows.
#[tauri::command]
pub async fn channel_provider_disabled(
    state: State<'_, AppState>,
    serial: String,
) -> Result<bool, String> {
    let adb = state.adb_snapshot().await;
    let out = adb
        .shell(
            &serial,
            &super::list_disabled_package("com.android.providers.tv"),
        )
        .await
        .map_err(|e| format!("pm list packages -d: {e}"))?;
    Ok(out
        .stdout
        .lines()
        .any(|l| l.trim() == "package:com.android.providers.tv"))
}

// ---------------------------------------------------------------------------
// Fire OS launcher support: APK verification + accessibility-service switch
// ---------------------------------------------------------------------------

/// Hard cap on the size of a launcher APK before we stage or inspect it.
/// Shared by core verification, desktop staging, and mobile picker caps.
pub const MAX_LAUNCHER_APK_BYTES: u64 = 512 * 1024 * 1024;
/// Cap on reading a ZIP Central Directory into memory.
const MAX_CENTRAL_DIRECTORY_BYTES: u64 = 16 * 1024 * 1024;

/// Verify a user-picked or pulled APK file against `expected_package` and the
/// pinned `allowed_signers` SHA-256 certificate digests using bounded reads
/// and 1 MiB streaming chunks.
///
/// Cryptographic signature verification runs BEFORE reading, inflating, or
/// parsing `AndroidManifest.xml`, so unverified/crafted manifests are never
/// decompressed or parsed.
pub fn verify_launcher_apk_file(
    path: &std::path::Path,
    expected_package: &str,
    allowed_signers: &[String],
) -> Result<crate::engine::apk_verify::VerifiedApk, crate::engine::apk_verify::ApkVerifyError> {
    use std::io::{Read, Seek, SeekFrom};

    use crate::engine::apk_abis::EOCD_SEARCH_BYTES;
    use crate::engine::apk_verify::{
        extract_zip_entry_payload, find_eocd_offset, find_zip_entry, parse_manifest_package_id,
        parse_signing_block_footer, parse_signing_block_signers, patch_eocd_for_v2_digest,
        verify_signers, ApkVerifyError, ChunkedDigestBuilder, VerifiedApk, MAX_MANIFEST_BYTES,
        V2_CHUNK_BYTES,
    };

    let mut file = std::fs::File::open(path)
        .map_err(|e| ApkVerifyError::InvalidApk(format!("couldn't open file: {e}")))?;
    let file_len = file
        .metadata()
        .map_err(|e| ApkVerifyError::InvalidApk(format!("couldn't read file metadata: {e}")))?
        .len();
    if file_len < 22 {
        return Err(ApkVerifyError::InvalidApk(
            "file is too small to be an APK".into(),
        ));
    }
    if file_len > MAX_LAUNCHER_APK_BYTES {
        return Err(ApkVerifyError::InvalidApk(
            "file is larger than the 512 MiB launcher APK limit".into(),
        ));
    }

    let tail_len = file_len.min(EOCD_SEARCH_BYTES + 20) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))
        .map_err(|e| ApkVerifyError::InvalidApk(format!("seek failed: {e}")))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| ApkVerifyError::InvalidApk(format!("read failed: {e}")))?;

    let (cd_offset, cd_size, eocd_offset) = find_eocd_offset(&tail, file_len)
        .ok_or_else(|| ApkVerifyError::InvalidApk("missing ZIP end-of-central-directory".into()))?;
    if cd_offset < 24 {
        return Err(ApkVerifyError::MissingSignature);
    }

    let mut footer = [0u8; 24];
    file.seek(SeekFrom::Start(cd_offset - 24))
        .map_err(|e| ApkVerifyError::InvalidApk(format!("seek signing footer: {e}")))?;
    file.read_exact(&mut footer)
        .map_err(|e| ApkVerifyError::InvalidApk(format!("read signing footer: {e}")))?;
    let layout = parse_signing_block_footer(&footer, cd_offset, cd_size, eocd_offset)?;

    let sb_len = usize::try_from(layout.signing_block_size)
        .map_err(|_| ApkVerifyError::InvalidApk("signing block too large".into()))?;
    let mut signing_block = vec![0u8; sb_len];
    file.seek(SeekFrom::Start(layout.signing_block_offset))
        .map_err(|e| ApkVerifyError::InvalidApk(format!("seek signing block: {e}")))?;
    file.read_exact(&mut signing_block)
        .map_err(|e| ApkVerifyError::InvalidApk(format!("read signing block: {e}")))?;
    let signers = parse_signing_block_signers(&signing_block)?;

    // 1. Stream the three v2/v3 signed sections in 1 MiB chunks and verify
    //    every present scheme's signatures against `allowed_signers` FIRST.
    let mut hasher = ChunkedDigestBuilder::new();
    let mut chunk_buf = vec![0u8; V2_CHUNK_BYTES];
    let mut feed_range = |start: u64, end: u64| -> Result<(), ApkVerifyError> {
        file.seek(SeekFrom::Start(start))
            .map_err(|e| ApkVerifyError::InvalidApk(format!("seek section: {e}")))?;
        let mut remaining = end
            .checked_sub(start)
            .ok_or_else(|| ApkVerifyError::InvalidApk("invalid APK section range".into()))?;
        while remaining > 0 {
            let take = (remaining as usize).min(V2_CHUNK_BYTES);
            file.read_exact(&mut chunk_buf[..take])
                .map_err(|e| ApkVerifyError::InvalidApk(format!("read section: {e}")))?;
            hasher.feed_chunk(&chunk_buf[..take]);
            remaining -= take as u64;
        }
        Ok(())
    };
    feed_range(0, layout.signing_block_offset)?;
    feed_range(cd_offset, eocd_offset)?;

    let eocd_rel = (eocd_offset - tail_start) as usize;
    let eocd_patched = patch_eocd_for_v2_digest(&tail[eocd_rel..], layout.signing_block_offset)?;
    hasher.feed_section(&eocd_patched);
    let content_digests = hasher.finalize();

    let signer_sha256 = verify_signers(
        &signers,
        &content_digests,
        expected_package,
        allowed_signers,
    )?;

    // 2. Only once the APK's cryptographic signature is verified, read the
    //    signed Central Directory and verify AndroidManifest.xml's package id.
    if cd_size > MAX_CENTRAL_DIRECTORY_BYTES {
        return Err(ApkVerifyError::InvalidApk(
            "ZIP central directory is unexpectedly large".into(),
        ));
    }
    let mut cd_bytes = vec![0u8; cd_size as usize];
    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|e| ApkVerifyError::InvalidApk(format!("seek central directory: {e}")))?;
    file.read_exact(&mut cd_bytes)
        .map_err(|e| ApkVerifyError::InvalidApk(format!("read central directory: {e}")))?;

    let entry = find_zip_entry(&cd_bytes, "AndroidManifest.xml")
        .ok_or(ApkVerifyError::ManifestUnreadable)?;
    if entry.local_header_offset >= layout.signing_block_offset {
        return Err(ApkVerifyError::InvalidApk(
            "AndroidManifest.xml lies outside signed ZIP contents".into(),
        ));
    }

    // Read the 30-byte local header to learn its exact name + extra lengths,
    // then read the bounded header+payload slice inside Section 1.
    let mut local_fixed = [0u8; 30];
    file.seek(SeekFrom::Start(entry.local_header_offset))
        .map_err(|e| ApkVerifyError::InvalidApk(format!("seek manifest header: {e}")))?;
    file.read_exact(&mut local_fixed)
        .map_err(|e| ApkVerifyError::InvalidApk(format!("read manifest header: {e}")))?;
    let local_name_len = u16::from_le_bytes([local_fixed[26], local_fixed[27]]) as u64;
    let local_extra_len = u16::from_le_bytes([local_fixed[28], local_fixed[29]]) as u64;
    let slice_len = 30u64
        .checked_add(local_name_len)
        .and_then(|v| v.checked_add(local_extra_len))
        .and_then(|v| v.checked_add(entry.compressed_size))
        .ok_or_else(|| ApkVerifyError::InvalidApk("manifest entry overflow".into()))?;
    match entry.local_header_offset.checked_add(slice_len) {
        Some(end) if end <= layout.signing_block_offset => {}
        _ => {
            return Err(ApkVerifyError::InvalidApk(
                "AndroidManifest.xml runs past signed ZIP contents".into(),
            ));
        }
    }
    if slice_len > (MAX_MANIFEST_BYTES as u64) + 65_536 {
        return Err(ApkVerifyError::ManifestUnreadable);
    }
    let mut local_slice = vec![0u8; slice_len as usize];
    file.seek(SeekFrom::Start(entry.local_header_offset))
        .map_err(|e| ApkVerifyError::InvalidApk(format!("seek manifest payload: {e}")))?;
    file.read_exact(&mut local_slice)
        .map_err(|e| ApkVerifyError::InvalidApk(format!("read manifest payload: {e}")))?;

    let manifest_bytes = extract_zip_entry_payload(&local_slice, &entry, "AndroidManifest.xml")?;
    let actual_package =
        parse_manifest_package_id(&manifest_bytes).ok_or(ApkVerifyError::ManifestUnreadable)?;
    if actual_package != expected_package {
        return Err(ApkVerifyError::PackageMismatch {
            expected: expected_package.to_string(),
            actual: actual_package,
        });
    }

    Ok(VerifiedApk {
        package: actual_package,
        signer_sha256,
    })
}

/// Verify a picked APK file against a catalog launcher's pinned `fire_os`
/// metadata in `launchers.json`.
pub fn verify_catalog_launcher_apk(
    path: &std::path::Path,
    package: &str,
) -> Result<crate::engine::apk_verify::VerifiedApk, String> {
    if !is_valid_package_name(package) {
        return Err(format!("Invalid launcher package name: {package}"));
    }
    let Some(fire_os) = launchers().fire_os_config(package) else {
        return Err(format!(
            "{package} does not have a pinned Fire OS APK configuration. Nothing was installed."
        ));
    };
    verify_launcher_apk_file(path, package, &fire_os.apk_signer_sha256).map_err(|e| e.to_string())
}

/// Per-TV async lock serializing Fire OS accessibility mutations so concurrent
/// Enable/Turn-off requests against the same TV (including across dual
/// transports such as USB + Wi-Fi when the hardware ID is verified) cannot
/// interleave.
fn fire_os_mutation_lock(lock_key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    Arc::clone(
        guard
            .entry(lock_key.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
    )
}

fn fire_os_lock_key(serial: &str, hardware_id: Option<&str>) -> String {
    if let Some(hw) = hardware_id.and_then(crate::commands::devices::verified_hardware_id) {
        format!("hw:{hw}")
    } else {
        format!("serial:{serial}")
    }
}

/// Pull the already-installed `base.apk` for `package` from the TV into a
/// private staging file and verify its package id and v2/v3/v3.1 signing
/// certificate against `allowed_signers` before granting accessibility access.
async fn verify_installed_launcher_apk(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    data_dir: &std::path::Path,
    package: &str,
    launcher_name: &str,
    allowed_signers: &[String],
    diagnostics: &mut Vec<String>,
) -> Result<(), String> {
    use crate::engine::install_outcome::{parse_pm_paths, pm_path_failed};

    let path_out = adb
        .shell(serial, &format!("pm path {package}"))
        .await
        .map_err(|e| {
            format!(
                "Couldn't check the installed copy of {launcher_name} ({e}). Nothing was changed."
            )
        })?;
    if pm_path_failed(path_out.exit_code, &path_out.stdout, &path_out.stderr) {
        diagnostics.push(format!(
            "pm path {package} -> {}",
            path_out.combined().trim()
        ));
        return Err(format!(
            "Couldn't locate the installed APK for {launcher_name}. Nothing was changed."
        ));
    }
    let remotes = parse_pm_paths(&path_out.stdout).map_err(|e| {
        diagnostics.push(format!("pm path parse -> {e}"));
        format!("Couldn't verify the installed copy of {launcher_name}: {e}. Nothing was changed.")
    })?;
    let Some(remote_apk) = remotes
        .iter()
        .find(|p| p.ends_with("/base.apk"))
        .or_else(|| remotes.first())
    else {
        return Err(format!(
            "Couldn't find an installed APK path for {launcher_name}. Nothing was changed."
        ));
    };

    let staging_dir = data_dir.join("sideload-staging");
    let staged = tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(&staging_dir)?;
        tempfile::Builder::new()
            .prefix("installed-verify-")
            .suffix(".apk")
            .tempfile_in(&staging_dir)
    })
    .await
    .map_err(|e| format!("Couldn't prepare APK verification staging: {e}. Nothing was changed."))?
    .map_err(|e| format!("Couldn't prepare APK verification staging: {e}. Nothing was changed."))?;

    if let Err(e) = adb
        .pull_limited(serial, remote_apk, staged.path(), MAX_LAUNCHER_APK_BYTES)
        .await
    {
        diagnostics.push(format!("pull_limited {remote_apk} -> {e}"));
        return Err(format!(
            "Couldn't read the installed APK for {launcher_name} to verify its signature ({e}). Nothing was changed."
        ));
    }

    let verify_path = staged.path().to_path_buf();
    let verify_pkg = package.to_string();
    let pins = allowed_signers.to_vec();
    let verified = tokio::task::spawn_blocking(move || {
        verify_launcher_apk_file(&verify_path, &verify_pkg, &pins)
    })
    .await
    .map_err(|e| format!("APK verification task failed: {e}. Nothing was changed."))?;
    // Delete staged copy immediately after verification.
    drop(staged);

    match verified {
        Ok(v) => {
            diagnostics.push(format!(
                "verified installed {package} APK signer {}",
                &v.signer_sha256[..12]
            ));
            Ok(())
        }
        Err(err) => {
            diagnostics.push(format!("installed APK verification failed: {err}"));
            Err(format!(
                "The copy of {launcher_name} installed on this TV didn't pass signature \
                 verification ({err}) Uninstall it and install the official APK with Install APK \
                 before turning on its accessibility service."
            ))
        }
    }
}

const READ_ACCESSIBILITY_SERVICES: &str = "settings get secure enabled_accessibility_services";
const FIRE_OS_ENABLE_PREFLIGHT: [&str; 7] = [
    super::LIST_PACKAGES,
    super::LIST_DISABLED_PACKAGES,
    HARDWARE_ID_READ,
    READ_ACCESSIBILITY_SERVICES,
    READ_ACCESSIBILITY_ENABLED,
    "getprop ro.product.manufacturer",
    "getprop ro.product.model",
];
const READ_ACCESSIBILITY_ENABLED: &str = "settings get secure accessibility_enabled";

/// Snapshot of Fire OS detection and accessibility-service launcher state on a
/// connected device.
#[derive(Debug, Clone, Serialize)]
pub struct FireOsLauncherStatus {
    /// Pure Fire OS detection verdict: `"fire_os"`, `"not_fire_os"`, or `"unknown"`.
    pub fire_os: FireOsEvidence,
    /// Catalog launcher currently active via its accessibility service, if any.
    /// Requires the package to be installed and enabled, its component
    /// registered, and `accessibility_enabled == Some(true)`.
    pub active_launcher: Option<String>,
    /// Catalog launchers whose Fire OS accessibility component is present in
    /// `enabled_accessibility_services`, regardless of `accessibility_enabled`
    /// or whether the package is currently installed/enabled. Keeps free Turn
    /// off reachable for registered-but-inactive or residual registrations.
    pub registered_launchers: Vec<String>,
    /// Catalog launchers for which ATV Optimizer recorded turning
    /// `accessibility_enabled` on for this verified TV, whose component is
    /// already removed while `accessibility_enabled` is still on (for example,
    /// after a partial rollback or when a system feature held it on). Keeps a
    /// free Finish undo action reachable.
    pub restore_pending_launchers: Vec<String>,
    /// Current `settings secure accessibility_enabled` (`None` when unreadable
    /// or not queried on non-Fire OS devices).
    pub accessibility_enabled: Option<bool>,
    /// Current `settings secure enabled_accessibility_services` entries.
    pub enabled_services: Vec<String>,
    /// True when both accessibility settings were read and parsed cleanly.
    pub settings_readable: bool,
    /// True when `enabled_accessibility_services` was read and parsed cleanly.
    pub services_readable: bool,
    /// True when `accessibility_enabled` was read and parsed cleanly.
    pub enabled_readable: bool,
}

/// Result of enabling or turning off a Fire OS launcher's accessibility
/// service.
#[derive(Debug, Clone, Serialize)]
pub struct FireOsLauncherActionResult {
    pub ok: bool,
    pub message: String,
    pub active_launcher: Option<String>,
    pub accessibility_enabled: Option<bool>,
    pub enabled_services: Vec<String>,
    pub diagnostics: Vec<String>,
}

/// `fire_os_launcher_status` — report whether the connected device is Fire OS
/// (pure evidence from props + installed packages; unreadable stays `unknown`)
/// and, when it is Fire OS, which catalog launcher's accessibility service is
/// active, registered, or awaiting undo completion.
#[tauri::command]
pub async fn fire_os_launcher_status(
    state: State<'_, AppState>,
    serial: String,
) -> Result<FireOsLauncherStatus, String> {
    fire_os_launcher_status_impl(state.inner(), &serial).await
}

pub async fn fire_os_launcher_status_impl(
    state: &AppState,
    serial: &str,
) -> Result<FireOsLauncherStatus, String> {
    fire_os_launcher_status_with_catalog(state, serial, launchers()).await
}

async fn fire_os_launcher_status_with_catalog(
    state: &AppState,
    serial: &str,
    catalog: &LauncherCatalog,
) -> Result<FireOsLauncherStatus, String> {
    let adb = state.adb_snapshot().await;
    let probe = [
        "getprop ro.product.manufacturer",
        "getprop ro.product.model",
        super::LIST_PACKAGES,
        super::LIST_DISABLED_PACKAGES,
        HARDWARE_ID_READ,
    ];
    let out = crate::adb::shell_checked_batch(&*adb, serial, &probe)
        .await
        .map_err(|e| format!("fire_os_launcher_status probe: {e}"))?;
    let sections = crate::adb::parse_checked_batch(&out.stdout, 5, &[])?;

    let props = DeviceProperties {
        manufacturer: sections[0].trim().to_string(),
        model: sections[1].trim().to_string(),
        ..Default::default()
    };
    let props_opt = (!props.manufacturer.is_empty() || !props.model.is_empty()).then_some(&props);
    let installed_pkgs = crate::adb::parse_installed_packages_output(&sections[2]);
    // A failed or empty package read is not proof of absence: an Android
    // device never has zero installed packages.
    let packages_read =
        crate::adb::parse_checked_batch(&out.stdout, 5, &[2]).is_ok() && !installed_pkgs.is_empty();
    let installed_opt = packages_read.then_some(installed_pkgs.as_slice());
    let verdict = fire_os_evidence(props_opt, installed_opt);

    if verdict != FireOsEvidence::FireOs {
        return Ok(FireOsLauncherStatus {
            fire_os: verdict,
            active_launcher: None,
            registered_launchers: Vec::new(),
            restore_pending_launchers: Vec::new(),
            accessibility_enabled: None,
            enabled_services: Vec::new(),
            settings_readable: false,
            services_readable: false,
            enabled_readable: false,
        });
    }

    let disabled_read = crate::adb::parse_checked_batch(&out.stdout, 5, &[3]).is_ok();
    let disabled_pkgs = if disabled_read {
        crate::adb::parse_disabled_packages_output(&sections[3])
    } else {
        Vec::new()
    };
    let hardware_id = non_empty_trimmed(&sections[4]);
    let device = home_tracking::TrackedDevice {
        serial,
        hardware_id: hardware_id.as_deref(),
    };

    let settings_cmd = [READ_ACCESSIBILITY_SERVICES, READ_ACCESSIBILITY_ENABLED];
    let settings_out = match crate::adb::shell_checked_batch(&*adb, serial, &settings_cmd).await {
        Ok(o) => o,
        Err(_) => {
            return Ok(FireOsLauncherStatus {
                fire_os: verdict,
                active_launcher: None,
                registered_launchers: Vec::new(),
                restore_pending_launchers: Vec::new(),
                accessibility_enabled: None,
                enabled_services: Vec::new(),
                settings_readable: false,
                services_readable: false,
                enabled_readable: false,
            });
        }
    };
    let Ok(settings_sections) = crate::adb::parse_checked_batch(&settings_out.stdout, 2, &[])
    else {
        return Ok(FireOsLauncherStatus {
            fire_os: verdict,
            active_launcher: None,
            registered_launchers: Vec::new(),
            restore_pending_launchers: Vec::new(),
            accessibility_enabled: None,
            enabled_services: Vec::new(),
            settings_readable: false,
            services_readable: false,
            enabled_readable: false,
        });
    };

    let services_ok = crate::adb::parse_checked_batch(&settings_out.stdout, 2, &[0]).is_ok();
    let enabled_ok = crate::adb::parse_checked_batch(&settings_out.stdout, 2, &[1]).is_ok();
    let parsed_services = services_ok
        .then(|| parse_accessibility_services(&settings_sections[0]))
        .flatten();
    let parsed_enabled = enabled_ok
        .then(|| parse_accessibility_enabled(&settings_sections[1]))
        .flatten();

    let services_readable = parsed_services.is_some();
    let enabled_readable = parsed_enabled.is_some();
    let settings_readable = services_readable && enabled_readable && packages_read && disabled_read;
    let enabled_services = parsed_services.unwrap_or_default();
    let accessibility_enabled = parsed_enabled;

    let registered_launchers = if services_readable {
        registered_fire_os_launchers(catalog, &enabled_services)
    } else {
        Vec::new()
    };
    let active_launcher = if settings_readable && packages_read && disabled_read {
        active_fire_os_launcher(
            catalog,
            &installed_pkgs,
            &disabled_pkgs,
            &enabled_services,
            accessibility_enabled,
        )
    } else {
        None
    };

    let restore_pending_launchers = if accessibility_enabled == Some(true) && services_readable {
        match home_tracking::recorded_fire_os_accessibility_launchers(
            &state.data_dir,
            device,
            catalog,
        )
        .await
        {
            Ok(recorded) => recorded
                .into_iter()
                .filter(|pkg| !registered_launchers.iter().any(|r| r == pkg))
                .collect(),
            Err(e) => {
                tracing::warn!(error = %e, "could not read fire-os accessibility tracking for status");
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    Ok(FireOsLauncherStatus {
        fire_os: verdict,
        active_launcher,
        registered_launchers,
        restore_pending_launchers,
        accessibility_enabled,
        enabled_services,
        settings_readable,
        services_readable,
        enabled_readable,
    })
}

/// Write `enabled_accessibility_services`, deleting the key (with empty-put
/// fallback) when `services` is empty.
async fn write_accessibility_services(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    services: &[String],
    prefix: &str,
    diagnostics: &mut Vec<String>,
) -> Result<(), String> {
    if services.is_empty() {
        let del = adb
            .shell(
                serial,
                "settings delete secure enabled_accessibility_services",
            )
            .await;
        if let Some(failure) = command_failure(&del) {
            diagnostics.push(format!(
                "{prefix}settings delete secure enabled_accessibility_services -> {failure}; trying empty put"
            ));
            let put_empty = adb
                .shell(
                    serial,
                    "settings put secure enabled_accessibility_services ''",
                )
                .await;
            if let Some(put_failure) = command_failure(&put_empty) {
                diagnostics.push(format!(
                    "{prefix}settings put secure enabled_accessibility_services '' -> {put_failure}"
                ));
                return Err(put_failure);
            }
            diagnostics.push(format!(
                "{prefix}settings put secure enabled_accessibility_services '' -> ok"
            ));
        } else {
            diagnostics.push(format!(
                "{prefix}settings delete secure enabled_accessibility_services -> ok"
            ));
        }
        Ok(())
    } else {
        let formatted = format_accessibility_services(services);
        let put_cmd = format!("settings put secure enabled_accessibility_services '{formatted}'");
        let put = adb.shell(serial, &put_cmd).await;
        if let Some(failure) = command_failure(&put) {
            diagnostics.push(format!(
                "{prefix}settings put secure enabled_accessibility_services -> {failure}"
            ));
            return Err(failure);
        }
        diagnostics.push(format!(
            "{prefix}settings put secure enabled_accessibility_services -> ok"
        ));
        Ok(())
    }
}

/// Read all system accessibility feature keys + shortcut target in one batch,
/// evaluating each section's exit status individually so one failed key does
/// not discard another key's positive reading.
async fn read_system_accessibility_use(
    adb: &dyn crate::adb::AdbDriver,
    serial: &str,
    diagnostics: &mut Vec<String>,
) -> SystemAccessibilityUse {
    let mut feature_reads: Vec<String> = SYSTEM_ACCESSIBILITY_FEATURES
        .iter()
        .map(|(key, _)| format!("settings get secure {key}"))
        .collect();
    feature_reads.push(format!(
        "settings get secure {ACCESSIBILITY_SHORTCUT_TARGET_KEY}"
    ));
    let feature_cmds: Vec<&str> = feature_reads.iter().map(String::as_str).collect();
    let total = feature_cmds.len();
    let out = match crate::adb::shell_checked_batch(adb, serial, &feature_cmds).await {
        Ok(o) => o,
        Err(err) => {
            diagnostics.push(format!("system accessibility features read failed: {err}"));
            return system_accessibility_use(&[], None);
        }
    };
    let sections = match crate::adb::parse_checked_batch(&out.stdout, total, &[]) {
        Ok(s) => s,
        Err(err) => {
            diagnostics.push(format!("system accessibility features parse failed: {err}"));
            return system_accessibility_use(&[], None);
        }
    };
    let mut per_key: Vec<Option<String>> = Vec::with_capacity(total);
    for (idx, val) in sections.into_iter().enumerate() {
        if crate::adb::parse_checked_batch(&out.stdout, total, &[idx]).is_ok() {
            per_key.push(Some(val));
        } else {
            per_key.push(None);
        }
    }
    diagnostics.push(format!("system accessibility features -> {per_key:?}"));
    let feature_vals: Vec<Option<&str>> = per_key[..SYSTEM_ACCESSIBILITY_FEATURES.len()]
        .iter()
        .map(|v| v.as_deref())
        .collect();
    let shortcut_target = per_key
        .get(SYSTEM_ACCESSIBILITY_FEATURES.len())
        .and_then(|v| v.as_deref());
    system_accessibility_use(&feature_vals, shortcut_target)
}

/// `enable_fire_os_launcher` — enable a catalog custom launcher's pinned
/// accessibility service on Fire OS without disabling, hiding, or replacing
/// Amazon's stock launcher. Pro-gated on mobile (`Feature::LauncherTakeover`).
#[tauri::command]
pub async fn enable_fire_os_launcher(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<FireOsLauncherActionResult, String> {
    let result = enable_fire_os_launcher_impl(state.inner(), &serial, &package).await;
    match &result {
        Ok(r) => tracing::info!(
            %serial,
            %package,
            ok = r.ok,
            active = ?r.active_launcher,
            "enable Fire OS launcher finished"
        ),
        Err(e) => tracing::info!(
            %serial,
            %package,
            ok = false,
            error = %e,
            "enable Fire OS launcher finished"
        ),
    }
    result
}

pub async fn enable_fire_os_launcher_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<FireOsLauncherActionResult, String> {
    enable_fire_os_launcher_with_catalog(state, serial, package, launchers()).await
}

async fn enable_fire_os_launcher_with_catalog(
    state: &AppState,
    serial: &str,
    package: &str,
    catalog: &LauncherCatalog,
) -> Result<FireOsLauncherActionResult, String> {
    state.require_pro(Feature::LauncherTakeover)?;

    let mut diagnostics = Vec::new();
    let fail = |message: String,
                active_launcher: Option<String>,
                accessibility_enabled: Option<bool>,
                enabled_services: Vec<String>,
                diagnostics: Vec<String>| {
        Ok(FireOsLauncherActionResult {
            ok: false,
            message,
            active_launcher,
            accessibility_enabled,
            enabled_services,
            diagnostics,
        })
    };

    if !is_valid_package_name(package) {
        return fail(
            format!("Invalid package name: {package}. Nothing was changed."),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    let Some(entry) = catalog.custom.iter().find(|e| e.package == package) else {
        return fail(
            format!("{package} is not a supported Fire OS launcher. Nothing was changed."),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    };
    let Some(fire_os) = entry.fire_os.as_ref() else {
        return fail(
            format!(
                "{} doesn't have a Fire OS accessibility configuration. Nothing was changed.",
                entry.name
            ),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    };
    let component = fire_os.accessibility_service.as_str();
    if !is_valid_component_name(component) || !component.starts_with(&format!("{package}/")) {
        return fail(
            format!(
                "Invalid Fire OS accessibility component configured for {}. Nothing was changed.",
                entry.name
            ),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }

    let adb = state.adb_snapshot().await;
    // Step 1 (read-only, unlocked): confirm Fire OS, check package presence,
    // read hardware ID for per-TV lock keying, and verify the installed APK's
    // signing certificate BEFORE reading accessibility settings or mutating.
    let probe_cmd = [
        super::LIST_PACKAGES,
        HARDWARE_ID_READ,
        "getprop ro.product.manufacturer",
        "getprop ro.product.model",
    ];
    let probe_out = crate::adb::shell_checked_batch(&*adb, serial, &probe_cmd)
        .await
        .map_err(|e| format!("Fire OS launcher preflight: {e}"))?;
    let probe_sections = match crate::adb::parse_checked_batch(&probe_out.stdout, 4, &[0]) {
        Ok(s) => s,
        Err(err) => {
            diagnostics.push(format!("preflight failed: {err}"));
            return fail(
                "Couldn't read the TV's packages or device info, so nothing was changed."
                    .to_string(),
                None,
                None,
                Vec::new(),
                diagnostics,
            );
        }
    };
    let probed_installed = crate::adb::parse_installed_packages_output(&probe_sections[0]);
    let props = DeviceProperties {
        manufacturer: probe_sections[2].trim().to_string(),
        model: probe_sections[3].trim().to_string(),
        ..Default::default()
    };
    let props_opt = (!props.manufacturer.is_empty() || !props.model.is_empty()).then_some(&props);
    let installed_opt = (!probed_installed.is_empty()).then_some(probed_installed.as_slice());
    let evidence = fire_os_evidence(props_opt, installed_opt);
    if evidence != FireOsEvidence::FireOs {
        diagnostics.push(format!("fire_os evidence -> {evidence:?}"));
        return fail(
            "This TV didn't report Fire OS, so nothing was changed.".to_string(),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    if !probed_installed.iter().any(|p| p == package) {
        return fail(
            format!(
                "{} isn't installed on this TV yet. Sideload the official APK first.",
                entry.name
            ),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    let probed_hw_id = non_empty_trimmed(&probe_sections[1]);

    // Verify the copy already installed on the TV against the pinned signing
    // certificate before acquiring the mutation lock or reading live settings.
    if let Err(reason) = verify_installed_launcher_apk(
        &*adb,
        serial,
        &state.data_dir,
        package,
        &entry.name,
        &fire_os.apk_signer_sha256,
        &mut diagnostics,
    )
    .await
    {
        return fail(reason, None, None, Vec::new(), diagnostics);
    }

    // Step 2: acquire the per-TV mutation lock (keyed by verified hardware ID
    // when available) and read fresh package + accessibility settings right
    // before ownership recording and mutation so intervening services added
    // during the APK transfer are never clobbered.
    let lock_key = fire_os_lock_key(serial, probed_hw_id.as_deref());
    let _tv_lock = fire_os_mutation_lock(&lock_key);
    let _mutation_guard = _tv_lock.lock().await;

    let out = crate::adb::shell_checked_batch(&*adb, serial, &FIRE_OS_ENABLE_PREFLIGHT)
        .await
        .map_err(|e| format!("Fire OS launcher preflight: {e}"))?;
    let sections = match crate::adb::parse_checked_batch(
        &out.stdout,
        FIRE_OS_ENABLE_PREFLIGHT.len(),
        &[0, 1, 3, 4],
    ) {
        Ok(s) => s,
        Err(err) => {
            diagnostics.push(format!("preflight failed: {err}"));
            return fail(
                "Couldn't read the TV's packages or accessibility settings, so nothing was changed."
                    .to_string(),
                None,
                None,
                Vec::new(),
                diagnostics,
            );
        }
    };

    let installed_pkgs = crate::adb::parse_installed_packages_output(&sections[0]);
    let locked_props = DeviceProperties {
        manufacturer: sections[5].trim().to_string(),
        model: sections[6].trim().to_string(),
        ..Default::default()
    };
    let locked_props_opt = (!locked_props.manufacturer.is_empty()
        || !locked_props.model.is_empty())
    .then_some(&locked_props);
    let locked_installed_opt = (!installed_pkgs.is_empty()).then_some(installed_pkgs.as_slice());
    let locked_evidence = fire_os_evidence(locked_props_opt, locked_installed_opt);
    if locked_evidence != FireOsEvidence::FireOs {
        diagnostics.push(format!("locked fire_os evidence -> {locked_evidence:?}"));
        return fail(
            "This TV no longer reported Fire OS before the change could run, so nothing was changed."
                .to_string(),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    if !installed_pkgs.iter().any(|p| p == package) {
        return fail(
            format!(
                "{} isn't installed on this TV yet. Sideload the official APK first.",
                entry.name
            ),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    let disabled_pkgs = crate::adb::parse_disabled_packages_output(&sections[1]);
    let hardware_id = non_empty_trimmed(&sections[2]);
    let locked_lock_key = fire_os_lock_key(serial, hardware_id.as_deref());
    if locked_lock_key != lock_key {
        diagnostics.push(format!(
            "hardware identity changed between verification ({lock_key}) and locked preflight ({locked_lock_key})"
        ));
        return fail(
            "This TV's hardware identity changed before the change could run, so nothing was changed. Try again."
                .to_string(),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    let device = home_tracking::TrackedDevice {
        serial,
        hardware_id: hardware_id.as_deref(),
    };

    let Some(existing_services) = parse_accessibility_services(&sections[3]) else {
        diagnostics.push(format!(
            "unreadable enabled_accessibility_services: {:?}",
            sections[3].trim()
        ));
        return fail(
            "Couldn't parse the TV's current accessibility services, so nothing was changed."
                .to_string(),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    };
    let Some(was_enabled) = parse_accessibility_enabled(&sections[4]) else {
        diagnostics.push(format!(
            "unreadable accessibility_enabled: {:?}",
            sections[4].trim()
        ));
        return fail(
            "Couldn't parse the TV's accessibility_enabled setting, so nothing was changed."
                .to_string(),
            None,
            None,
            existing_services,
            diagnostics,
        );
    };

    // Record before mutating any device state, so a failure after writing (a
    // lost reply, an unreadable read-back) never leaves accessibility on with
    // no undo ownership record. If the tracking file is corrupt/unwritable,
    // fail closed BEFORE changing the TV.
    let mut recorded_ownership = false;
    if !was_enabled {
        match home_tracking::record_fire_os_accessibility_turned_on(
            &state.data_dir,
            device,
            component,
        )
        .await
        {
            Ok(recorded) => recorded_ownership = recorded,
            Err(err) => {
                diagnostics.push(format!("tracking record failed: {err}"));
                return fail(
                    format!(
                        "Couldn't save the accessibility undo record ({err}), so nothing was changed."
                    ),
                    active_fire_os_launcher(
                        catalog,
                        &installed_pkgs,
                        &disabled_pkgs,
                        &existing_services,
                        Some(was_enabled),
                    ),
                    Some(was_enabled),
                    existing_services,
                    diagnostics,
                );
            }
        }
    }

    let was_already_registered = existing_services
        .iter()
        .any(|s| components_match(s, component));

    // If the target launcher itself is disabled, re-enable it before turning
    // on its accessibility service. Amazon's stock launcher is never touched.
    let mut re_enabled_package = false;
    let mut current_disabled_pkgs = disabled_pkgs.clone();
    if current_disabled_pkgs.iter().any(|p| p == package) {
        let res = adb.shell(serial, &format!("pm enable {package}")).await;
        if let Some(failure) = command_failure(&res) {
            diagnostics.push(format!("pm enable {package} -> {failure}"));
            if recorded_ownership {
                let _ = home_tracking::clear_fire_os_accessibility_turned_on(
                    &state.data_dir,
                    device,
                    component,
                )
                .await;
            }
            return fail(
                format!("Couldn't enable {package} before turning on its service: {failure}"),
                None,
                Some(was_enabled),
                existing_services,
                diagnostics,
            );
        }
        diagnostics.push(format!("pm enable {package} -> ok"));
        re_enabled_package = true;
        current_disabled_pkgs.retain(|p| p != package);
    }

    let undo_writes = EnableUndo {
        state,
        adb: &*adb,
        serial,
        device,
        package,
        component,
        was_already_registered,
        was_enabled,
        recorded_ownership,
        re_enabled_package,
        installed_pkgs: &installed_pkgs,
        disabled_pkgs: &current_disabled_pkgs,
        catalog,
    };

    let next_services = add_accessibility_service(&existing_services, component);
    if let Err(failure) =
        write_accessibility_services(&*adb, serial, &next_services, "", &mut diagnostics).await
    {
        return undo_writes
            .fail(
                format!("Fire OS refused to update enabled_accessibility_services: {failure}"),
                diagnostics,
            )
            .await;
    }

    let put_enabled_res = adb
        .shell(serial, "settings put secure accessibility_enabled 1")
        .await;
    if let Some(failure) = command_failure(&put_enabled_res) {
        diagnostics.push(format!(
            "settings put secure accessibility_enabled 1 -> {failure}"
        ));
        return undo_writes
            .fail(
                format!("Fire OS refused to turn on accessibility_enabled: {failure}"),
                diagnostics,
            )
            .await;
    }
    diagnostics.push("settings put secure accessibility_enabled 1 -> ok".into());

    // Read BOTH settings back and report success only if the exact component
    // is present and accessibility_enabled is 1.
    let readback_cmd = [READ_ACCESSIBILITY_SERVICES, READ_ACCESSIBILITY_ENABLED];
    let readback_sections = match crate::adb::shell_checked_batch(&*adb, serial, &readback_cmd)
        .await
        .map_err(|e| e.to_string())
        .and_then(|o| crate::adb::parse_checked_batch(&o.stdout, 2, &[0, 1]))
    {
        Ok(s) => s,
        Err(err) => {
            diagnostics.push(format!("read-back failed: {err}"));
            return undo_writes
                .fail(
                    "Wrote the accessibility setting, but couldn't read it back to confirm."
                        .to_string(),
                    diagnostics,
                )
                .await;
        }
    };

    let read_services = parse_accessibility_services(&readback_sections[0]);
    let read_enabled = parse_accessibility_enabled(&readback_sections[1]);
    diagnostics.push(format!(
        "read-back enabled_accessibility_services -> {}",
        readback_sections[0].trim()
    ));
    diagnostics.push(format!(
        "read-back accessibility_enabled -> {}",
        readback_sections[1].trim()
    ));

    let services = read_services.clone().unwrap_or_default();
    let present = services.iter().any(|s| components_match(s, component));
    let active_now = active_fire_os_launcher(
        catalog,
        &installed_pkgs,
        &current_disabled_pkgs,
        &services,
        read_enabled,
    );

    if read_services.is_some() && present && read_enabled == Some(true) {
        Ok(FireOsLauncherActionResult {
            ok: true,
            message: format!(
                "{} accessibility service enabled. Amazon's launcher stays untouched; {} may \
                 open whenever Amazon's home screen appears.",
                entry.name, entry.name
            ),
            active_launcher: active_now,
            accessibility_enabled: read_enabled,
            enabled_services: services,
            diagnostics,
        })
    } else {
        let reason = if read_services.is_none() || read_enabled.is_none() {
            "Wrote the accessibility setting, but couldn't read it back to confirm.".to_string()
        } else if !present {
            format!(
                "Fire OS accepted the command, but read-back did not show {} in \
                 enabled_accessibility_services.",
                component
            )
        } else {
            "Fire OS accepted the command, but accessibility_enabled did not read back as 1."
                .to_string()
        };
        undo_writes.fail(reason, diagnostics).await
    }
}

/// Everything a failed enable needs to undo ONLY the changes it made without
/// clobbering intervening accessibility services.
struct EnableUndo<'a> {
    state: &'a AppState,
    adb: &'a dyn crate::adb::AdbDriver,
    serial: &'a str,
    device: home_tracking::TrackedDevice<'a>,
    package: &'a str,
    component: &'a str,
    was_already_registered: bool,
    was_enabled: bool,
    recorded_ownership: bool,
    re_enabled_package: bool,
    installed_pkgs: &'a [String],
    disabled_pkgs: &'a [String],
    catalog: &'a LauncherCatalog,
}

impl EnableUndo<'_> {
    /// Roll our writes back and report `message` as a failure. The record that
    /// we turned `accessibility_enabled` on is cleared only once the rollback
    /// confirms `accessibility_enabled == 0`, so an unconfirmed rollback leaves
    /// Finish undo able to turn it off.
    async fn fail(
        &self,
        message: String,
        mut diagnostics: Vec<String>,
    ) -> Result<FireOsLauncherActionResult, String> {
        let rollback = rollback_fire_os_accessibility(
            self.adb,
            self.serial,
            self.package,
            self.component,
            self.was_already_registered,
            self.was_enabled,
            self.re_enabled_package,
            &mut diagnostics,
        )
        .await;
        if rollback.accessibility_restored && self.recorded_ownership {
            if let Err(err) = home_tracking::clear_fire_os_accessibility_turned_on(
                &self.state.data_dir,
                self.device,
                self.component,
            )
            .await
            {
                diagnostics.push(format!("rollback clear tracking failed: {err}"));
            }
        }
        let disabled_after: Vec<String> = if rollback.package_re_disabled {
            let mut d = self.disabled_pkgs.to_vec();
            if !d.iter().any(|p| p == self.package) {
                d.push(self.package.to_string());
            }
            d
        } else {
            self.disabled_pkgs.to_vec()
        };
        Ok(FireOsLauncherActionResult {
            ok: false,
            message: format!("{message}{}", rollback.note()),
            active_launcher: active_fire_os_launcher(
                self.catalog,
                self.installed_pkgs,
                &disabled_after,
                &rollback.services,
                rollback.enabled,
            ),
            accessibility_enabled: rollback.enabled,
            enabled_services: rollback.services,
            diagnostics,
        })
    }
}

/// What a rollback of the enable writes read back.
struct FireOsRollback {
    confirmed: bool,
    accessibility_restored: bool,
    package_re_disabled: bool,
    services: Vec<String>,
    enabled: Option<bool>,
}

impl FireOsRollback {
    fn note(&self) -> &'static str {
        if self.confirmed {
            " The accessibility settings were put back as they were."
        } else {
            " Couldn't confirm the accessibility settings were put back; use Turn off or Finish undo."
        }
    }
}

/// Re-read current `enabled_accessibility_services` so any intervening service
/// added concurrently is preserved, remove ONLY `component` (unless it was
/// already registered before enable), and restore `accessibility_enabled` to
/// `0` only when it was off before, no other services remain, and no system
/// accessibility feature is on or unreadable.
#[allow(clippy::too_many_arguments)]
async fn rollback_fire_os_accessibility<'a>(
    adb: &'a dyn crate::adb::AdbDriver,
    serial: &'a str,
    package: &str,
    component: &str,
    was_already_registered: bool,
    was_enabled: bool,
    re_enabled_package: bool,
    diagnostics: &mut Vec<String>,
) -> FireOsRollback {
    let mut writes_ok = true;
    let mut no_foreign_services = false;

    let read_live_services = |adb: &'a dyn crate::adb::AdbDriver, serial: &'a str| async move {
        crate::adb::shell_checked_batch(adb, serial, &[READ_ACCESSIBILITY_SERVICES])
            .await
            .map_err(|e| e.to_string())
            .and_then(|o| crate::adb::parse_checked_batch(&o.stdout, 1, &[0]))
            .ok()
            .and_then(|s| parse_accessibility_services(&s[0]))
    };

    if !was_already_registered {
        match read_live_services(adb, serial).await {
            Some(current_services) => {
                let needs_removal = current_services
                    .iter()
                    .any(|s| components_match(s, component));
                if needs_removal {
                    let next = remove_accessibility_service(&current_services, component);
                    if write_accessibility_services(adb, serial, &next, "rollback: ", diagnostics)
                        .await
                        .is_err()
                    {
                        writes_ok = false;
                    } else {
                        match read_live_services(adb, serial).await {
                            Some(confirmed) => {
                                if confirmed.iter().any(|s| components_match(s, component)) {
                                    diagnostics.push(
                                        "rollback: component remained present after removal write"
                                            .into(),
                                    );
                                    writes_ok = false;
                                } else {
                                    no_foreign_services = confirmed.is_empty();
                                }
                            }
                            None => {
                                diagnostics.push(
                                    "rollback: couldn't confirm enabled_accessibility_services after removal"
                                        .into(),
                                );
                                writes_ok = false;
                            }
                        }
                    }
                } else {
                    no_foreign_services = current_services.is_empty();
                }
            }
            None => {
                diagnostics.push(
                    "rollback: couldn't re-read enabled_accessibility_services; refusing to overwrite"
                        .into(),
                );
                writes_ok = false;
            }
        }
    } else {
        // Component was already registered before we started (e.g. registered
        // but inactive with accessibility_enabled=0). Re-read actual services:
        // if no foreign services exist alongside it, restoring
        // accessibility_enabled=0 safely returns the TV to its exact prior state.
        match read_live_services(adb, serial).await {
            Some(current_services) => {
                no_foreign_services = current_services
                    .iter()
                    .all(|s| components_match(s, component));
            }
            None => {
                diagnostics.push(
                    "rollback: couldn't re-read enabled_accessibility_services; leaving global switch on"
                        .into(),
                );
                writes_ok = false;
            }
        }
    }

    if !was_enabled && no_foreign_services {
        let features = read_system_accessibility_use(adb, serial, diagnostics).await;
        if features == SystemAccessibilityUse::NoneOn {
            let off = adb
                .shell(serial, "settings put secure accessibility_enabled 0")
                .await;
            if let Some(failure) = command_failure(&off) {
                diagnostics.push(format!(
                    "rollback: settings put secure accessibility_enabled 0 -> {failure}"
                ));
                writes_ok = false;
            } else {
                diagnostics
                    .push("rollback: settings put secure accessibility_enabled 0 -> ok".into());
            }
        } else {
            diagnostics.push(format!(
                "rollback: left accessibility_enabled on because system features reported {features:?}"
            ));
            writes_ok = false;
        }
    }

    let mut package_re_disabled = false;
    if re_enabled_package {
        if crate::engine::safety::is_never_disable(package) {
            diagnostics.push(format!(
                "rollback: skipped pm disable-user for protected package {package}"
            ));
            writes_ok = false;
        } else {
            let dis = adb
                .shell(serial, &format!("pm disable-user --user 0 {package}"))
                .await;
            if let Some(failure) = command_failure(&dis) {
                diagnostics.push(format!(
                    "rollback: pm disable-user --user 0 {package} -> {failure}"
                ));
                writes_ok = false;
            } else {
                diagnostics.push(format!(
                    "rollback: pm disable-user --user 0 {package} -> ok"
                ));
                package_re_disabled = true;
            }
        }
    }

    let readback_cmd = [READ_ACCESSIBILITY_SERVICES, READ_ACCESSIBILITY_ENABLED];
    let sections = match crate::adb::shell_checked_batch(adb, serial, &readback_cmd)
        .await
        .map_err(|e| e.to_string())
        .and_then(|o| crate::adb::parse_checked_batch(&o.stdout, 2, &[0, 1]))
    {
        Ok(s) => s,
        Err(err) => {
            diagnostics.push(format!("rollback read-back failed: {err}"));
            return FireOsRollback {
                confirmed: false,
                accessibility_restored: false,
                package_re_disabled,
                services: Vec::new(),
                enabled: None,
            };
        }
    };
    let services = parse_accessibility_services(&sections[0]);
    let enabled = parse_accessibility_enabled(&sections[1]);
    diagnostics.push(format!(
        "rollback read-back -> services {:?}, accessibility_enabled {:?}",
        sections[0].trim(),
        sections[1].trim()
    ));
    let component_restored = services.as_ref().is_some_and(|read| {
        let present = read.iter().any(|r| components_match(r, component));
        present == was_already_registered
    });
    let accessibility_restored = was_enabled || enabled == Some(false);
    FireOsRollback {
        confirmed: writes_ok && component_restored && accessibility_restored,
        accessibility_restored,
        package_re_disabled,
        services: services.unwrap_or_default(),
        enabled,
    }
}

/// `disable_fire_os_launcher` — undo for `enable_fire_os_launcher`. Removes
/// only the launcher's configured accessibility component, leaves all other
/// accessibility services untouched, and restores `accessibility_enabled` to `0`
/// only when we turned it on for this verified TV, no other services remain,
/// and no system accessibility feature is on or unreadable.
///
/// Intentionally ungated (free) so recovery / undo always works.
#[tauri::command]
pub async fn disable_fire_os_launcher(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<FireOsLauncherActionResult, String> {
    let result = disable_fire_os_launcher_impl(state.inner(), &serial, &package).await;
    match &result {
        Ok(r) => tracing::info!(
            %serial,
            %package,
            ok = r.ok,
            active = ?r.active_launcher,
            "disable Fire OS launcher finished"
        ),
        Err(e) => tracing::info!(
            %serial,
            %package,
            ok = false,
            error = %e,
            "disable Fire OS launcher finished"
        ),
    }
    result
}

pub async fn disable_fire_os_launcher_impl(
    state: &AppState,
    serial: &str,
    package: &str,
) -> Result<FireOsLauncherActionResult, String> {
    disable_fire_os_launcher_with_catalog(state, serial, package, launchers()).await
}

async fn disable_fire_os_launcher_with_catalog(
    state: &AppState,
    serial: &str,
    package: &str,
    catalog: &LauncherCatalog,
) -> Result<FireOsLauncherActionResult, String> {
    let mut diagnostics = Vec::new();
    let fail = |message: String,
                active_launcher: Option<String>,
                accessibility_enabled: Option<bool>,
                enabled_services: Vec<String>,
                diagnostics: Vec<String>| {
        Ok(FireOsLauncherActionResult {
            ok: false,
            message,
            active_launcher,
            accessibility_enabled,
            enabled_services,
            diagnostics,
        })
    };

    if !is_valid_package_name(package) {
        return fail(
            format!("Invalid package name: {package}. Nothing was changed."),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    let Some(entry) = catalog.custom.iter().find(|e| e.package == package) else {
        return fail(
            format!("{package} is not a supported Fire OS launcher. Nothing was changed."),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    };
    let Some(fire_os) = entry.fire_os.as_ref() else {
        return fail(
            format!(
                "{} doesn't have a Fire OS accessibility configuration. Nothing was changed.",
                entry.name
            ),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    };
    let component = fire_os.accessibility_service.as_str();

    let adb = state.adb_snapshot().await;
    let probed_hw = adb
        .shell(serial, HARDWARE_ID_READ)
        .await
        .ok()
        .and_then(|o| o.success().then(|| non_empty_trimmed(&o.stdout)).flatten());
    let lock_key = fire_os_lock_key(serial, probed_hw.as_deref());
    let _tv_lock = fire_os_mutation_lock(&lock_key);
    let _mutation_guard = _tv_lock.lock().await;
    let out = crate::adb::shell_checked_batch(&*adb, serial, &FIRE_OS_ENABLE_PREFLIGHT)
        .await
        .map_err(|e| format!("Fire OS launcher undo preflight: {e}"))?;
    // Require `enabled_accessibility_services` (section 3) to succeed; allow
    // `accessibility_enabled` (section 4), packages and props to fail so
    // component-only recovery still works on a degraded Fire TV.
    let sections =
        match crate::adb::parse_checked_batch(&out.stdout, FIRE_OS_ENABLE_PREFLIGHT.len(), &[3]) {
            Ok(s) => s,
            Err(err) => {
                diagnostics.push(format!("preflight failed: {err}"));
                return fail(
                "Couldn't read the TV's current accessibility settings, so nothing was changed."
                    .to_string(),
                None,
                None,
                Vec::new(),
                diagnostics,
            );
            }
        };

    let installed_pkgs = crate::adb::parse_installed_packages_output(&sections[0]);
    let disabled_pkgs = crate::adb::parse_disabled_packages_output(&sections[1]);
    let props = DeviceProperties {
        manufacturer: sections[5].trim().to_string(),
        model: sections[6].trim().to_string(),
        ..Default::default()
    };
    let props_opt = (!props.manufacturer.is_empty() || !props.model.is_empty()).then_some(&props);
    let installed_opt = (!installed_pkgs.is_empty()).then_some(installed_pkgs.as_slice());
    let evidence = fire_os_evidence(props_opt, installed_opt);
    if evidence == FireOsEvidence::NotFireOs {
        diagnostics.push(format!("undo fire_os evidence -> {evidence:?}"));
        return fail(
            "This TV reported that it isn't Fire OS, so nothing was changed.".to_string(),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    let hardware_id = non_empty_trimmed(&sections[2]);
    let locked_lock_key = fire_os_lock_key(serial, hardware_id.as_deref());
    if locked_lock_key != lock_key {
        diagnostics.push(format!(
            "hardware identity changed between lock probe ({lock_key}) and undo preflight ({locked_lock_key})"
        ));
        return fail(
            "This TV's hardware identity changed before undo could run, so nothing was changed. Try again."
                .to_string(),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    }
    let device = home_tracking::TrackedDevice {
        serial,
        hardware_id: hardware_id.as_deref(),
    };
    let Some(existing_services) = parse_accessibility_services(&sections[3]) else {
        diagnostics.push(format!(
            "unreadable enabled_accessibility_services: {:?}",
            sections[3].trim()
        ));
        return fail(
            "Couldn't parse the TV's current accessibility services, so nothing was changed."
                .to_string(),
            None,
            None,
            Vec::new(),
            diagnostics,
        );
    };
    let current_enabled =
        if crate::adb::parse_checked_batch(&out.stdout, FIRE_OS_ENABLE_PREFLIGHT.len(), &[4])
            .is_ok()
        {
            parse_accessibility_enabled(&sections[4])
        } else {
            None
        };

    let component_was_present = existing_services
        .iter()
        .any(|s| components_match(s, component));
    let mut confirmed_services = existing_services.clone();

    if component_was_present {
        let remaining = remove_accessibility_service(&existing_services, component);
        if let Err(failure) =
            write_accessibility_services(&*adb, serial, &remaining, "", &mut diagnostics).await
        {
            return fail(
                format!("Fire OS refused to update enabled_accessibility_services: {failure}"),
                active_fire_os_launcher(
                    catalog,
                    &installed_pkgs,
                    &disabled_pkgs,
                    &existing_services,
                    current_enabled,
                ),
                current_enabled,
                existing_services,
                diagnostics,
            );
        }
        // Confirm the updated service list before deciding whether to flip
        // `accessibility_enabled` off.
        let post_services =
            crate::adb::shell_checked_batch(&*adb, serial, &[READ_ACCESSIBILITY_SERVICES])
                .await
                .map_err(|e| e.to_string())
                .and_then(|o| crate::adb::parse_checked_batch(&o.stdout, 1, &[0]))
                .ok()
                .and_then(|s| parse_accessibility_services(&s[0]));
        let Some(services_after) = post_services else {
            diagnostics.push("post-remove enabled_accessibility_services read-back failed".into());
            return fail(
                "Sent the undo command, but couldn't read enabled_accessibility_services back to confirm."
                    .to_string(),
                None,
                current_enabled,
                Vec::new(),
                diagnostics,
            );
        };
        if services_after
            .iter()
            .any(|s| components_match(s, component))
        {
            return fail(
                format!(
                    "Undo did not take effect: {component} is still present in enabled_accessibility_services."
                ),
                active_fire_os_launcher(
                    catalog,
                    &installed_pkgs,
                    &disabled_pkgs,
                    &services_after,
                    current_enabled,
                ),
                current_enabled,
                services_after,
                diagnostics,
            );
        }
        confirmed_services = services_after;
    }

    let mut kept_on_reason: Option<String> = None;
    let we_enabled = match home_tracking::did_we_turn_on_fire_os_accessibility(
        &state.data_dir,
        device,
        component,
    )
    .await
    {
        Ok(flag) => flag,
        Err(err) => {
            diagnostics.push(format!("tracking read failed: {err}"));
            if confirmed_services.is_empty() && current_enabled != Some(false) {
                kept_on_reason = Some(
                    "Left accessibility turned on because the app's undo record couldn't be read."
                        .to_string(),
                );
            }
            false
        }
    };

    if !we_enabled
        && kept_on_reason.is_none()
        && crate::commands::devices::verified_hardware_id(device.hardware_id.unwrap_or(""))
            .is_none()
        && confirmed_services.is_empty()
        && current_enabled == Some(true)
    {
        kept_on_reason = Some(
            "Left accessibility turned on because this TV's hardware ID couldn't be verified."
                .to_string(),
        );
    }

    if we_enabled
        && kept_on_reason.is_none()
        && confirmed_services.is_empty()
        && current_enabled.is_none()
    {
        kept_on_reason = Some(
            "Couldn't read accessibility_enabled to confirm whether to turn it off. Use Finish undo to try again."
                .to_string(),
        );
    }

    let mut restore_disabled =
        should_restore_accessibility_disabled(we_enabled, &confirmed_services)
            && current_enabled == Some(true);
    if restore_disabled {
        // Other system accessibility features rely on accessibility_enabled
        // without appearing in enabled_accessibility_services.
        let use_now = read_system_accessibility_use(&*adb, serial, &mut diagnostics).await;
        match use_now {
            SystemAccessibilityUse::NoneOn => {}
            SystemAccessibilityUse::On(names) => {
                restore_disabled = false;
                let verb = if names.len() == 1 { "is" } else { "are" };
                kept_on_reason = Some(format!(
                    "Left accessibility turned on because {} {verb} on.",
                    names.join(", ")
                ));
            }
            SystemAccessibilityUse::Unreadable(_) => {
                restore_disabled = false;
                kept_on_reason = Some(
                    "Left accessibility turned on because the TV's other accessibility \
                     features couldn't be read."
                        .to_string(),
                );
            }
        }
    }

    if restore_disabled {
        let off_res = adb
            .shell(serial, "settings put secure accessibility_enabled 0")
            .await;
        if let Some(failure) = command_failure(&off_res) {
            diagnostics.push(format!(
                "settings put secure accessibility_enabled 0 -> {failure}"
            ));
        } else {
            diagnostics.push("settings put secure accessibility_enabled 0 -> ok".into());
        }
    }

    // Read both settings back to confirm final state whenever we mutated
    // anything (or when `current_enabled` was unreadable).
    let (services, read_enabled) = if component_was_present || restore_disabled {
        let readback_cmd = [READ_ACCESSIBILITY_SERVICES, READ_ACCESSIBILITY_ENABLED];
        let readback_out = crate::adb::shell_checked_batch(&*adb, serial, &readback_cmd)
            .await
            .map_err(|e| format!("Fire OS accessibility undo read-back: {e}"))?;
        let readback_sections = match crate::adb::parse_checked_batch(&readback_out.stdout, 2, &[0])
        {
            Ok(s) => s,
            Err(err) => {
                diagnostics.push(format!("read-back failed: {err}"));
                return fail(
                        "Sent the undo command, but couldn't read the accessibility settings back to confirm."
                            .to_string(),
                        None,
                        None,
                        Vec::new(),
                        diagnostics,
                    );
            }
        };
        let read_services = parse_accessibility_services(&readback_sections[0]);
        let read_enabled = if crate::adb::parse_checked_batch(&readback_out.stdout, 2, &[1]).is_ok()
        {
            parse_accessibility_enabled(&readback_sections[1])
        } else {
            None
        };
        diagnostics.push(format!(
            "read-back enabled_accessibility_services -> {}",
            readback_sections[0].trim()
        ));
        diagnostics.push(format!(
            "read-back accessibility_enabled -> {}",
            readback_sections[1].trim()
        ));
        let Some(services) = read_services else {
            return fail(
                "Couldn't parse the TV's accessibility services after undo.".to_string(),
                None,
                read_enabled,
                Vec::new(),
                diagnostics,
            );
        };
        (services, read_enabled)
    } else {
        (confirmed_services, current_enabled)
    };

    let still_present = services.iter().any(|s| components_match(s, component));
    let active_now = active_fire_os_launcher(
        catalog,
        &installed_pkgs,
        &disabled_pkgs,
        &services,
        read_enabled,
    );

    if still_present {
        return fail(
            format!(
                "Undo did not take effect: {component} is still present in enabled_accessibility_services."
            ),
            active_now,
            read_enabled,
            services,
            diagnostics,
        );
    }
    if restore_disabled && read_enabled != Some(false) {
        return fail(
            format!(
                "Removed {} from enabled_accessibility_services, but accessibility_enabled did not \
                 read back as 0. Use Finish undo to try again.",
                entry.name
            ),
            active_now,
            read_enabled,
            services,
            diagnostics,
        );
    }

    // Clear the ownership record only once accessibility_enabled is confirmed
    // off (either restored by us or already off). Keep it while accessibility
    // stays on because of another service or system feature, so Finish undo
    // remains reachable later.
    if we_enabled && (restore_disabled || read_enabled == Some(false)) {
        if let Err(err) =
            home_tracking::clear_fire_os_accessibility_turned_on(&state.data_dir, device, component)
                .await
        {
            diagnostics.push(format!("clear tracking failed: {err}"));
        }
    }

    let message = if let Some(reason) = kept_on_reason {
        if component_was_present {
            format!(
                "Turned off {}'s accessibility service. {reason}",
                entry.name
            )
        } else {
            format!(
                "{}'s accessibility service was already off. {reason}",
                entry.name
            )
        }
    } else if !services.is_empty() {
        if component_was_present {
            format!(
                "Turned off {}'s accessibility service. Your other accessibility services were left enabled.",
                entry.name
            )
        } else {
            format!(
                "{}'s accessibility service was already off. Your other accessibility services were left enabled.",
                entry.name
            )
        }
    } else if restore_disabled {
        if component_was_present {
            format!(
                "Turned off {}'s accessibility service and restored accessibility_enabled to off.",
                entry.name
            )
        } else {
            "Restored accessibility_enabled to off.".to_string()
        }
    } else if !component_was_present {
        format!("{}'s accessibility service is already off.", entry.name)
    } else {
        format!(
            "Turned off {}'s accessibility service. {} no longer replaces Amazon's home screen.",
            entry.name, entry.name
        )
    };

    Ok(FireOsLauncherActionResult {
        ok: true,
        message,
        active_launcher: active_now,
        accessibility_enabled: read_enabled,
        enabled_services: services,
        diagnostics,
    })
}

fn non_empty_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use crate::adb::{AdbDriver, AdbError, AdbOutput, AdbResult, BATCH_SEPARATOR};
    use crate::commands::test_support::{state_with, MockAdb};
    use crate::engine::AppListBundle;

    struct ShellStep {
        command: &'static str,
        result: AdbResult<AdbOutput>,
    }

    struct ScriptedAdb {
        steps: Mutex<VecDeque<ShellStep>>,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl ScriptedAdb {
        fn new(steps: Vec<ShellStep>) -> (Self, Arc<Mutex<Vec<String>>>) {
            let log = Arc::new(Mutex::new(Vec::new()));
            (
                Self {
                    steps: Mutex::new(steps.into()),
                    log: Arc::clone(&log),
                },
                log,
            )
        }
    }

    #[async_trait]
    impl AdbDriver for ScriptedAdb {
        async fn raw(&self, _args: &[&str]) -> AdbResult<AdbOutput> {
            Err(AdbError::Unsupported {
                operation: "launcher test raw",
            })
        }

        async fn shell(&self, _serial: &str, command: &str) -> AdbResult<AdbOutput> {
            self.log.lock().unwrap().push(command.to_string());
            let step = self
                .steps
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| panic!("unexpected shell command: {command}"));
            assert_eq!(command, step.command);
            step.result
        }
    }

    fn adb_output(stdout: &str, stderr: &str, exit_code: Option<i32>) -> AdbOutput {
        AdbOutput {
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
            exit_code,
        }
    }

    fn state_with_script(script: ScriptedAdb) -> AppState {
        AppState::new(
            Arc::new(script),
            AppListBundle::default(),
            std::env::temp_dir(),
        )
        .with_entitlement(crate::license::Entitlement::Pro)
    }

    /// Device output for a batched shell: sections joined by the sentinel the
    /// device would echo between sub-commands.
    fn batched(sections: &[&str]) -> String {
        sections
            .iter()
            .map(|s| format!("{s}\n{}0\n", crate::adb::batch::BATCH_STATUS))
            .collect::<Vec<_>>()
            .join(&format!("\n{BATCH_SEPARATOR}\n"))
    }

    #[tokio::test]
    async fn invalid_target_package_runs_no_commands() {
        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = state_with(mock);

        let result = set_default_launcher_impl(
            &state,
            "serial",
            "bad package; reboot",
            true,
            &Progress::Silent,
        )
        .await
        .expect("invalid package is a result, not a transport error");

        assert!(!result.ok);
        assert_eq!(result.strategy, None);
        assert_eq!(result.current_launcher, None);
        assert!(!result.stock_takeover_available);
        assert!(result
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains("Invalid package name")));
        assert!(log.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn target_enable_failures_stop_before_any_launcher_mutation() {
        let cases = [
            (
                "transport",
                Err(AdbError::Transport("USB link dropped".into())),
                "ADB call failed",
            ),
            (
                "stdout",
                Ok(adb_output(
                    "Failure [not installed for user 0]",
                    "",
                    Some(0),
                )),
                "device reported failure",
            ),
            (
                "stderr",
                Ok(adb_output("", "Error: package unavailable", Some(0))),
                "device reported failure",
            ),
            (
                "nonzero",
                Ok(adb_output("", "permission denied", Some(13))),
                "exit code 13",
            ),
            (
                "unknown-status",
                Ok(adb_output("", "shell status unavailable", None)),
                "no exit code",
            ),
        ];

        for (name, enable_result, expected_error) in cases {
            let command = "pm enable com.example.launcher";
            let (script, log) = ScriptedAdb::new(vec![ShellStep {
                command,
                result: enable_result,
            }]);
            let state = state_with_script(script);

            let result = set_default_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                true,
                &Progress::Silent,
            )
            .await
            .unwrap_or_else(|error| panic!("{name}: unexpected outer error: {error}"));

            assert!(!result.ok, "{name}");
            assert_eq!(result.strategy, None, "{name}");
            assert_eq!(result.current_launcher, None, "{name}");
            assert!(!result.stock_takeover_available, "{name}");
            let error = result.last_error.expect("stage-specific error");
            assert!(error.contains("Couldn't enable"), "{name}: {error}");
            assert!(error.contains(expected_error), "{name}: {error}");
            assert_eq!(&*log.lock().unwrap(), &[command.to_string()], "{name}");
        }
    }

    #[test]
    fn protected_package_guidance_requires_explicit_matching_security_evidence() {
        let package = "com.amazon.tv.launcher";
        for (message, code, expected) in [
            ("Security exception: Cannot disable a protected package: com.amazon.tv.launcher", 255, true),
            ("java.lang.SecurityException: Cannot enable a protected package: com.amazon.tv.launcher", 1, true),
            ("Security exception: Cannot disable a protected package: com.amazon.tv.launcher.extra", 255, false),
            ("SecurityException: Cannot disable a protected package: com.other.home", 255, false),
            ("SecurityException: Permission denied for com.amazon.tv.launcher", 255, false),
            ("Cannot disable a protected package: com.amazon.tv.launcher", 255, false),
            ("transport reset", 255, false),
            ("SecurityException: Cannot disable a protected package: com.amazon.tv.launcher", 0, true),
        ] {
            assert_eq!(protected_package_rejection(&Ok(adb_output("", message, Some(code))), package), expected, "{message}");
        }
        assert!(!protected_package_rejection(
            &Ok(adb_output("Package enabled", "", Some(0))),
            package
        ));
        assert!(!protected_package_rejection(
            &Err(AdbError::Transport("exit 255".into())),
            package
        ));
    }

    #[tokio::test]
    async fn protected_stock_rejection_preserves_errors_restore_and_home_readback() {
        let stock = "com.google.android.tvlauncher";
        let disable = "pm disable-user --user 0 com.google.android.tvlauncher";
        let restore = "pm enable com.google.android.tvlauncher";
        let resolve = RESOLVE_HOME;
        let raw = "Security exception: Cannot disable a protected package: com.google.android.tvlauncher java.lang.SecurityException: Cannot disable a protected package: com.google.android.tvlauncher";
        for (disable_protected, restore_fails) in [(true, false), (true, true), (false, true)] {
            for wrapped_error in [false, true] {
                let failure = || {
                    if wrapped_error {
                        Err(AdbError::NonZeroExit {
                            code: Some(255),
                            stderr: raw.into(),
                        })
                    } else {
                        Ok(adb_output("", raw, Some(255)))
                    }
                };
                let (script, log) = ScriptedAdb::new(vec![
                    ShellStep {
                        command: disable,
                        result: if disable_protected {
                            failure()
                        } else {
                            Err(AdbError::Transport("disable reply lost".into()))
                        },
                    },
                    ShellStep {
                        command: restore,
                        result: if restore_fails {
                            failure()
                        } else {
                            Ok(adb_output("Package enabled", "", Some(0)))
                        },
                    },
                    ShellStep {
                        command: resolve,
                        result: Ok(adb_output(
                            "com.google.android.tvlauncher/.Home",
                            "",
                            Some(0),
                        )),
                    },
                ]);
                let result = stock_takeover(
                    &script,
                    "synthetic",
                    "com.spocky.projengmenu",
                    stock,
                    true,
                    &Default::default(),
                    &Progress::Silent,
                    &mut Vec::new(),
                )
                .await
                .unwrap();
                assert!(!result.ok);
                assert!(!result.stock_takeover_available);
                assert_eq!(result.current_launcher.as_deref(), Some(stock));
                let error = result.last_error.as_deref().unwrap();
                assert!(
                    error.contains("This firmware explicitly rejected"),
                    "{error}"
                );
                assert!(error.contains(raw), "raw rejection must remain: {error}");
                assert!(error.contains("Stock-disable command failed"));
                assert!(
                    error.contains("Android reports com.google.android.tvlauncher as the Home app")
                );
                assert_eq!(
                    error.contains("Stock-restore command failed"),
                    restore_fails
                );
                assert_eq!(
                    error.contains("enabled state was not independently verified"),
                    !restore_fails
                );
                assert!(!error.contains("Nothing was disabled"));
                assert!(result.diagnostics.iter().any(|line| line.contains(raw)));
                assert_eq!(
                    &*log.lock().unwrap(),
                    &[
                        disable.to_string(),
                        restore.to_string(),
                        resolve.to_string()
                    ]
                );
                if disable_protected && restore_fails && wrapped_error {
                    if let Ok(path) = std::env::var("SHIELD_205_EVIDENCE") {
                        std::fs::write(path, serde_json::to_string_pretty(&result).unwrap())
                            .unwrap();
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn unrelated_exit_255_does_not_claim_protection_even_if_restore_is_rejected() {
        let disable = "pm disable-user --user 0 com.google.android.tvlauncher";
        let restore = "pm enable com.google.android.tvlauncher";
        let resolve = RESOLVE_HOME;
        let (script, log) = ScriptedAdb::new(vec![
            ShellStep {
                command: disable,
                result: Ok(adb_output("", "unrelated shell failure", Some(255))),
            },
            ShellStep {
                command: restore,
                result: Ok(adb_output("", "permission denied", Some(255))),
            },
            ShellStep {
                command: resolve,
                result: Ok(adb_output("com.vendor.recovery/.Home", "", Some(0))),
            },
        ]);
        let result = stock_takeover(
            &script,
            "synthetic",
            "com.spocky.projengmenu",
            "com.google.android.tvlauncher",
            true,
            &Default::default(),
            &Progress::Silent,
            &mut Vec::new(),
        )
        .await
        .unwrap();
        let error = result.last_error.unwrap();
        assert!(
            !error.contains("This firmware explicitly rejected"),
            "{error}"
        );
        assert!(error.contains("unrelated shell failure") && error.contains("permission denied"));
        assert_eq!(
            result.current_launcher.as_deref(),
            Some("com.vendor.recovery")
        );
        assert_eq!(
            &*log.lock().unwrap(),
            &[
                disable.to_string(),
                restore.to_string(),
                resolve.to_string()
            ]
        );
    }

    #[tokio::test]
    async fn stock_disable_uncertainty_restores_once_and_reports_unavailable_home() {
        let stock = "com.google.android.tvlauncher";
        let target = "com.example.launcher";
        let disable = "pm disable-user --user 0 com.google.android.tvlauncher";
        let restore = "pm enable com.google.android.tvlauncher";
        let resolve = RESOLVE_HOME;
        let (script, log) = ScriptedAdb::new(vec![
            ShellStep {
                command: disable,
                result: Err(AdbError::Transport("reply lost".into())),
            },
            ShellStep {
                command: restore,
                result: Ok(adb_output("Package enabled", "", Some(0))),
            },
            ShellStep {
                command: resolve,
                result: Ok(adb_output(
                    "com.stale.cached/.Home",
                    "resolver command failed",
                    Some(1),
                )),
            },
        ]);

        let result = stock_takeover(
            &script,
            "serial",
            target,
            stock,
            true,
            &Default::default(),
            &Progress::Silent,
            &mut Vec::new(),
        )
        .await
        .expect("stock takeover result");

        assert!(!result.ok);
        assert_eq!(result.current_launcher, None);
        let error = result.last_error.expect("failure details");
        assert!(error.contains("Stock-disable command failed"), "{error}");
        assert!(error.contains("Restore command completed"), "{error}");
        assert!(error.contains("resolver was unavailable"), "{error}");
        assert_eq!(
            &*log.lock().unwrap(),
            &[
                disable.to_string(),
                restore.to_string(),
                resolve.to_string()
            ]
        );
    }

    #[tokio::test]
    async fn restore_failure_variants_keep_primary_failure_and_fresh_home_observation() {
        let stock = "com.google.android.tvlauncher";
        let target = "com.example.launcher";
        let other = "com.vendor.recoveryhome";
        let disable = "pm disable-user --user 0 com.google.android.tvlauncher";
        let restore = "pm enable com.google.android.tvlauncher";
        let resolve = RESOLVE_HOME;
        let cases = [
            (
                "transport",
                Err(AdbError::Transport("restore reply lost".into())),
                "ADB call failed",
                "restore reply lost",
            ),
            (
                "nonzero",
                Ok(adb_output("", "restore permission denied", Some(13))),
                "exit code 13",
                "restore permission denied",
            ),
            (
                "unknown-status",
                Ok(adb_output("", "restore status unavailable", None)),
                "no exit code",
                "restore status unavailable",
            ),
            (
                "stdout",
                Ok(adb_output("Failure [restore rejected]", "", Some(0))),
                "device reported failure",
                "Failure [restore rejected]",
            ),
            (
                "stderr",
                Ok(adb_output("", "Error: restore rejected", Some(0))),
                "device reported failure",
                "Error: restore rejected",
            ),
        ];

        for (name, restore_result, expected_restore_error, expected_restore_detail) in cases {
            let (script, log) = ScriptedAdb::new(vec![
                ShellStep {
                    command: disable,
                    result: Ok(adb_output("Failure [transport reset]", "", Some(0))),
                },
                ShellStep {
                    command: restore,
                    result: restore_result,
                },
                ShellStep {
                    command: resolve,
                    result: Ok(adb_output(
                        "com.vendor.recoveryhome/.HomeActivity",
                        "",
                        Some(0),
                    )),
                },
            ]);

            let result = stock_takeover(
                &script,
                "serial",
                target,
                stock,
                true,
                &Default::default(),
                &Progress::Silent,
                &mut Vec::new(),
            )
            .await
            .unwrap_or_else(|| panic!("{name}: stock takeover result"));

            assert!(!result.ok, "{name}");
            assert_eq!(result.current_launcher.as_deref(), Some(other), "{name}");
            let error = result.last_error.expect("failure details");
            assert!(
                error.contains("Stock-disable command failed")
                    && error.contains("Failure [transport reset]"),
                "{name}: {error}"
            );
            assert!(
                error.contains("Stock-restore command failed"),
                "{name}: {error}"
            );
            assert!(
                error.contains(expected_restore_error) && error.contains(expected_restore_detail),
                "{name}: {error}"
            );
            assert!(
                !error.contains("Restore command completed")
                    && !error.contains("was restored")
                    && !error.contains("was re-enabled"),
                "{name}: {error}"
            );
            assert!(
                error.contains("Android reports com.vendor.recoveryhome"),
                "{name}: {error}"
            );
            assert_eq!(
                &*log.lock().unwrap(),
                &[
                    disable.to_string(),
                    restore.to_string(),
                    resolve.to_string()
                ],
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn list_launchers_reads_every_section_from_one_batched_call() {
        // installed / disabled / HOME handlers in one round-trip. A rule per sub-command would match the whole compound
        // command, so the mock answers the sentinel with the concatenated
        // sections.
        let mock = MockAdb::default().on_shell(
            BATCH_SEPARATOR,
            &batched(&[
                "package:com.google.android.tvlauncher\n\
                 package:com.spocky.projengmenu\n\
                 package:com.example.otherhome\n\
                 package:com.example.leanbackonly",
                "package:com.spocky.projengmenu",
                "    packageName=com.example.otherhome",
                "",
            ]),
        );
        let log = mock.shell_log();
        let state = state_with(mock);

        let rows = list_launchers_impl(&state, "list-launchers-serial")
            .await
            .unwrap_or_else(|e| panic!("launcher rows: {e}"));

        let stock = rows
            .iter()
            .find(|r| r.entry.package == "com.google.android.tvlauncher")
            .expect("stock launcher row");
        assert!(stock.installed && stock.enabled && stock.stock);

        let projectivy = rows
            .iter()
            .find(|r| r.entry.package == "com.spocky.projengmenu")
            .expect("catalog launcher row");
        assert!(
            projectivy.installed && !projectivy.enabled,
            "the disabled section must reach the rows"
        );

        let other = rows
            .iter()
            .find(|r| r.entry.package == "com.example.otherhome")
            .expect("non-catalog HOME handler row");
        assert!(other.other && other.enabled);

        let calls = log.lock().unwrap();
        assert_eq!(
            calls.len(),
            1,
            "installed + disabled + the HOME query must cost one round-trip: {calls:?}"
        );
        // Same user as App List and every package action (#233).
        assert!(calls[0].contains("(pm list packages --user 0)"));
        assert!(calls[0].contains("(pm list packages -d --user 0)"));
    }

    #[tokio::test]
    async fn disable_launcher_refuses_when_the_home_apps_cant_be_read() {
        // Android 8 answers query-activities with "Unknown command" (#87), and
        // the mobile transport returns a nonzero exit as Ok with its output.
        for mock in [
            MockAdb::default().on_shell("query-activities", "Unknown command: package"),
            MockAdb::default().on_shell_exit(
                "query-activities",
                "  packageName=com.spocky.projengmenu\n  packageName=com.google.android.tvlauncher\n",
                255,
            ),
            MockAdb::default().on_shell_err("query-activities", "device offline"),
        ] {
            let log = mock.shell_log();
            let res = disable_launcher_impl(&state_with(mock), "serial", "com.spocky.projengmenu")
                .await
                .unwrap();
            assert!(!res.ok);
            assert!(res.message.contains("couldn't be read"), "{}", res.message);
            assert!(
                !log.lock().unwrap().iter().any(|c| c.contains("disable-user")),
                "nothing may be disabled on an unreadable Home list"
            );
        }
    }

    #[tokio::test]
    async fn disable_launcher_disables_while_another_launcher_stays_enabled() {
        let mock = MockAdb::default().on_shell(
            "query-activities",
            "  packageName=com.spocky.projengmenu\n  packageName=com.google.android.tvlauncher\n",
        );
        let log = mock.shell_log();
        let res = disable_launcher_impl(&state_with(mock), "serial", "com.spocky.projengmenu")
            .await
            .unwrap();
        assert!(res.ok, "{}", res.message);
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .any(|c| c == "pm disable-user --user 0 com.spocky.projengmenu"));
    }

    #[tokio::test]
    async fn a_leanback_only_app_is_not_listed_as_a_home_app() {
        // Every TV app (YouTube, Plex, the Play Store) declares
        // LEANBACK_LAUNCHER so it gets a tile on the home screen. Treating that
        // as a Home handler would flood the Launcher tab with "HOME APP" rows
        // for ordinary apps. It is installed and enabled, but it must not get a row,
        // and the leanback category must not be queried at all.
        let mock = MockAdb::default().on_shell(
            BATCH_SEPARATOR,
            &batched(&[
                "package:com.google.android.tvlauncher\n\
                 package:com.plexapp.android",
                "",
                "    packageName=com.google.android.tvlauncher",
                "",
            ]),
        );
        let log = mock.shell_log();
        let state = state_with(mock);

        let rows = list_launchers_impl(&state, "leanback-only-serial")
            .await
            .unwrap_or_else(|e| panic!("launcher rows: {e}"));
        assert!(
            !rows
                .iter()
                .any(|r| r.entry.package == "com.plexapp.android"),
            "a leanback-only app must not be listed as a Home app: {:?}",
            rows.iter().map(|r| &r.entry.package).collect::<Vec<_>>()
        );
        assert!(!rows.iter().any(|r| r.other));
        let calls = log.lock().unwrap();
        assert!(
            !calls.iter().any(|c| c.contains("LEANBACK_LAUNCHER")),
            "the leanback entry point is not a Home screen and must not be queried as one: {calls:?}"
        );
    }

    #[tokio::test]
    async fn list_launchers_degrades_when_the_home_query_is_empty() {
        let mock = MockAdb::default().on_shell(
            BATCH_SEPARATOR,
            &batched(&["package:com.google.android.tvlauncher", "", "", ""]),
        );
        let state = state_with(mock);

        let rows = list_launchers_impl(&state, "list-launchers-degraded")
            .await
            .unwrap_or_else(|e| panic!("rows despite an empty HOME query: {e}"));
        assert!(rows
            .iter()
            .any(|r| r.entry.package == "com.google.android.tvlauncher"));
        assert!(!rows.iter().any(|r| r.other));
    }

    #[tokio::test]
    async fn list_launchers_rejects_failed_disabled_reads_before_pruning_tracking() {
        let status = crate::adb::batch::BATCH_STATUS;
        let output = format!(
            "package:com.example\n{status}0\n{BATCH_SEPARATOR}\n{status}1\n{BATCH_SEPARATOR}\n{status}0\n{BATCH_SEPARATOR}\n{status}0\n"
        );
        let state = state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &output));
        assert!(list_launchers_impl(&state, "serial").await.is_err());
    }

    #[tokio::test]
    async fn list_launchers_errors_when_the_installed_section_is_empty() {
        // Otherwise every launcher renders as not-installed and the Enable
        // path back disappears.
        let state =
            state_with(MockAdb::default().on_shell(BATCH_SEPARATOR, &batched(&["", "", "", ""])));
        let err = match list_launchers_impl(&state, "list-launchers-empty").await {
            Ok(rows) => panic!(
                "empty package listing must be an error, got {} rows",
                rows.len()
            ),
            Err(e) => e,
        };
        assert!(err.contains("pm list packages"), "unhelpful error: {err}");
    }

    #[tokio::test]
    async fn set_launcher_first_strategy_wins_and_skips_the_rest() {
        // Role API succeeds and the resolver confirms it — the fallback ladder
        // (set-home-activity, query-activities, HOME-intent kick) must not run.
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Success")
            .on_shell("resolve-activity", "com.example.launcher/.MainActivity");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            false,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(res.ok);
        assert_eq!(res.strategy.as_deref(), Some("role_api"));
        assert_eq!(
            res.current_launcher.as_deref(),
            Some("com.example.launcher")
        );

        let calls = log.lock().unwrap();
        assert!(!calls.iter().any(|c| c.contains("set-home-activity")));
        assert!(!calls.iter().any(|c| c.contains("query-activities")));
        // The HOME-intent *kick* (am start -W) must not run; the plain `am start`
        // that foregrounds the launcher on success is expected.
        assert!(!calls.iter().any(|c| c.contains("am start -W")));
    }

    #[tokio::test]
    async fn set_launcher_falls_back_to_set_home_activity_when_role_unsupported() {
        // Build doesn't know the role command; the set-home-activity fallback
        // takes over and verifies.
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Unknown command")
            .on_shell("set-home-activity", "Success")
            .on_shell("resolve-activity", "com.example.launcher/.MainActivity");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            false,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(res.ok);
        assert_eq!(res.strategy.as_deref(), Some("set_home_activity"));

        let calls = log.lock().unwrap();
        assert!(calls.iter().any(|c| c.contains("add-role-holder")));
        assert!(calls.iter().any(|c| c.contains("set-home-activity")));
    }

    #[tokio::test]
    async fn set_launcher_reports_failure_with_reason_when_all_strategies_fail() {
        // Role errors out, set-home-activity returns a real error, the resolver
        // never names the target — the result should fail and surface why.
        let mock = MockAdb::default()
            .on_shell_err("add-role-holder", "secure connection refused")
            .on_shell_failure("set-home-activity", "Error: Activity class does not exist");
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            false,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(!res.ok);
        assert_eq!(res.strategy, None);
        let err = res.last_error.expect("a failure reason");
        assert!(
            err.contains("Activity class does not exist"),
            "unhelpful failure message: {err}"
        );
    }

    #[tokio::test]
    async fn set_launcher_stock_takeover_reverts_when_it_does_not_verify() {
        // Resolver always names the stock launcher, so the takeover never
        // verifies — the stock restore command must be attempted.
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Unknown command")
            .on_shell_failure("set-home-activity", "Error: no such activity")
            .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            true,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(!res.ok);
        assert_eq!(
            res.current_launcher.as_deref(),
            Some("com.google.android.tvlauncher")
        );
        let error = res.last_error.as_deref().expect("takeover error");
        assert!(error.contains("Takeover verification failed"), "{error}");
        assert!(error.contains("Restore command completed"), "{error}");
        assert!(
            !error.contains("was re-enabled"),
            "must not claim an unverified enabled state: {error}"
        );
        let calls = log.lock().unwrap();
        assert!(calls
            .iter()
            .any(|c| c == "pm disable-user --user 0 com.google.android.tvlauncher"));
        assert!(
            calls
                .iter()
                .any(|c| c == "pm enable com.google.android.tvlauncher"),
            "stock restore command should be attempted after a failed takeover"
        );
        assert_eq!(
            calls
                .iter()
                .filter(|command| *command == "pm enable com.google.android.tvlauncher")
                .count(),
            1,
            "restore exactly the stock package once"
        );
    }

    #[tokio::test]
    async fn set_as_home_keeps_a_role_refusal_when_a_later_read_fails() {
        use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
        const STOCK: &str = "com.google.android.tvlauncher";
        // The first role read names stock as the keyboard; the ladder's
        // final takeover re-reads and that read fails. Stock stays enabled.
        let stock_keyboard =
            format!("{STOCK}/.Ime\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n\n{BATCH_STATUS}0\n");
        let mock = MockAdb::default()
            .on_shell_seq("default_input_method", &[&stock_keyboard, "offline"])
            .on_shell("add-role-holder", "Unknown command")
            .on_shell_failure("set-home-activity", "Error: no such activity")
            .on_shell("resolve-activity", &format!("{STOCK}/.Home"));
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            true,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(!res.ok);
        let calls = log.lock().unwrap().clone();
        assert_eq!(
            calls
                .iter()
                .filter(|c| c.contains("default_input_method"))
                .count(),
            2,
            "both takeovers read the roles: {calls:?}"
        );
        assert!(
            !calls
                .iter()
                .any(|c| c == &format!("pm disable-user --user 0 {STOCK}")),
            "{calls:?}"
        );
        assert!(
            res.diagnostics
                .iter()
                .filter(|d| d.contains("keyboard in use"))
                .count()
                == 2,
            "{:?}",
            res.diagnostics
        );
    }

    #[tokio::test]
    async fn set_launcher_from_stock_offers_takeover_without_grinding_the_ladder() {
        // Stock holds HOME and overrides the polite setters (the resolver keeps
        // naming stock even after set-home-activity "Success"). Without the
        // opt-in, the fast path should try the setter once and then surface the
        // takeover immediately — no HOME-intent kick, no stock disabled.
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Success")
            .on_shell("query-activities", "com.example.launcher/.MainActivity")
            .on_shell("set-home-activity", "Success")
            .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            false,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(!res.ok);
        assert!(
            res.stock_takeover_available,
            "should offer the disable-stock takeover"
        );
        let calls = log.lock().unwrap();
        assert!(
            calls.iter().any(|c| c.contains("set-home-activity")),
            "fast path should try the polite setter once"
        );
        assert!(
            !calls.iter().any(|c| c.contains("am start")),
            "fast path should skip the HOME-intent kick"
        );
        assert!(
            !calls.iter().any(|c| c.contains("disable-user")),
            "must not disable stock without the opt-in"
        );
    }

    /// GitHub #87 — Sony XBR-55X850D, Android 8.0, stock holding HOME.
    ///
    /// `cmd package query-activities` is Android 9+ and `cmd role` is Android
    /// 10+, so on this device both come back "Unknown command". Calling
    /// set-home-activity only for a component `query-activities` found would
    /// mean no setter runs at all and the first thing that happens is disabling
    /// the stock launcher — handing HOME to a package nothing has registered.
    /// The stock fast path has to try the conventional component names before
    /// it touches stock.
    #[tokio::test]
    async fn android_8_registers_home_before_disabling_stock() {
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Unknown command: role")
            .on_shell("query-activities", "Unknown command: package")
            .on_shell("set-home-activity", "Success")
            .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.spocky.projengmenu",
            false,
            &Progress::Silent,
        )
        .await
        .unwrap();

        let calls = log.lock().unwrap().clone();
        let setter_index = calls.iter().position(|c| c.contains("set-home-activity"));
        assert!(
            setter_index.is_some(),
            "no set-home-activity ran at all — this is the #87 failure: {calls:?}"
        );
        // A guessed component is the only thing available when discovery is
        // unsupported, and it must name the target package.
        assert!(
            calls
                .iter()
                .any(|c| c.contains("set-home-activity") && c.contains("com.spocky.projengmenu")),
            "the setter must target the requested launcher: {calls:?}"
        );
        // Ordering is the point: never disable stock before trying to register.
        if let Some(disable_index) = calls.iter().position(|c| c.contains("disable-user")) {
            assert!(
                setter_index.unwrap() < disable_index,
                "stock was disabled before anything registered HOME: {calls:?}"
            );
        }
        assert!(!res.ok);
        assert!(res.stock_takeover_available);
    }

    /// Both spellings matter: `cmd package` is modern, `pm` is what older
    /// builds answer to. Trying only one is how a device ends up with no
    /// registration at all.
    #[tokio::test]
    async fn a_rejected_cmd_package_setter_still_tries_the_pm_spelling() {
        // Non-stock holds HOME, so this takes the general ladder. The modern
        // `cmd package` spelling is refused; the older `pm` one works. Trying
        // only the first is how a device ends up with nothing registered.
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Unknown command")
            .on_shell("query-activities", "Unknown command")
            .on_shell(
                "cmd package set-home-activity",
                "Error: Unknown command: package",
            )
            .on_shell("pm set-home-activity", "Success")
            .on_shell_seq(
                "resolve-activity",
                &[
                    "com.example.other/.Home",
                    "com.example.launcher/.MainActivity",
                ],
            );
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            false,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(res.ok, "the pm spelling succeeded: {:?}", res.last_error);
        let calls = log.lock().unwrap();
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("cmd package set-home-activity")),
            "{calls:?}"
        );
        assert!(
            calls.iter().any(|c| c.starts_with("pm set-home-activity")),
            "{calls:?}"
        );
    }

    /// The report a user can paste back. Without the per-stage record, the
    /// error says a switch failed but not which command the device refused.
    #[tokio::test]
    async fn a_failed_switch_records_every_stage_it_went_through() {
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Unknown command: role")
            .on_shell("query-activities", "Unknown command: package")
            .on_shell("set-home-activity", "Success")
            .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.spocky.projengmenu",
            false,
            &Progress::Silent,
        )
        .await
        .unwrap();

        let report = res.diagnostics.join("\n");
        assert!(
            report.contains("pm enable com.spocky.projengmenu"),
            "{report}"
        );
        assert!(
            report.contains("resolve-activity HOME -> com.google.android.tvlauncher"),
            "{report}"
        );
        assert!(report.contains("add-role-holder"), "{report}");
        assert!(report.contains("set-home-activity"), "{report}");
        // Every line says what came back, not just what was sent.
        assert!(
            res.diagnostics.iter().all(|line| line.contains("->")),
            "{report}"
        );
    }

    #[tokio::test]
    async fn set_launcher_stock_takeover_does_not_revert_when_it_verifies() {
        // Resolver reports the stock launcher until it is disabled, then the
        // target — the takeover verifies, so no revert should be issued.
        let mock = MockAdb::default()
            .on_shell("add-role-holder", "Unknown command")
            .on_shell_failure("set-home-activity", "Error: no such activity")
            .on_shell_seq(
                "resolve-activity",
                &[
                    // stock holds HOME on the fast-path read and the quick check,
                    // then the target after the takeover disables stock.
                    "com.google.android.tvlauncher/.Home",
                    "com.google.android.tvlauncher/.Home",
                    "com.example.launcher/.MainActivity",
                ],
            );
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_default_launcher_impl(
            &state,
            "serial",
            "com.example.launcher",
            true,
            &Progress::Silent,
        )
        .await
        .unwrap();

        assert!(res.ok);
        assert_eq!(res.strategy.as_deref(), Some("disable_stock_takeover"));
        let calls = log.lock().unwrap();
        assert!(calls
            .iter()
            .any(|c| c == "pm disable-user --user 0 com.google.android.tvlauncher"));
        assert!(
            !calls
                .iter()
                .any(|c| c == "pm enable com.google.android.tvlauncher"),
            "no revert expected after a verified takeover"
        );
    }

    /// GitHub #122 — onn 4K Pro: setting Projectivy as default must not report
    /// a failure and roll stock back when the switch has worked. Three
    /// polling/rollback cases.
    const PROTECTED: &str = "com.android.systemui";

    fn disables(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        log.lock()
            .unwrap()
            .iter()
            .filter(|c| c.contains("pm disable"))
            .cloned()
            .collect()
    }

    /// Only Fire OS's stock launcher (`com.amazon.tv.launcher`) is intentionally
    /// on `NEVER_DISABLE` (Fire OS switches launchers via accessibility service
    /// and never disables Amazon's launcher). Every other catalog stock launcher
    /// and setup helper stays off `NEVER_DISABLE`.
    #[test]
    fn no_catalog_stock_launcher_or_setup_helper_is_protected() {
        let catalog = launchers();
        assert!(crate::engine::is_never_disable(
            crate::engine::AMAZON_LAUNCHER_PACKAGE
        ));
        for pkg in catalog
            .stock
            .iter()
            .map(|e| e.package.as_str())
            .filter(|&pkg| pkg != crate::engine::AMAZON_LAUNCHER_PACKAGE)
            .chain(catalog.transient_home_holders.iter().map(String::as_str))
            .chain(
                catalog
                    .stock
                    .iter()
                    .flat_map(|e| e.disable_with.iter().map(String::as_str)),
            )
        {
            assert!(!crate::engine::is_never_disable(pkg), "{pkg}");
        }
        assert!(crate::engine::is_never_disable(PROTECTED));
    }

    #[tokio::test]
    async fn launcher_disable_paths_never_disable_a_protected_package() {
        // Setup-helper fix.
        let mock = MockAdb::default().on_shell(
            "query-activities",
            &format!("  packageName={PROTECTED}\n  packageName=com.spocky.projengmenu\n"),
        );
        let log = mock.shell_log();
        let state = state_with(mock);
        let res = disable_setup_helper_impl(&state, "serial", PROTECTED)
            .await
            .unwrap();
        assert!(!res.ok);

        // Stock takeover with a protected package holding Home.
        let mut diagnostics = Vec::new();
        let takeover = stock_takeover(
            &*state.adb_snapshot().await,
            "serial",
            "com.spocky.projengmenu",
            PROTECTED,
            true,
            &Default::default(),
            &Progress::Silent,
            &mut diagnostics,
        )
        .await;
        assert!(takeover.is_none());

        // Stock disable when the only other Home handlers are protected.
        let res = disable_stock_launcher_impl(
            &state,
            "serial",
            "com.spocky.projengmenu",
            &Progress::Silent,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(disables(&log).is_empty(), "{:?}", disables(&log));
    }

    mod launcher_verification_122 {
        use super::*;

        const GTV_STOCK: &str = "com.google.android.apps.tv.launcherx";
        const WRAITH: &str = "com.google.android.tungsten.setupwraith";

        fn gtv_home_query() -> String {
            format!(
                "    packageName={GTV_STOCK}\n    packageName={WRAITH}\n    packageName=com.example.launcher\n"
            )
        }

        fn keyboard_is(package: &str) -> String {
            use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
            format!("{package}/.Ime\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n\n{BATCH_STATUS}0\n")
        }

        #[tokio::test]
        async fn a_stock_launcher_or_setup_helper_holding_a_role_is_never_disabled() {
            const TARGET: &str = "com.example.launcher";
            for holder in [GTV_STOCK, WRAITH] {
                for initially_active in [GTV_STOCK, TARGET] {
                    let initial = format!("{initially_active}/.Home");
                    let helper = format!("{WRAITH}/.Wraith");
                    let mut home_answers = vec![initial.as_str()];
                    home_answers.extend(vec![helper.as_str(); verify_poll_delays().len() + 1]);
                    let mock = MockAdb::default()
                        .on_shell(HOME_HANDLER_QUERY, &gtv_home_query())
                        .on_shell_failure(HOME_ROLE_HOLDERS, "Unknown command: get-role-holders")
                        .on_shell_seq(RESOLVE_HOME, &home_answers)
                        .on_shell("default_input_method", &keyboard_is(holder));
                    let log = mock.shell_log();
                    let state = state_with(mock);

                    let result =
                        disable_stock_launcher_impl(&state, "serial", TARGET, &Progress::Silent)
                            .await
                            .unwrap();

                    assert!(!result.ok, "{holder} from {initially_active}");
                    let calls = log.lock().unwrap().clone();
                    assert!(
                        !calls
                            .iter()
                            .any(|c| c == &format!("pm disable-user --user 0 {holder}")),
                        "{holder} from {initially_active}: {calls:?}"
                    );
                    if holder == GTV_STOCK {
                        let error = result.last_error.unwrap_or_default();
                        assert!(error.contains("keyboard in use"), "{error}");
                    } else {
                        // Stock went first; with the helper held on, it
                        // comes back.
                        assert!(
                            calls.iter().any(|c| c == &format!("pm enable {GTV_STOCK}")),
                            "{calls:?}"
                        );
                    }
                }
            }

            let mock = MockAdb::default()
                .on_shell(HOME_HANDLER_QUERY, &gtv_home_query())
                .on_shell("default_input_method", &keyboard_is(WRAITH));
            let log = mock.shell_log();
            let state = state_with(mock);
            let result = disable_setup_helper_impl(&state, "serial", WRAITH)
                .await
                .unwrap();
            assert!(!result.ok);
            assert!(
                result.message.contains("keyboard in use"),
                "{}",
                result.message
            );
            assert!(!log
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.contains("disable-user")));

            // Set as Home: a stock launcher holding a role is passed over, as
            // a protected one is, and the caller's other strategies run.
            let mock = MockAdb::default().on_shell(HOME_HANDLER_QUERY, &gtv_home_query());
            let log = mock.shell_log();
            let mut diagnostics = Vec::new();
            let roles = ActiveRoles {
                keyboard: Some(GTV_STOCK.into()),
                webview: None,
            };
            let takeover = stock_takeover(
                &mock,
                "serial",
                TARGET,
                GTV_STOCK,
                true,
                &roles,
                &Progress::Silent,
                &mut diagnostics,
            )
            .await;
            assert!(takeover.is_none());
            assert!(
                diagnostics.iter().any(|d| d.contains("keyboard in use")),
                "{diagnostics:?}"
            );
            assert!(!log
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.contains("disable-user")));
        }

        #[tokio::test]
        async fn persistent_setup_helper_is_disabled_before_reselecting_home() {
            const TARGET: &str = "com.example.launcher";
            for initially_active in [GTV_STOCK, TARGET] {
                let initial = format!("{initially_active}/.Home");
                let helper = format!("{WRAITH}/.Wraith");
                let mut home_answers = vec![initial.as_str()];
                home_answers.extend(vec![helper.as_str(); verify_poll_delays().len()]);
                home_answers.push("com.example.launcher/.MainActivity");
                let mock = MockAdb::default()
                    .on_shell(HOME_HANDLER_QUERY, &gtv_home_query())
                    .on_shell_failure(HOME_ROLE_HOLDERS, "Unknown command: get-role-holders")
                    .on_shell_seq(RESOLVE_HOME, &home_answers);
                let log = mock.shell_log();
                let state = state_with(mock);

                let result =
                    disable_stock_launcher_impl(&state, "serial", TARGET, &Progress::Silent)
                        .await
                        .unwrap();

                assert!(result.ok, "{:?}", result.last_error);
                assert_eq!(result.current_launcher.as_deref(), Some(TARGET));
                let calls = log.lock().unwrap();
                let stock_off = calls
                    .iter()
                    .position(|c| c == &format!("pm disable-user --user 0 {GTV_STOCK}"))
                    .unwrap();
                let helper_off = calls
                    .iter()
                    .position(|c| c == &format!("pm disable-user --user 0 {WRAITH}"))
                    .unwrap();
                let selected = calls
                    .iter()
                    .position(|c| {
                        c == &format!(
                            "cmd role add-role-holder --user 0 android.app.role.HOME {TARGET}"
                        )
                    })
                    .unwrap();
                assert_eq!(
                    calls[stock_off..helper_off]
                        .iter()
                        .filter(|c| *c == RESOLVE_HOME)
                        .count(),
                    verify_poll_delays().len()
                );
                assert!(stock_off < helper_off && helper_off < selected, "{calls:?}");
                assert!(calls[selected + 1..].iter().any(|c| c == RESOLVE_HOME));
                assert!(
                    !calls.iter().any(|c| c.starts_with("pm enable")),
                    "{calls:?}"
                );
            }
        }

        #[tokio::test]
        async fn persistent_setup_helper_fallback_restores_on_unconfirmed_home() {
            const TARGET: &str = "com.example.launcher";
            let helper = format!("{WRAITH}/.Wraith");
            let mut role_answers = vec![""; verify_poll_delays().len()];
            role_answers.push(TARGET);
            let mock = MockAdb::default()
                .on_shell(HOME_HANDLER_QUERY, &gtv_home_query())
                .on_shell_seq(HOME_ROLE_HOLDERS, &role_answers)
                .on_shell(RESOLVE_HOME, &helper);
            let log = mock.shell_log();

            let result = stock_takeover(
                &mock,
                "serial",
                TARGET,
                GTV_STOCK,
                true,
                &Default::default(),
                &Progress::Silent,
                &mut Vec::new(),
            )
            .await
            .unwrap();

            assert!(!result.ok);
            let calls = log.lock().unwrap();
            let helper_back = calls
                .iter()
                .position(|c| c == &format!("pm enable {WRAITH}"))
                .unwrap();
            let stock_back = calls
                .iter()
                .position(|c| c == &format!("pm enable {GTV_STOCK}"))
                .unwrap();
            assert!(helper_back < stock_back, "{calls:?}");
        }

        #[tokio::test]
        async fn persistent_setup_helper_is_left_alone_if_the_replacement_disappears() {
            let mock = MockAdb::default()
                .on_shell_seq(
                    HOME_HANDLER_QUERY,
                    &[
                        &gtv_home_query(),
                        &format!("packageName={GTV_STOCK}\npackageName={WRAITH}"),
                    ],
                )
                .on_shell_failure(HOME_ROLE_HOLDERS, "Unknown command: get-role-holders")
                .on_shell(RESOLVE_HOME, &format!("{WRAITH}/.Wraith"));
            let log = mock.shell_log();

            let result = stock_takeover(
                &mock,
                "serial",
                "com.example.launcher",
                GTV_STOCK,
                true,
                &Default::default(),
                &Progress::Silent,
                &mut Vec::new(),
            )
            .await
            .unwrap();

            assert!(!result.ok);
            let calls = log.lock().unwrap();
            assert!(
                !calls
                    .iter()
                    .any(|c| c == &format!("pm disable-user --user 0 {WRAITH}")),
                "{calls:?}"
            );
            assert!(
                calls.iter().any(|c| c == &format!("pm enable {GTV_STOCK}")),
                "{calls:?}"
            );
        }

        /// #157: disabling stock from the App List or Optimize while another
        /// launcher already holds Home turns Setup Wraith off with it.
        #[tokio::test]
        async fn a_generic_stock_disable_turns_the_paired_helper_off_too() {
            let mock = MockAdb::default()
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", "com.example.launcher")
                .on_shell("resolve-activity", "com.example.launcher/.MainActivity");
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = crate::commands::apps::disable_package_impl(&state, "serial", GTV_STOCK)
                .await
                .unwrap();

            let calls = log.lock().unwrap();
            assert!(res.ok, "{}", res.message);
            assert!(
                calls
                    .iter()
                    .any(|c| c == &format!("pm disable-user --user 0 {WRAITH}")),
                "helper left on with stock off: {calls:?}"
            );
        }

        /// A helper the TV reports as its keyboard stays on, and neither the
        /// Apps flow nor the Launcher takeover says it was disabled.
        #[tokio::test]
        async fn a_held_setup_helper_is_reported_left_on_not_disabled() {
            let mock = MockAdb::default()
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", "com.example.launcher")
                .on_shell("resolve-activity", "com.example.launcher/.MainActivity")
                .on_shell("default_input_method", &keyboard_is(WRAITH));
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = crate::commands::apps::disable_package_impl(&state, "serial", GTV_STOCK)
                .await
                .unwrap();

            assert!(!res.ok, "{}", res.message);
            assert!(res.partial, "stock landed, so this is partial");
            assert!(res.message.contains("was left on"), "{}", res.message);
            assert!(res.message.contains("keyboard in use"), "{}", res.message);
            assert!(!res.message.contains("disabled too"), "{}", res.message);
            let calls = log.lock().unwrap().clone();
            assert!(
                calls
                    .iter()
                    .any(|c| c == &format!("pm disable-user --user 0 {GTV_STOCK}")),
                "{calls:?}"
            );
            assert!(
                !calls
                    .iter()
                    .any(|c| c == &format!("pm disable-user --user 0 {WRAITH}")),
                "{calls:?}"
            );

            // The Launcher tab's takeover, with Home landing on the target.
            const TARGET: &str = "com.example.launcher";
            let initial = format!("{GTV_STOCK}/.Home");
            let landed = format!("{TARGET}/.MainActivity");
            let mut home_answers = vec![initial.as_str()];
            home_answers.extend(vec![landed.as_str(); verify_poll_delays().len() + 2]);
            let mock = MockAdb::default()
                .on_shell(HOME_HANDLER_QUERY, &gtv_home_query())
                .on_shell_failure(HOME_ROLE_HOLDERS, "Unknown command: get-role-holders")
                .on_shell_seq(RESOLVE_HOME, &home_answers)
                .on_shell("default_input_method", &keyboard_is(WRAITH));
            let log = mock.shell_log();
            let state = state_with(mock);
            let res = disable_stock_launcher_impl(&state, "serial", TARGET, &Progress::Silent)
                .await
                .unwrap();
            assert!(res.ok, "{:?}", res.last_error);
            let note = res.last_error.unwrap_or_default();
            assert!(note.contains("was left on"), "{note}");
            assert!(!log
                .lock()
                .unwrap()
                .iter()
                .any(|c| c == &format!("pm disable-user --user 0 {WRAITH}")));
        }

        /// #157: with no other launcher holding Home yet, the helper is left
        /// on (it may be the only Home left) and the user is told why.
        #[tokio::test]
        async fn a_generic_stock_disable_leaves_the_helper_on_without_another_home() {
            let mock = MockAdb::default()
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", "")
                .on_shell("resolve-activity", &format!("{WRAITH}/.SetupActivity"));
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = crate::commands::apps::disable_package_impl(&state, "serial", GTV_STOCK)
                .await
                .unwrap();

            let calls = log.lock().unwrap();
            assert!(
                !calls
                    .iter()
                    .any(|c| c == &format!("pm disable-user --user 0 {WRAITH}")),
                "helper disabled with no launcher to take Home: {calls:?}"
            );
            assert!(
                !res.ok && res.partial && res.message.contains("still enabled"),
                "{}",
                res.message
            );
            assert!(
                res.message.contains("Disable Setup Wraith"),
                "{}",
                res.message
            );
        }

        /// Setup Wraith takes Home after stock goes off and also holds the
        /// keyboard: both reasons are named, and Disable Setup Wraith, which
        /// would refuse it, isn't offered.
        #[tokio::test]
        async fn a_keyboard_helper_holding_home_names_both_reasons_it_stayed_on() {
            let mock = MockAdb::default()
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", "")
                .on_shell("resolve-activity", &format!("{WRAITH}/.SetupActivity"))
                .on_shell("default_input_method", &keyboard_is(WRAITH));
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = crate::commands::apps::disable_package_impl(&state, "serial", GTV_STOCK)
                .await
                .unwrap();

            assert!(!res.ok && res.partial, "{}", res.message);
            assert!(
                res.message.contains("no other launcher holds Home"),
                "{}",
                res.message
            );
            assert!(res.message.contains("keyboard in use"), "{}", res.message);
            assert!(
                !res.message.contains("Disable Setup Wraith"),
                "{}",
                res.message
            );
            assert!(!log
                .lock()
                .unwrap()
                .iter()
                .any(|c| c == &format!("pm disable-user --user 0 {WRAITH}")));
        }

        /// #158: "Enable & set default" on a disabled stock launcher brings
        /// its paired setup helper back as well.
        #[tokio::test]
        async fn enable_and_set_default_on_stock_re_enables_the_paired_helper() {
            let mock = MockAdb::default()
                .on_shell_seq(
                    "pm list packages -d",
                    &[
                        &format!("package:{GTV_STOCK}\npackage:{WRAITH}\n"),
                        &format!("package:{WRAITH}\n"),
                        &format!("package:{WRAITH}\n"),
                    ],
                )
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", GTV_STOCK)
                .on_shell("resolve-activity", &format!("{GTV_STOCK}/.Home"));
            let log = mock.shell_log();
            let state = state_with(mock);

            let _ =
                set_default_launcher_impl(&state, "serial", GTV_STOCK, false, &Progress::Silent)
                    .await
                    .unwrap();

            let calls = log.lock().unwrap();
            assert!(
                calls.iter().any(|c| c == &format!("pm enable {WRAITH}")),
                "stock re-enabled but its helper left off: {calls:?}"
            );
        }

        /// #158: App List / Optimize Restore re-enable stock through the
        /// shared enable command, and the helper follows.
        #[tokio::test]
        async fn the_shared_enable_command_restores_the_paired_helper() {
            let mock =
                MockAdb::default().on_shell("pm list packages -d", &format!("package:{WRAITH}\n"));
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = crate::commands::apps::enable_package_impl(&state, "serial", GTV_STOCK)
                .await
                .unwrap();

            let calls = log.lock().unwrap();
            assert!(res.ok, "{}", res.message);
            assert!(
                calls.iter().any(|c| c == &format!("pm enable {WRAITH}")),
                "stock back on but its helper left off: {calls:?}"
            );
        }

        /// The helper is never turned on while stock is still off: that is
        /// the state that takes the Home button away.
        #[tokio::test]
        async fn a_failed_stock_enable_never_turns_the_helper_on() {
            let mock = MockAdb::default()
                .on_shell(
                    "pm list packages -d",
                    &format!("package:{GTV_STOCK}\npackage:{WRAITH}\n"),
                )
                .on_shell_failure(&format!("pm enable {GTV_STOCK}"), "Error: denied")
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", "com.example.launcher")
                .on_shell("resolve-activity", "com.example.launcher/.MainActivity");
            let log = mock.shell_log();
            let state = state_with(mock);

            let _ =
                set_default_launcher_impl(&state, "serial", GTV_STOCK, false, &Progress::Silent)
                    .await
                    .unwrap();

            let calls = log.lock().unwrap();
            assert!(
                !calls.iter().any(|c| c == &format!("pm enable {WRAITH}")),
                "helper turned on while stock stayed off: {calls:?}"
            );
        }

        /// A helper that can't be re-enabled is reported even when the
        /// switch itself succeeded, so the UI can show it.
        #[tokio::test]
        async fn a_failed_helper_re_enable_is_visible_on_a_successful_switch() {
            let mock = MockAdb::default()
                .on_shell_seq(
                    "pm list packages -d",
                    &[
                        &format!("package:{GTV_STOCK}\npackage:{WRAITH}\n"),
                        &format!("package:{WRAITH}\n"),
                        &format!("package:{WRAITH}\n"),
                    ],
                )
                .on_shell_failure(&format!("pm enable {WRAITH}"), "Error: denied")
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", GTV_STOCK)
                .on_shell("resolve-activity", &format!("{GTV_STOCK}/.Home"));
            let state = state_with(mock);

            let res =
                set_default_launcher_impl(&state, "serial", GTV_STOCK, false, &Progress::Silent)
                    .await
                    .unwrap();

            assert!(res.ok, "{:?}", res.last_error);
            assert!(
                res.last_error
                    .as_deref()
                    .is_some_and(|e| e.contains("Re-enable Setup Wraith")),
                "{:?}",
                res.last_error
            );
        }

        /// #158: the Advanced picker enables a disabled stock launcher itself,
        /// so the helper must follow there too.
        #[tokio::test]
        async fn the_advanced_picker_restores_the_paired_helper_with_stock() {
            let mock = MockAdb::default()
                .on_shell_seq(
                    "pm list packages -d",
                    &[
                        &format!("package:{GTV_STOCK}\npackage:{WRAITH}\n"),
                        &format!("package:{WRAITH}\n"),
                        &format!("package:{WRAITH}\n"),
                    ],
                )
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", GTV_STOCK)
                .on_shell("resolve-activity", &format!("{GTV_STOCK}/.Home"));
            let log = mock.shell_log();
            let state = state_with(mock);

            let _ = set_home_any_impl(&state, "serial", GTV_STOCK, None)
                .await
                .unwrap();

            let calls = log.lock().unwrap();
            assert!(
                calls.iter().any(|c| c == &format!("pm enable {WRAITH}")),
                "stock enabled by the picker but its helper left off: {calls:?}"
            );
        }

        /// A stock enable whose helper can't follow is reported as not-ok, so
        /// Optimize and the App List show it instead of "Enabled".
        #[tokio::test]
        async fn a_shared_enable_with_a_failed_helper_restore_is_not_reported_as_done() {
            let mock = MockAdb::default()
                .on_shell("pm list packages -d", &format!("package:{WRAITH}\n"))
                .on_shell_failure(&format!("pm enable {WRAITH}"), "Error: denied");
            let state = state_with(mock);

            let res = crate::commands::apps::enable_package_impl(&state, "serial", GTV_STOCK)
                .await
                .unwrap();

            assert!(!res.ok, "{}", res.message);
            assert!(
                res.message.contains("Re-enable Setup Wraith"),
                "{}",
                res.message
            );
        }

        /// An unreadable "was stock disabled?" read is unknown, not "no": the
        /// helper is still restored once stock is confirmed enabled.
        #[tokio::test]
        async fn an_unreadable_stock_preflight_still_restores_the_helper() {
            let mock = MockAdb::default()
                .on_shell_seq(
                    "pm list packages -d",
                    &[
                        "Error: transient",
                        &format!("package:{WRAITH}\n"),
                        &format!("package:{WRAITH}\n"),
                    ],
                )
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", GTV_STOCK)
                .on_shell("resolve-activity", &format!("{GTV_STOCK}/.Home"));
            let log = mock.shell_log();
            let state = state_with(mock);

            let _ =
                set_default_launcher_impl(&state, "serial", GTV_STOCK, false, &Progress::Silent)
                    .await
                    .unwrap();

            let calls = log.lock().unwrap();
            assert!(
                calls.iter().any(|c| c == &format!("pm enable {WRAITH}")),
                "unknown preflight skipped the helper: {calls:?}"
            );
        }

        /// A disable whose reply was lost may still have landed: the device
        /// is asked, and the helper follows if stock is off.
        #[tokio::test]
        async fn a_landed_disable_with_a_lost_reply_still_settles_the_helper() {
            let mock = MockAdb::default()
                .on_shell_err(
                    &format!("pm disable-user --user 0 {GTV_STOCK}"),
                    "device offline",
                )
                .on_shell("pm list packages -d", &format!("package:{GTV_STOCK}\n"))
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", "com.example.launcher")
                .on_shell("resolve-activity", "com.example.launcher/.MainActivity");
            let log = mock.shell_log();
            let state = state_with(mock);

            let _ = crate::commands::apps::disable_package_impl(&state, "serial", GTV_STOCK).await;

            let calls = log.lock().unwrap();
            assert!(
                calls
                    .iter()
                    .any(|c| c == &format!("pm disable-user --user 0 {WRAITH}")),
                "stock off with the helper left on after a lost reply: {calls:?}"
            );
        }

        #[tokio::test]
        async fn unreadable_home_apps_never_leave_stock_off_with_the_helper_on() {
            let mock = MockAdb::default()
                .on_shell("add-role-holder", "Unknown command")
                .on_shell_failure("set-home-activity", "Error: no such activity")
                .on_shell_err("query-activities", "device offline")
                .on_shell_seq(
                    "resolve-activity",
                    &[
                        &format!("{GTV_STOCK}/.Home"),
                        &format!("{GTV_STOCK}/.Home"),
                        "com.example.launcher/.MainActivity",
                    ],
                );
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = set_default_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                true,
                &Progress::Silent,
            )
            .await
            .unwrap();

            let calls = log.lock().unwrap();
            let stock_off = calls
                .iter()
                .any(|c| c == &format!("pm disable-user --user 0 {GTV_STOCK}"));
            let stock_back = calls.iter().any(|c| c == &format!("pm enable {GTV_STOCK}"));
            assert!(
                !res.ok && (!stock_off || stock_back),
                "stock off with the helper unchecked: {calls:?} {:?}",
                res.last_error
            );
        }

        #[tokio::test]
        async fn an_empty_home_inventory_never_leaves_stock_off_with_the_helper_on() {
            let mock = MockAdb::default()
                .on_shell("add-role-holder", "Unknown command")
                .on_shell_failure("set-home-activity", "Error: no such activity")
                .on_shell("query-activities", "")
                .on_shell_seq(
                    "resolve-activity",
                    &[
                        &format!("{GTV_STOCK}/.Home"),
                        &format!("{GTV_STOCK}/.Home"),
                        "com.example.launcher/.MainActivity",
                    ],
                );
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = set_default_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                true,
                &Progress::Silent,
            )
            .await
            .unwrap();

            let calls = log.lock().unwrap();
            let stock_off = calls
                .iter()
                .any(|c| c == &format!("pm disable-user --user 0 {GTV_STOCK}"));
            let stock_back = calls.iter().any(|c| c == &format!("pm enable {GTV_STOCK}"));
            assert!(
                !res.ok && (!stock_off || stock_back),
                "stock off with the helper unchecked: {calls:?} {:?}",
                res.last_error
            );
        }

        #[tokio::test]
        async fn a_failed_stock_restore_after_a_helper_error_is_reported() {
            let query = format!(
                "    packageName={GTV_STOCK}\n    packageName={WRAITH}\n    packageName=com.example.launcher\n"
            );
            let mock = MockAdb::default()
                .on_shell("query-activities", &query)
                .on_shell("resolve-activity", "com.example.launcher/.MainActivity")
                .on_shell_failure(
                    "disable-user --user 0 com.google.android.tungsten",
                    "Failure: no",
                )
                .on_shell_failure(&format!("pm enable {GTV_STOCK}"), "Failure: no");
            let state = state_with(mock);

            let res = disable_stock_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                &Progress::Silent,
            )
            .await
            .unwrap();

            let error = res.last_error.unwrap_or_default();
            assert!(!res.ok);
            assert!(error.contains("may still be disabled"), "{error}");
            assert!(!error.contains("was re-enabled"), "{error}");
        }

        #[tokio::test]
        async fn helper_disable_re_enables_after_home_verification_fails() {
            let mock = MockAdb::default()
                .on_shell("query-activities", &gtv_home_query())
                .on_shell("get-role-holders", "")
                .on_shell("resolve-activity", &format!("{WRAITH}/.Wraith"));
            let log = mock.shell_log();
            let state = state_with(mock);
            let result = disable_setup_helper_impl(&state, "serial", WRAITH)
                .await
                .unwrap();
            assert!(!result.ok);
            assert!(
                result.message.contains("was re-enabled"),
                "{}",
                result.message
            );
            let calls = log.lock().unwrap();
            let disabled = calls
                .iter()
                .position(|c| c == &format!("pm disable-user --user 0 {WRAITH}"))
                .unwrap();
            let enabled = calls
                .iter()
                .position(|c| c == &format!("pm enable {WRAITH}"))
                .unwrap();
            assert!(disabled < enabled);
            assert!(calls[disabled + 1..enabled]
                .iter()
                .any(|c| c.contains("resolve-activity")));
        }

        #[tokio::test]
        async fn a_failed_helper_rollback_is_reported_not_called_re_enabled() {
            let query = format!(
                "  priority=0\n    packageName={WRAITH}\n  priority=0\n    packageName=com.example.launcher\n"
            );
            let mock = MockAdb::default()
                .on_shell("query-activities", &query)
                .on_shell("get-role-holders", "")
                .on_shell("resolve-activity", &format!("{WRAITH}/.Wraith"))
                .on_shell_failure("pm enable", "Failure: not allowed");
            let state = state_with(mock);

            let res = disable_setup_helper_impl(&state, "serial", WRAITH)
                .await
                .unwrap();

            assert!(!res.ok);
            assert!(
                res.message.contains("may still be disabled"),
                "{}",
                res.message
            );
            assert!(!res.message.contains("was re-enabled"), "{}", res.message);
        }

        #[tokio::test]
        async fn resolver_lag_then_target_confirms_without_rollback() {
            // The resolver can take a few polls to catch up after a
            // stock-disable takeover, showing a transient holder (Setup
            // Wraith) along the way — that's "still settling", not a
            // mismatch, and the loop must keep polling through it rather
            // than giving up.
            let mock = MockAdb::default()
                .on_shell("add-role-holder", "Unknown command")
                .on_shell_failure("set-home-activity", "Error: no such activity")
                .on_shell_seq(
                    "resolve-activity",
                    &[
                        "com.google.android.tvlauncher/.Home", // active_before
                        "com.google.android.tvlauncher/.Home", // fast-path quick check
                        "com.google.android.tvlauncher/.Home", // verify poll 1: still stock
                        "com.google.android.tungsten.setupwraith/.Wraith", // verify poll 2: transient
                        "com.example.launcher/.MainActivity",              // verify poll 3: landed
                    ],
                );
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = set_default_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                true,
                &Progress::Silent,
            )
            .await
            .unwrap();

            assert!(res.ok, "{:?}", res.last_error);
            assert_eq!(res.strategy.as_deref(), Some("disable_stock_takeover"));
            let calls = log.lock().unwrap();
            assert!(
                !calls
                    .iter()
                    .any(|c| c == "pm enable com.google.android.tvlauncher"),
                "must not roll back a switch that lands within the poll window: {calls:?}"
            );
        }

        #[tokio::test]
        async fn role_holder_confirms_through_a_stuck_resolver_value() {
            // Some builds update the HOME role's holder list before the
            // resolver catches up. The role naming the target is success on
            // its own, even while the resolver is still stuck on Setup
            // Wraith.
            let mock = MockAdb::default()
                .on_shell("add-role-holder", "Unknown command")
                .on_shell_failure("set-home-activity", "Error: no such activity")
                .on_shell_seq(
                    "resolve-activity",
                    &[
                        "com.google.android.tvlauncher/.Home", // active_before
                        "com.google.android.tvlauncher/.Home", // fast-path quick check
                        "com.google.android.tungsten.setupwraith/.Wraith", // stuck from here on
                    ],
                )
                .on_shell("get-role-holders", "com.example.launcher");
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = set_default_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                true,
                &Progress::Silent,
            )
            .await
            .unwrap();

            assert!(res.ok, "{:?}", res.last_error);
            assert_eq!(res.strategy.as_deref(), Some("disable_stock_takeover"));
            let calls = log.lock().unwrap();
            assert!(calls.iter().any(|c| c.contains("get-role-holders")));
            assert!(
                !calls
                    .iter()
                    .any(|c| c == "pm enable com.google.android.tvlauncher"),
                "role confirmation must not be second-guessed by a stale resolver read: {calls:?}"
            );
        }

        #[tokio::test]
        async fn rolls_back_only_when_stock_positively_still_holds_home() {
            // The negative case the polling has to preserve: if stock
            // genuinely never let go of HOME, that's a real failure and
            // stock must be restored.
            let mock = MockAdb::default()
                .on_shell("add-role-holder", "Unknown command")
                .on_shell_failure("set-home-activity", "Error: no such activity")
                .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = set_default_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                true,
                &Progress::Silent,
            )
            .await
            .unwrap();

            assert!(!res.ok);
            let calls = log.lock().unwrap();
            assert!(
                calls
                    .iter()
                    .any(|c| c == "pm enable com.google.android.tvlauncher"),
                "stock genuinely still holding Home must be restored: {calls:?}"
            );
        }

        #[tokio::test]
        async fn restores_stock_when_the_resolver_never_answers_during_verification() {
            // An unavailable resolver is not evidence that a replacement took
            // over Home — it is no evidence at all. Treating it like "some
            // other app landed" would leave a TV with stock disabled and
            // nothing confirmed to hand it Home back.
            let mock = MockAdb::default()
                .on_shell("add-role-holder", "Unknown command")
                .on_shell_failure("set-home-activity", "Error: no such activity")
                .on_shell_seq(
                    "resolve-activity",
                    &[
                        "com.google.android.tvlauncher/.Home", // active_before
                        "com.google.android.tvlauncher/.Home", // quick check after setters
                        "",                                    // every verify poll: unavailable
                    ],
                );
            let log = mock.shell_log();
            let state = state_with(mock);

            let res = set_default_launcher_impl(
                &state,
                "serial",
                "com.example.launcher",
                true,
                &Progress::Silent,
            )
            .await
            .unwrap();

            assert!(!res.ok);
            let calls = log.lock().unwrap();
            assert!(
                calls
                    .iter()
                    .any(|c| c == "pm enable com.google.android.tvlauncher"),
                "an unreadable resolver must restore stock, not leave it disabled: {calls:?}"
            );
        }
    }

    #[test]
    fn parses_home_handler_packages_from_resolveinfo() {
        let input = "Activity #0:\n  \
                     Priority=0 PreferredOrder=0 Match=0x108000 Specific=null\n  \
                     ActivityInfo:\n    \
                     name=com.spocky.projengmenu.ui.home.MainActivity\n    \
                     packageName=com.spocky.projengmenu\n    \
                     labelRes=0x7f0e0000\n\n\
                     Activity #1:\n  \
                     ActivityInfo:\n    \
                     name=com.google.android.tvlauncher.MainActivity\n    \
                     packageName=com.google.android.tvlauncher\n";
        let pkgs = parse_home_handler_packages(input);
        assert_eq!(
            pkgs,
            vec![
                "com.spocky.projengmenu".to_string(),
                "com.google.android.tvlauncher".to_string(),
            ]
        );
    }

    #[test]
    fn ignores_unrelated_lines_with_slashes_or_paths() {
        // /data/... should never be matched as a package. Only well-formed
        // `packageName=<pkg>` lines qualify.
        let input = "Path: /data/local/tmp\nResult: foo/bar\npackageName=com.example.foo\n";
        assert_eq!(
            parse_home_handler_packages(input),
            vec!["com.example.foo".to_string()]
        );
    }

    #[test]
    fn skips_fallback_home_activity_blocks_including_application_info() {
        let input = "2 activities found:\n  \
                     Activity #0:\n    \
                     ActivityInfo:\n      \
                     name=com.google.android.tvlauncher.MainActivity\n      \
                     packageName=com.google.android.tvlauncher\n      \
                     ApplicationInfo:\n        \
                     name=com.google.android.tvlauncher.App\n        \
                     packageName=com.google.android.tvlauncher\n  \
                     Activity #1:\n    \
                     ActivityInfo:\n      \
                     name=com.vendor.placeholder.FallbackHome\n      \
                     packageName=com.vendor.placeholder\n      \
                     ApplicationInfo:\n        \
                     name=com.vendor.placeholder.App\n        \
                     packageName=com.vendor.placeholder\n  \
                     Activity #2:\n    \
                     ActivityInfo:\n      \
                     name=com.android.tv.settings.system.FallbackHome\n      \
                     packageName=com.android.tv.settings\n      \
                     ApplicationInfo:\n        \
                     name=com.android.tv.settings.TvSettingsApplication\n        \
                     packageName=com.android.tv.settings\n";
        let pkgs = parse_home_handler_packages(input);
        assert!(pkgs.iter().all(|p| p == "com.google.android.tvlauncher"));
        assert!(!pkgs.is_empty());
    }

    const COMPONENTS_QUERY: &str = "query-activities --components";
    const HANDLERS_QUERY: &str = "query-activities -a";

    #[tokio::test]
    async fn set_home_any_refuses_honestly_for_an_app_without_a_home_screen() {
        // YouTube declares only LEANBACK_LAUNCHER. The device lists the stock
        // launcher as its only HOME component, so the answer is "doesn't
        // declare a Home screen" — and nothing may be disabled on the way.
        let mock = MockAdb::default()
            .on_shell(
                COMPONENTS_QUERY,
                "com.google.android.tvlauncher/.MainActivity",
            )
            .on_shell("add-role-holder", "Error: not a home app")
            .on_shell("set-home-activity", "Error: component not found")
            .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_home_any_impl(&state, "serial", "com.google.android.youtube.tv", None)
            .await
            .unwrap();
        assert!(!res.ok);
        assert_eq!(res.declares_home, Some(false));
        assert!(!res.stock_holds_home);
        assert!(
            res.message.contains("doesn't declare a Home screen"),
            "{}",
            res.message
        );
        let calls = log.lock().unwrap();
        assert!(
            !calls.iter().any(|c| c.contains("disable")),
            "picking an app must never disable anything: {calls:?}"
        );
    }

    #[tokio::test]
    async fn set_home_any_reports_stock_holding_home_without_taking_it_over() {
        let mock = MockAdb::default()
            .on_shell(
                COMPONENTS_QUERY,
                "com.google.android.tvlauncher/.MainActivity\ncom.spocky.projengmenu/.ui.home.HomeActivity",
            )
            .on_shell("add-role-holder", "Success")
            .on_shell("set-home-activity", "Success")
            .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_home_any_impl(&state, "serial", "com.spocky.projengmenu", None)
            .await
            .unwrap();
        assert!(!res.ok);
        assert_eq!(res.declares_home, Some(true));
        assert!(res.stock_holds_home);
        assert!(
            res.message.contains("Disable stock launcher"),
            "{}",
            res.message
        );
        let calls = log.lock().unwrap();
        assert!(calls
            .iter()
            .any(|c| c.ends_with("com.spocky.projengmenu/.ui.home.HomeActivity")));
        assert!(!calls.iter().any(|c| c.contains("disable")), "{calls:?}");
    }

    #[tokio::test]
    async fn set_home_any_succeeds_when_home_verifies_and_tries_the_given_activity_first() {
        let mock = MockAdb::default()
            .on_shell(COMPONENTS_QUERY, "")
            .on_shell("add-role-holder", "Unknown command: role")
            .on_shell("set-home-activity", "Success")
            .on_shell("resolve-activity", "com.example.home/.Custom");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = set_home_any_impl(&state, "serial", "com.example.home", Some(".Custom"))
            .await
            .unwrap();
        assert!(res.ok, "{}", res.message);
        // An empty query answers nothing: unknown, not "doesn't declare".
        assert_eq!(res.declares_home, None);
        let calls = log.lock().unwrap();
        let first_setter = calls
            .iter()
            .find(|c| c.contains("set-home-activity"))
            .expect("a setter ran");
        assert!(
            first_setter.ends_with("com.example.home/.Custom"),
            "{first_setter}"
        );
    }

    #[tokio::test]
    async fn set_home_any_rejects_injected_activity_names() {
        let mock = MockAdb::default();
        let log = mock.shell_log();
        let state = state_with(mock);
        for bad in [".Main; reboot", "a b", ".", "com..x", ".1Main"] {
            let res = set_home_any_impl(&state, "serial", "com.example.home", Some(bad))
                .await
                .unwrap();
            assert!(!res.ok, "{bad:?} accepted");
        }
        assert!(log.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn disable_stock_refuses_when_the_target_has_no_home_screen() {
        // The TV must never be left with no Home screen: a target that isn't
        // an enabled HOME handler would leave stock as the only one.
        let mock = MockAdb::default()
            .on_shell(
                HANDLERS_QUERY,
                "    packageName=com.google.android.tvlauncher",
            )
            .on_shell("resolve-activity", "com.google.android.tvlauncher/.Home");
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = disable_stock_launcher_impl(
            &state,
            "serial",
            "com.google.android.youtube.tv",
            &Progress::Silent,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(
            res.last_error
                .as_deref()
                .is_some_and(|e| e.contains("doesn't declare a Home screen")),
            "{:?}",
            res.last_error
        );
        let calls = log.lock().unwrap();
        assert!(
            !calls.iter().any(|c| c.contains("disable-user")),
            "{calls:?}"
        );
    }

    #[tokio::test]
    async fn disable_stock_refuses_a_settings_recovery_handler() {
        for target in crate::engine::launcher::safe_home_handlers() {
            let state = state_with(MockAdb::default());
            let res = disable_stock_launcher_impl(&state, "serial", target, &Progress::Silent)
                .await
                .unwrap();
            assert!(!res.ok, "{target} must never take over Home");
        }
    }

    #[tokio::test]
    async fn disable_stock_refuses_a_stock_target() {
        let state = state_with(MockAdb::default());
        let res = disable_stock_launcher_impl(
            &state,
            "serial",
            "com.google.android.tvlauncher",
            &Progress::Silent,
        )
        .await
        .unwrap();
        assert!(!res.ok);
    }

    #[tokio::test]
    async fn disable_stock_hands_home_over_when_stock_holds_it() {
        let mock = MockAdb::default()
            .on_shell(
                HANDLERS_QUERY,
                "    packageName=com.google.android.tvlauncher\n    packageName=com.spocky.projengmenu",
            )
            .on_shell_seq(
                "resolve-activity",
                &[
                    "com.google.android.tvlauncher/.Home",
                    "com.spocky.projengmenu/.Home",
                ],
            );
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = disable_stock_launcher_impl(
            &state,
            "serial",
            "com.spocky.projengmenu",
            &Progress::Silent,
        )
        .await
        .unwrap();
        assert!(res.ok, "{:?}", res.last_error);
        let calls = log.lock().unwrap();
        assert!(calls
            .iter()
            .any(|c| c == "pm disable-user --user 0 com.google.android.tvlauncher"));
        assert!(
            !calls.iter().any(|c| c.starts_with("pm enable")),
            "{calls:?}"
        );
    }

    #[tokio::test]
    async fn protection_behind_the_active_target_keeps_precautionary_restore_and_readback() {
        let stock = "com.google.android.tvlauncher";
        let target = "com.spocky.projengmenu";
        let raw = "java.lang.SecurityException: Cannot disable a protected package: com.google.android.tvlauncher";
        let mock = MockAdb::default()
            .on_shell(
                HANDLERS_QUERY,
                "packageName=com.google.android.tvlauncher\npackageName=com.spocky.projengmenu",
            )
            .on_shell_seq(
                "resolve-activity",
                &[
                    "com.spocky.projengmenu/.Home",
                    "com.google.android.tvlauncher/.Home",
                ],
            )
            .on_shell(
                "pm disable-user --user 0 com.google.android.tvlauncher",
                raw,
            )
            .on_shell("pm enable com.google.android.tvlauncher", raw);
        let log = mock.shell_log();
        let result =
            disable_stock_launcher_impl(&state_with(mock), "synthetic", target, &Progress::Silent)
                .await
                .unwrap();
        assert!(!result.ok);
        assert_eq!(result.current_launcher.as_deref(), Some(stock));
        let error = result.last_error.unwrap();
        assert!(
            error.contains("This firmware explicitly rejected"),
            "{error}"
        );
        assert!(error.contains(raw) && error.contains("Re-enabling the stock launcher failed"));
        let calls = log.lock().unwrap();
        let disable = calls
            .iter()
            .position(|c| c == "pm disable-user --user 0 com.google.android.tvlauncher")
            .unwrap();
        let restore = calls
            .iter()
            .position(|c| c == "pm enable com.google.android.tvlauncher")
            .unwrap();
        assert!(disable < restore);
        assert!(calls[restore + 1..]
            .iter()
            .any(|c| c.contains("resolve-activity")));
    }

    #[tokio::test]
    async fn disable_stock_behind_the_active_target_restores_if_home_moves() {
        // Target already holds Home; stock is disabled behind it. If Home then
        // stops resolving to the target, stock comes back.
        let mock = MockAdb::default()
            .on_shell(
                HANDLERS_QUERY,
                "    packageName=com.google.android.tvlauncher\n    packageName=com.spocky.projengmenu",
            )
            .on_shell_seq(
                "resolve-activity",
                &[
                    "com.spocky.projengmenu/.Home",
                    "com.android.tv.settings/.FallbackHome",
                ],
            );
        let log = mock.shell_log();
        let state = state_with(mock);

        let res = disable_stock_launcher_impl(
            &state,
            "serial",
            "com.spocky.projengmenu",
            &Progress::Silent,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        let calls = log.lock().unwrap();
        assert!(calls
            .iter()
            .any(|c| c == "pm disable-user --user 0 com.google.android.tvlauncher"));
        assert!(calls
            .iter()
            .any(|c| c == "pm enable com.google.android.tvlauncher"));
    }

    // -----------------------------------------------------------------------
    // Fire OS launcher tests (sim::SimAdb + MockAdb)
    // -----------------------------------------------------------------------

    const PROJECTIVY_PKG: &str = "com.spocky.projengmenu";
    const PROJECTIVY_SVC: &str =
        "com.spocky.projengmenu/com.spocky.projengmenu.services.ProjectivyAccessibilityService";
    const TALKBACK_SVC: &str =
        "com.google.android.marvin.talkback/com.google.android.marvin.talkback.TalkBackService";

    fn test_projectivy_fixture() -> &'static (Vec<u8>, String, LauncherCatalog) {
        static FIXTURE: std::sync::OnceLock<(Vec<u8>, String, LauncherCatalog)> =
            std::sync::OnceLock::new();
        FIXTURE.get_or_init(|| {
            let (apk, hash) =
                crate::engine::apk_verify::tests::build_test_signed_apk(PROJECTIVY_PKG);
            let mut cat = launchers().clone();
            for entry in &mut cat.custom {
                if entry.package == PROJECTIVY_PKG {
                    if let Some(fire_os) = entry.fire_os.as_mut() {
                        fire_os.apk_signer_sha256 = vec![hash.clone()];
                    }
                }
            }
            (apk, hash, cat)
        })
    }

    fn test_catalog() -> &'static LauncherCatalog {
        &test_projectivy_fixture().2
    }

    fn sim_fire_tv(serial: &str, with_projectivy: bool) -> crate::adb::sim::Device {
        use crate::adb::sim::{Device, Package};
        let mut dev = Device::new(serial);
        dev.props
            .insert("ro.product.manufacturer".into(), "Amazon".into());
        dev.props.insert("ro.product.model".into(), "AFTKRT".into());
        dev.props
            .insert("ro.serialno".into(), "G071K80912340ABC".into());
        dev.add_package(
            "com.amazon.tv.launcher",
            Package {
                system: true,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        );
        dev.home.components.push(crate::adb::sim::HomeComponent {
            package: "com.amazon.tv.launcher".into(),
            class: "com.amazon.tv.launcher.ui.HomeActivity_vNext".into(),
            priority: 0,
        });
        if with_projectivy {
            dev.add_home_app(
                PROJECTIVY_PKG,
                "com.spocky.projengmenu.ui.home.MainActivity",
                0,
            );
            dev.binary_files.insert(
                format!("/data/app/~~sim/{PROJECTIVY_PKG}-1/base.apk"),
                test_projectivy_fixture().0.clone(),
            );
        }
        dev
    }

    fn state_with_sim(dev: crate::adb::sim::Device) -> (AppState, tempfile::TempDir) {
        state_with_sim_faults(dev, Vec::new())
    }

    /// A shell fault that fails `matches` `times` times, after letting `after`
    /// matches through.
    fn shell_fault(matches: &str, after: u32, times: u32) -> crate::adb::sim::FaultRule {
        crate::adb::sim::FaultRule {
            serial: None,
            scope: crate::adb::sim::FaultScope::Shell,
            matches: matches.into(),
            effect: crate::adb::sim::FaultEffect::Fail {
                stdout: String::new(),
                stderr: "simulated failure".into(),
                exit_code: 1,
            },
            times: Some(times),
            after,
            fired: 0,
        }
    }

    fn state_with_sim_faults(
        dev: crate::adb::sim::Device,
        faults: Vec<crate::adb::sim::FaultRule>,
    ) -> (AppState, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let sim = crate::adb::sim::SimulatedAdb::empty();
        {
            let serial = dev.serial.clone();
            let mut w = sim.world();
            w.add_device(dev);
            w.attach(&serial, &serial, crate::adb::sim::TransportState::Device);
            w.faults = faults;
        }
        let state = AppState::new(
            std::sync::Arc::new(sim),
            AppListBundle::default(),
            dir.path().to_path_buf(),
        )
        .with_entitlement(crate::license::Entitlement::Pro);
        (state, dir)
    }

    #[tokio::test]
    async fn fire_os_status_detects_fire_tv_edition_shield_and_unknown() {
        // Amazon AFT* stick.
        let (state, _dir) = state_with_sim(sim_fire_tv("10.0.0.10:5555", true));
        let status = fire_os_launcher_status_impl(&state, "10.0.0.10:5555")
            .await
            .unwrap();
        assert_eq!(status.fire_os, FireOsEvidence::FireOs);
        assert!(status.settings_readable);
        assert_eq!(status.active_launcher, None);
        assert_eq!(status.accessibility_enabled, Some(false));

        // Fire TV Edition from another maker (Insignia) detected via com.amazon.tv.launcher.
        let mut insignia = crate::adb::sim::Device::new("10.0.0.11:5555");
        insignia
            .props
            .insert("ro.product.manufacturer".into(), "Insignia".into());
        insignia
            .props
            .insert("ro.product.model".into(), "NS-50DF710NA21".into());
        insignia.add_package(
            "com.amazon.tv.launcher",
            crate::adb::sim::Package {
                system: true,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        );
        let (state, _dir) = state_with_sim(insignia);
        let status = fire_os_launcher_status_impl(&state, "10.0.0.11:5555")
            .await
            .unwrap();
        assert_eq!(status.fire_os, FireOsEvidence::FireOs);

        // NVIDIA Shield -> NotFireOs.
        let mut shield = crate::adb::sim::Device::new("10.0.0.12:5555");
        shield
            .props
            .insert("ro.product.manufacturer".into(), "NVIDIA".into());
        shield
            .props
            .insert("ro.product.model".into(), "SHIELD Android TV".into());
        shield.add_package(
            "com.google.android.tvlauncher",
            crate::adb::sim::Package {
                system: true,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        );
        let (state, _dir) = state_with_sim(shield);
        let status = fire_os_launcher_status_impl(&state, "10.0.0.12:5555")
            .await
            .unwrap();
        assert_eq!(status.fire_os, FireOsEvidence::NotFireOs);

        // Unreadable props and packages -> Unknown (never claims Fire OS or Not Fire OS).
        let empty = crate::adb::sim::Device::new("10.0.0.13:5555");
        let (state, _dir) = state_with_sim(empty);
        let status = fire_os_launcher_status_impl(&state, "10.0.0.13:5555")
            .await
            .unwrap();
        assert_eq!(status.fire_os, FireOsEvidence::Unknown);
    }

    #[tokio::test]
    async fn fire_os_enable_preserves_other_services_and_undo_restores_cleanly() {
        // Case 1: another accessibility service (TalkBack) is already enabled.
        let mut dev = sim_fire_tv("fire:5555", true);
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("enabled_accessibility_services".into(), TALKBACK_SVC.into());
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "1".into());
        let (state, _dir) = state_with_sim(dev);

        let enabled = enable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(enabled.ok, "{}", enabled.message);
        assert_eq!(enabled.active_launcher.as_deref(), Some(PROJECTIVY_PKG));
        assert_eq!(enabled.accessibility_enabled, Some(true));
        assert_eq!(
            enabled.enabled_services,
            vec![TALKBACK_SVC.to_string(), PROJECTIVY_SVC.to_string()]
        );

        // Status reflects Projectivy active and registered.
        let status = fire_os_launcher_status_with_catalog(&state, "fire:5555", test_catalog())
            .await
            .unwrap();
        assert_eq!(status.active_launcher.as_deref(), Some(PROJECTIVY_PKG));
        assert_eq!(
            status.registered_launchers,
            vec![PROJECTIVY_PKG.to_string()]
        );
        assert!(status.restore_pending_launchers.is_empty());

        // Undo removes ONLY Projectivy and leaves TalkBack + accessibility_enabled=1 intact.
        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert_eq!(undone.active_launcher, None);
        assert_eq!(undone.enabled_services, vec![TALKBACK_SVC.to_string()]);
        assert_eq!(undone.accessibility_enabled, Some(true));

        // Case 2: no prior services and accessibility_enabled was off (0/null).
        // Enabling turns accessibility_enabled to 1; undo restores it back to 0.
        let (state, _dir) = state_with_sim(sim_fire_tv("fire2:5555", true));
        let enabled = enable_fire_os_launcher_with_catalog(
            &state,
            "fire2:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(enabled.ok, "{}", enabled.message);
        assert_eq!(enabled.accessibility_enabled, Some(true));
        assert_eq!(enabled.enabled_services, vec![PROJECTIVY_SVC.to_string()]);

        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire2:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert_eq!(undone.active_launcher, None);
        assert!(undone.enabled_services.is_empty());
        assert_eq!(undone.accessibility_enabled, Some(false));

        // Case 3: accessibility_enabled was ALREADY 1 with empty service list before we touched it.
        // Undo must NOT flip accessibility_enabled to 0 because we didn't turn it on.
        let mut dev3 = sim_fire_tv("fire3:5555", true);
        dev3.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "1".into());
        let (state, _dir) = state_with_sim(dev3);
        let enabled = enable_fire_os_launcher_with_catalog(
            &state,
            "fire3:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(enabled.ok, "{}", enabled.message);
        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire3:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert!(undone.enabled_services.is_empty());
        assert_eq!(undone.accessibility_enabled, Some(true));
    }

    #[tokio::test]
    async fn fire_os_enable_fails_when_readback_omits_component_or_target_missing() {
        // Missing Projectivy -> refused before writing settings.
        let (state, _dir) = state_with_sim(sim_fire_tv("fire:5555", false));
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.message.contains("isn't installed"), "{}", res.message);

        // Launcher without fire_os config -> refused.
        let (state, _dir) = state_with_sim(sim_fire_tv("fire:5555", true));
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            "me.efesser.flauncher",
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(
            res.message.contains("Fire OS accessibility configuration"),
            "{}",
            res.message
        );

        // Repackaged / unpinned APK already installed on the TV -> refused before
        // touching any accessibility setting.
        let mut rogue_dev = sim_fire_tv("fire-rogue:5555", true);
        let (rogue_apk, _) =
            crate::engine::apk_verify::tests::build_test_signed_apk(PROJECTIVY_PKG);
        rogue_dev.binary_files.insert(
            format!("/data/app/~~sim/{PROJECTIVY_PKG}-1/base.apk"),
            rogue_apk,
        );
        let (state, _dir) = state_with_sim(rogue_dev);
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire-rogue:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok, "repackaged APK must be refused");
        assert!(
            res.message.contains("signature verification"),
            "{}",
            res.message
        );
        assert_eq!(
            read_setting(&state, "fire-rogue:5555", "enabled_accessibility_services").await,
            "null"
        );
        assert_eq!(
            read_setting(&state, "fire-rogue:5555", "accessibility_enabled").await,
            "null"
        );

        // Read-back drops the component (Fire OS ignored the settings put) -> reports ok=false.
        let mut dev = sim_fire_tv("fire-drop:5555", true);
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "0".into());
        let (state, _dir) = state_with_sim_faults(
            dev,
            vec![crate::adb::sim::FaultRule {
                serial: None,
                scope: crate::adb::sim::FaultScope::Shell,
                matches: "settings put secure enabled_accessibility_services".into(),
                effect: crate::adb::sim::FaultEffect::Fail {
                    stdout: String::new(),
                    stderr: String::new(),
                    exit_code: 0,
                },
                times: Some(1),
                after: 0,
                fired: 0,
            }],
        );
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire-drop:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok, "read-back omitting component must fail");
        assert!(res.message.contains("read-back"), "{}", res.message);
    }

    async fn read_setting(state: &AppState, serial: &str, key: &str) -> String {
        state
            .adb_snapshot()
            .await
            .shell(serial, &format!("settings get secure {key}"))
            .await
            .unwrap()
            .stdout
            .trim()
            .to_string()
    }

    fn fire_tv_tracked(serial: &str) -> home_tracking::TrackedDevice<'_> {
        home_tracking::TrackedDevice {
            serial,
            hardware_id: Some("G071K80912340ABC"),
        }
    }

    #[tokio::test]
    async fn fire_os_enable_readback_failure_rolls_back_and_clears_the_record() {
        // Preflight reads accessibility_enabled once; the read-back after the
        // writes fails.
        let (state, _dir) = state_with_sim_faults(
            sim_fire_tv("fire:5555", true),
            vec![shell_fault(READ_ACCESSIBILITY_ENABLED, 1, 1)],
        );
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok, "{}", res.message);
        assert!(
            res.message.contains("put back as they were"),
            "{}",
            res.message
        );
        assert_eq!(res.active_launcher, None);
        assert_eq!(
            read_setting(&state, "fire:5555", "accessibility_enabled").await,
            "0"
        );
        assert_eq!(
            read_setting(&state, "fire:5555", "enabled_accessibility_services").await,
            "null"
        );
        let comp = test_catalog()
            .fire_os_config(PROJECTIVY_PKG)
            .unwrap()
            .accessibility_service
            .clone();
        assert!(!home_tracking::did_we_turn_on_fire_os_accessibility(
            &state.data_dir,
            fire_tv_tracked("fire:5555"),
            &comp
        )
        .await
        .unwrap());
    }

    #[tokio::test]
    async fn fire_os_enable_unconfirmed_rollback_keeps_record_and_exposes_restore_pending() {
        // The read-back fails, and so does the rollback's write of
        // accessibility_enabled 0, so it stays on while the component is gone.
        // Status must surface restore_pending_launchers so the UI offers Finish undo.
        let (state, _dir) = state_with_sim_faults(
            sim_fire_tv("fire:5555", true),
            vec![
                shell_fault(READ_ACCESSIBILITY_ENABLED, 1, 1),
                shell_fault("settings put secure accessibility_enabled 0", 0, 1),
            ],
        );
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok, "{}", res.message);
        assert!(res.message.contains("Couldn't confirm"), "{}", res.message);
        assert_eq!(
            read_setting(&state, "fire:5555", "accessibility_enabled").await,
            "1"
        );
        let comp = test_catalog()
            .fire_os_config(PROJECTIVY_PKG)
            .unwrap()
            .accessibility_service
            .clone();
        assert!(home_tracking::did_we_turn_on_fire_os_accessibility(
            &state.data_dir,
            fire_tv_tracked("fire:5555"),
            &comp
        )
        .await
        .unwrap());

        let status = fire_os_launcher_status_with_catalog(&state, "fire:5555", test_catalog())
            .await
            .unwrap();
        assert_eq!(status.active_launcher, None);
        assert!(status.registered_launchers.is_empty());
        assert_eq!(
            status.restore_pending_launchers,
            vec![PROJECTIVY_PKG.to_string()]
        );

        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert_eq!(undone.accessibility_enabled, Some(false));
        assert_eq!(
            read_setting(&state, "fire:5555", "accessibility_enabled").await,
            "0"
        );
        assert!(!home_tracking::did_we_turn_on_fire_os_accessibility(
            &state.data_dir,
            fire_tv_tracked("fire:5555"),
            &comp
        )
        .await
        .unwrap());
        let status_after =
            fire_os_launcher_status_with_catalog(&state, "fire:5555", test_catalog())
                .await
                .unwrap();
        assert!(status_after.restore_pending_launchers.is_empty());
    }

    #[tokio::test]
    async fn fire_os_enable_readback_failure_restores_global_off_for_registered_inactive_launcher()
    {
        let comp = test_catalog()
            .fire_os_config(PROJECTIVY_PKG)
            .unwrap()
            .accessibility_service
            .clone();
        let mut dev = sim_fire_tv("fire-reg:5555", true);
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("enabled_accessibility_services".into(), comp.clone());
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "0".into());

        let (state, _dir) =
            state_with_sim_faults(dev, vec![shell_fault(READ_ACCESSIBILITY_ENABLED, 1, 1)]);
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire-reg:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok, "{}", res.message);
        assert!(
            res.message.contains("put back as they were"),
            "{}",
            res.message
        );
        // Rollback must restore accessibility_enabled=0 while preserving the
        // pre-existing component registration.
        assert_eq!(
            read_setting(&state, "fire-reg:5555", "accessibility_enabled").await,
            "0"
        );
        assert_eq!(
            read_setting(&state, "fire-reg:5555", "enabled_accessibility_services").await,
            comp
        );
    }

    #[tokio::test]
    async fn fire_os_disable_keeps_record_and_skips_global_write_when_enabled_unreadable() {
        let comp = test_catalog()
            .fire_os_config(PROJECTIVY_PKG)
            .unwrap()
            .accessibility_service
            .clone();
        let mut dev = sim_fire_tv("fire-unreadable-en:5555", true);
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("enabled_accessibility_services".into(), comp.clone());
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "1".into());
        let (state, _dir) =
            state_with_sim_faults(dev, vec![shell_fault(READ_ACCESSIBILITY_ENABLED, 0, 2)]);
        home_tracking::record_fire_os_accessibility_turned_on(
            &state.data_dir,
            fire_tv_tracked("fire-unreadable-en:5555"),
            &comp,
        )
        .await
        .unwrap();

        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire-unreadable-en:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert!(undone.message.contains("Finish undo"), "{}", undone.message);
        assert_eq!(
            read_setting(
                &state,
                "fire-unreadable-en:5555",
                "enabled_accessibility_services"
            )
            .await,
            "null"
        );
        // Because accessibility_enabled could not be read, undo must NOT have
        // written 0 and MUST retain the ownership record for retry.
        assert_eq!(
            read_setting(&state, "fire-unreadable-en:5555", "accessibility_enabled").await,
            "1"
        );
        assert!(home_tracking::did_we_turn_on_fire_os_accessibility(
            &state.data_dir,
            fire_tv_tracked("fire-unreadable-en:5555"),
            &comp
        )
        .await
        .unwrap());
    }

    #[tokio::test]
    async fn fire_os_enable_and_disable_reject_hardware_identity_change_before_mutation() {
        // 1. Enable: hardware ID changes to a different verified TV between
        //    APK verification and the locked preflight -> refused without writes.
        let (state, _dir) = state_with_sim_faults(
            sim_fire_tv("fire-swap:5555", true),
            vec![crate::adb::sim::FaultRule {
                serial: None,
                scope: crate::adb::sim::FaultScope::Shell,
                matches: HARDWARE_ID_READ.into(),
                effect: crate::adb::sim::FaultEffect::Fail {
                    stdout: "G071OTHER9999999\n".into(),
                    stderr: String::new(),
                    exit_code: 0,
                },
                times: Some(1),
                after: 1,
                fired: 0,
            }],
        );
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire-swap:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok, "{}", res.message);
        assert!(
            res.message.contains("hardware identity changed"),
            "{}",
            res.message
        );
        assert_eq!(
            read_setting(&state, "fire-swap:5555", "enabled_accessibility_services").await,
            "null"
        );
        assert_eq!(
            read_setting(&state, "fire-swap:5555", "accessibility_enabled").await,
            "null"
        );

        // 2. Disable: hardware ID changes between lock probe and locked preflight.
        let mut dev2 = sim_fire_tv("fire-swap-undo:5555", true);
        dev2.settings.get_mut("secure").unwrap().insert(
            "enabled_accessibility_services".into(),
            PROJECTIVY_SVC.into(),
        );
        dev2.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "1".into());
        let (state2, _dir2) = state_with_sim_faults(
            dev2,
            vec![crate::adb::sim::FaultRule {
                serial: None,
                scope: crate::adb::sim::FaultScope::Shell,
                matches: HARDWARE_ID_READ.into(),
                effect: crate::adb::sim::FaultEffect::Fail {
                    stdout: "G071OTHER9999999\n".into(),
                    stderr: String::new(),
                    exit_code: 0,
                },
                times: Some(1),
                after: 1,
                fired: 0,
            }],
        );
        let undo = disable_fire_os_launcher_with_catalog(
            &state2,
            "fire-swap-undo:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!undo.ok, "{}", undo.message);
        assert!(
            undo.message.contains("hardware identity changed"),
            "{}",
            undo.message
        );
        assert_eq!(
            read_setting(
                &state2,
                "fire-swap-undo:5555",
                "enabled_accessibility_services"
            )
            .await,
            PROJECTIVY_SVC
        );

        // 3. Disable: positively confirmed non-Fire-OS device (Shield) is refused
        //    without mutating its accessibility services.
        let mut shield = crate::adb::sim::Device::new("shield-undo:5555");
        shield
            .props
            .insert("ro.product.manufacturer".into(), "NVIDIA".into());
        shield
            .props
            .insert("ro.product.model".into(), "SHIELD Android TV".into());
        shield
            .props
            .insert("ro.serialno".into(), "SHIELD123456".into());
        shield.add_package(
            "com.google.android.tvlauncher",
            crate::adb::sim::Package {
                system: true,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        );
        shield.settings.get_mut("secure").unwrap().insert(
            "enabled_accessibility_services".into(),
            PROJECTIVY_SVC.into(),
        );
        shield
            .settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "1".into());
        let (state3, _dir3) = state_with_sim(shield);
        let undo_shield = disable_fire_os_launcher_with_catalog(
            &state3,
            "shield-undo:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!undo_shield.ok, "{}", undo_shield.message);
        assert!(
            undo_shield.message.contains("isn't Fire OS"),
            "{}",
            undo_shield.message
        );
        assert_eq!(
            read_setting(
                &state3,
                "shield-undo:5555",
                "enabled_accessibility_services"
            )
            .await,
            PROJECTIVY_SVC
        );
    }

    #[tokio::test]
    async fn fire_os_registered_inactive_unidentified_tv_and_corrupt_tracking_behave_safely() {
        // 1. Registered but inactive (accessibility_enabled=0): active is None,
        //    registered_launchers still contains Projectivy so Turn off stays reachable.
        let mut dev = sim_fire_tv("fire-inactive:5555", true);
        dev.settings.get_mut("secure").unwrap().insert(
            "enabled_accessibility_services".into(),
            PROJECTIVY_SVC.into(),
        );
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "0".into());
        let (state, _dir) = state_with_sim(dev);
        let status =
            fire_os_launcher_status_with_catalog(&state, "fire-inactive:5555", test_catalog())
                .await
                .unwrap();
        assert_eq!(status.active_launcher, None);
        assert_eq!(
            status.registered_launchers,
            vec![PROJECTIVY_PKG.to_string()]
        );
        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire-inactive:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert!(undone.enabled_services.is_empty());

        // 2. Unidentified TV (no ro.serialno): undo removes the component and
        //    preserves accessibility_enabled with a plain explanation.
        let mut no_id = sim_fire_tv("fire-noid:5555", true);
        no_id.props.remove("ro.serialno");
        let (state, _dir) = state_with_sim(no_id);
        let enabled = enable_fire_os_launcher_with_catalog(
            &state,
            "fire-noid:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(enabled.ok, "{}", enabled.message);
        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire-noid:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert!(undone.enabled_services.is_empty());
        assert_eq!(undone.accessibility_enabled, Some(true));
        assert!(
            undone.message.contains("hardware ID couldn't be verified"),
            "{}",
            undone.message
        );

        // 3. Corrupt tracking file: enable fails closed BEFORE mutating the TV.
        let (state, _dir) = state_with_sim(sim_fire_tv("fire-corrupt:5555", true));
        std::fs::write(
            state.data_dir.join("fire-os-accessibility.json"),
            "{corrupt json",
        )
        .unwrap();
        let res = enable_fire_os_launcher_with_catalog(
            &state,
            "fire-corrupt:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(res.message.contains("undo record"), "{}", res.message);
        assert_eq!(
            read_setting(
                &state,
                "fire-corrupt:5555",
                "enabled_accessibility_services"
            )
            .await,
            "null"
        );
        assert_eq!(
            read_setting(&state, "fire-corrupt:5555", "accessibility_enabled").await,
            "null"
        );
    }

    #[tokio::test]
    async fn fire_os_enable_refuses_a_device_without_fire_os_evidence() {
        // NVIDIA Shield with Projectivy installed: not Fire OS.
        let mut shield = crate::adb::sim::Device::new("shield:5555");
        shield
            .props
            .insert("ro.product.manufacturer".into(), "NVIDIA".into());
        shield
            .props
            .insert("ro.product.model".into(), "SHIELD Android TV".into());
        shield.add_home_app(
            PROJECTIVY_PKG,
            "com.spocky.projengmenu.ui.home.MainActivity",
            0,
        );
        // A Fire tablet (Amazon, KF*) without Amazon's TV launcher.
        let mut tablet = crate::adb::sim::Device::new("tablet:5555");
        tablet
            .props
            .insert("ro.product.manufacturer".into(), "Amazon".into());
        tablet
            .props
            .insert("ro.product.model".into(), "KFTRWI".into());
        tablet.add_home_app(
            PROJECTIVY_PKG,
            "com.spocky.projengmenu.ui.home.MainActivity",
            0,
        );
        for (dev, serial) in [(shield, "shield:5555"), (tablet, "tablet:5555")] {
            let (state, _dir) = state_with_sim(dev);
            let res = enable_fire_os_launcher_impl(&state, serial, PROJECTIVY_PKG)
                .await
                .unwrap();
            assert!(!res.ok, "{serial}: {}", res.message);
            assert!(
                res.message.contains("didn't report Fire OS"),
                "{serial}: {}",
                res.message
            );
            assert_eq!(
                read_setting(&state, serial, "enabled_accessibility_services").await,
                "null"
            );
            assert_eq!(
                read_setting(&state, serial, "accessibility_enabled").await,
                "null"
            );
        }
    }

    #[tokio::test]
    async fn fire_os_status_is_unknown_when_the_package_read_fails() {
        // A Fire TV Edition set with a non-AFT model is only identified by
        // Amazon's launcher, so a failed package read can't say "not Fire OS".
        let mut hisense = crate::adb::sim::Device::new("hisense:5555");
        hisense
            .props
            .insert("ro.product.manufacturer".into(), "Hisense".into());
        hisense
            .props
            .insert("ro.product.model".into(), "55QD6QF".into());
        hisense.add_package(
            "com.amazon.tv.launcher",
            crate::adb::sim::Package {
                system: true,
                enabled: true,
                installed: true,
                updated_on_data: false,
            },
        );
        let (state, _dir) = state_with_sim_faults(
            hisense,
            vec![shell_fault(super::super::LIST_PACKAGES, 0, 1)],
        );
        let status = fire_os_launcher_status_impl(&state, "hisense:5555")
            .await
            .unwrap();
        assert_eq!(status.fire_os, FireOsEvidence::Unknown);
        assert!(!status.settings_readable);

        // With the read working again it is identified.
        let status = fire_os_launcher_status_impl(&state, "hisense:5555")
            .await
            .unwrap();
        assert_eq!(status.fire_os, FireOsEvidence::FireOs);
    }

    #[tokio::test]
    async fn fire_os_undo_leaves_accessibility_on_for_system_features() {
        // Magnification is on: undo removes Projectivy but leaves
        // accessibility_enabled on, says why, and keeps the record.
        let mut dev = sim_fire_tv("fire:5555", true);
        dev.settings.get_mut("secure").unwrap().insert(
            "accessibility_display_magnification_enabled".into(),
            "1".into(),
        );
        let (state, _dir) = state_with_sim(dev);
        let enabled = enable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(enabled.ok, "{}", enabled.message);
        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert!(undone.enabled_services.is_empty());
        assert_eq!(undone.accessibility_enabled, Some(true));
        assert!(
            undone.message.contains("magnification"),
            "{}",
            undone.message
        );
        let comp = test_catalog()
            .fire_os_config(PROJECTIVY_PKG)
            .unwrap()
            .accessibility_service
            .clone();
        assert!(home_tracking::did_we_turn_on_fire_os_accessibility(
            &state.data_dir,
            fire_tv_tracked("fire:5555"),
            &comp
        )
        .await
        .unwrap());

        // A feature that can't be read also leaves it on.
        let (state, _dir) = state_with_sim_faults(
            sim_fire_tv("fire2:5555", true),
            vec![shell_fault(
                "settings get secure high_text_contrast_enabled",
                0,
                1,
            )],
        );
        let enabled = enable_fire_os_launcher_with_catalog(
            &state,
            "fire2:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(enabled.ok, "{}", enabled.message);
        let undone = disable_fire_os_launcher_with_catalog(
            &state,
            "fire2:5555",
            PROJECTIVY_PKG,
            test_catalog(),
        )
        .await
        .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert_eq!(undone.accessibility_enabled, Some(true));
        assert!(
            undone.message.contains("couldn't be read"),
            "{}",
            undone.message
        );
    }

    #[tokio::test]
    async fn amazon_launcher_is_never_disabled_on_any_launcher_path() {
        // 1. disable_launcher_impl refuses com.amazon.tv.launcher before touching ADB.
        let mock = MockAdb::default();
        let log = mock.shell_log();
        let res = disable_launcher_impl(&state_with(mock), "fire:5555", "com.amazon.tv.launcher")
            .await
            .unwrap();
        assert!(!res.ok);
        assert!(
            log.lock()
                .unwrap()
                .iter()
                .all(|c| !c.contains("pm disable-user")),
            "must never send pm disable-user for Amazon launcher"
        );

        // 2. disable_stock_launcher_impl refuses and explains Fire OS keeps it enabled.
        let mock = MockAdb::default().on_shell(
            HANDLERS_QUERY,
            "packageName=com.amazon.tv.launcher\npackageName=com.spocky.projengmenu",
        );
        let log = mock.shell_log();
        let res = disable_stock_launcher_impl(
            &state_with(mock),
            "fire:5555",
            PROJECTIVY_PKG,
            &Progress::Silent,
        )
        .await
        .unwrap();
        assert!(!res.ok);
        assert!(
            res.last_error
                .as_deref()
                .unwrap_or("")
                .contains("protected list"),
            "{:?}",
            res.last_error
        );
        assert!(
            log.lock()
                .unwrap()
                .iter()
                .all(|c| !c.contains("pm disable-user")),
            "must never send pm disable-user for Amazon launcher"
        );

        // 3. stock_takeover returns None immediately without issuing any command.
        let (script, log) = ScriptedAdb::new(vec![]);
        let res = stock_takeover(
            &script,
            "fire:5555",
            PROJECTIVY_PKG,
            "com.amazon.tv.launcher",
            true,
            &Default::default(),
            &Progress::Silent,
            &mut Vec::new(),
        )
        .await;
        assert!(res.is_none());
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn verify_launcher_apk_file_checks_package_and_pinned_signer() {
        use crate::engine::apk_verify::{tests::build_test_signed_apk, ApkVerifyError};

        let (apk_bytes, cert_hash) = build_test_signed_apk(PROJECTIVY_PKG);
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), &apk_bytes).unwrap();

        // Matching package + matching pinned signer succeeds.
        let verified =
            verify_launcher_apk_file(tmp.path(), PROJECTIVY_PKG, std::slice::from_ref(&cert_hash))
                .unwrap();
        assert_eq!(verified.package, PROJECTIVY_PKG);
        assert_eq!(verified.signer_sha256, cert_hash);

        // Signer mismatch refused cleanly (also what verify_catalog_launcher_apk hits on a rogue APK).
        let err = verify_catalog_launcher_apk(tmp.path(), PROJECTIVY_PKG).unwrap_err();
        assert!(err.contains("signing certificate"), "{err}");

        // Package mismatch refused cleanly.
        let err = verify_launcher_apk_file(
            tmp.path(),
            "com.other.launcher",
            std::slice::from_ref(&cert_hash),
        )
        .unwrap_err();
        assert!(matches!(err, ApkVerifyError::PackageMismatch { .. }));
    }

    #[test]
    fn catalog_pin_is_the_real_projectivy_signing_certificate() {
        use sha2::{Digest, Sha256};
        let cert = include_bytes!("../engine/fixtures/projectivy-signer-4.74.der");
        let digest: String = Sha256::digest(cert)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let pins = &launchers()
            .fire_os_config(PROJECTIVY_PKG)
            .expect("Projectivy has a Fire OS config")
            .apk_signer_sha256;
        assert!(pins.contains(&digest), "{digest} not in {pins:?}");
    }

    #[tokio::test]
    async fn fire_os_enable_is_pro_gated_while_undo_stays_free() {
        let mut dev = sim_fire_tv("fire-free:5555", true);
        dev.settings.get_mut("secure").unwrap().insert(
            "enabled_accessibility_services".into(),
            PROJECTIVY_SVC.into(),
        );
        dev.settings
            .get_mut("secure")
            .unwrap()
            .insert("accessibility_enabled".into(), "1".into());
        let dir = tempfile::tempdir().unwrap();
        let sim = crate::adb::sim::SimulatedAdb::empty();
        {
            let serial = dev.serial.clone();
            let mut w = sim.world();
            w.add_device(dev);
            w.attach(&serial, &serial, crate::adb::sim::TransportState::Device);
        }
        let free_state = AppState::new(
            std::sync::Arc::new(sim),
            AppListBundle::default(),
            dir.path().to_path_buf(),
        )
        .with_entitlement(crate::license::Entitlement::Free);

        // Enable requires Pro.
        let err = enable_fire_os_launcher_impl(&free_state, "fire-free:5555", PROJECTIVY_PKG)
            .await
            .unwrap_err();
        assert!(err.starts_with("LOCKED:"), "{err}");

        // Undo stays ungated (free) so recovery always works.
        let undone = disable_fire_os_launcher_impl(&free_state, "fire-free:5555", PROJECTIVY_PKG)
            .await
            .unwrap();
        assert!(undone.ok, "{}", undone.message);
        assert!(undone.enabled_services.is_empty());
    }
}
