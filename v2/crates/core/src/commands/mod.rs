//! Tauri command handlers — the thin bridge between the frontend and the
//! engine + ADB driver. Per architectural commitment #1, no business logic
//! lives here; commands fetch facts via the ADB driver, hand them to the
//! engine for decision-making, and return the result.

pub mod apps;
pub mod devices;
pub mod diagnostics;
pub mod files;
pub mod fire_os;
pub mod health;
pub mod home_tracking;
pub mod input;
pub mod launcher;
pub mod license;
pub mod loader;
pub mod logcat;
pub mod mac_address;
pub mod optimize;
pub mod reboot;
pub mod recovery;
pub mod screenshot;
pub mod shell;
pub mod snapshot;
pub mod state;
pub mod telemetry;
pub mod tuning;
pub mod tv_companion;
mod verification;
pub mod wake;

pub use license::license_info;
pub use state::{AppState, FreeDisableStatus};

/// Setting keys must match `[A-Za-z0-9._-]+` — all real Android setting keys
/// do. Anything else (spaces, semicolons, `$`, backticks, …) would be
/// interpolated verbatim into a `settings` command and re-parsed by the
/// device shell. Shared by the tweaks writer and snapshot apply — one
/// implementation so the security check can't drift.
pub(crate) fn is_valid_setting_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Package reads scoped to user 0, the user every package action targets
/// (#233). Unscoped, a TV with a second user (a Google TV kids profile) also
/// lists apps installed only for that user.
pub(crate) const LIST_PACKAGES: &str = "pm list packages --user 0";
pub(crate) const LIST_DISABLED_PACKAGES: &str = "pm list packages -d --user 0";
pub(crate) const LIST_THIRD_PARTY_PACKAGES: &str = "pm list packages -3 --user 0";

/// `LIST_DISABLED_PACKAGES` narrowed to `package`.
pub(crate) fn list_disabled_package(package: &str) -> String {
    format!("{LIST_DISABLED_PACKAGES} {package}")
}

/// Single-quote a value for the device-side shell — the standard `'\''`
/// idiom (same as `quote_path` in files.rs). Spaces and all shell
/// metacharacters inside the value are inert once wrapped.
pub(crate) fn quote_shell_arg(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Test-only ADB driver + state builder, shared across command unit tests.
/// Lets a test stub `adb`/`shell` output by substring and run a command's
/// reusable `_impl` against it without a real device.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use crate::adb::{AdbDriver, AdbError, AdbOutput, AdbResult};
    use crate::engine::AppListBundle;

    use super::AppState;

    /// One canned response. `Ok` returns it as stdout (exit 0); `Err` makes the
    /// call return a typed `AdbError` so command error branches get exercised.
    enum Reply {
        Ok(String),
        /// Stdout plus an explicit exit code — a command that answered and
        /// still exited nonzero, like `pm has-feature` saying "false".
        Code(String, i32),
        Output(AdbOutput),
        Err(String),
    }

    /// A substring rule plus its (possibly sequenced) responses. `cursor`
    /// advances per matching call and sticks on the last reply, so a single
    /// needle can hand back different outputs across calls — needed to model a
    /// resolver whose answer changes after a `pm disable-user`.
    struct Rule {
        needle: String,
        replies: Vec<Reply>,
        cursor: AtomicUsize,
    }

    impl Rule {
        fn single(needle: &str, reply: Reply) -> Self {
            Self {
                needle: needle.into(),
                replies: vec![reply],
                cursor: AtomicUsize::new(0),
            }
        }
    }

    #[derive(Default)]
    pub struct MockAdb {
        shell_rules: Vec<Rule>,
        serial_shell_rules: Vec<(String, Rule)>,
        raw_rules: Vec<Rule>,
        shell_log: Arc<Mutex<Vec<String>>>,
        raw_log: Arc<Mutex<Vec<String>>>,
        no_host_server: bool,
        progress: crate::adb::ScanConnectionProgress,
    }

    impl MockAdb {
        /// Report no host server, as the built-in engine does.
        pub fn without_host_server(mut self) -> Self {
            self.no_host_server = true;
            self
        }
        /// What `scan_connection_progress` reports.
        pub fn with_progress(mut self, progress: crate::adb::ScanConnectionProgress) -> Self {
            self.progress = progress;
            self
        }
        /// Like `on_shell`, but only for calls against `serial`. Checked before
        /// the serial-agnostic rules.
        pub fn on_shell_for(mut self, serial: &str, needle: &str, stdout: &str) -> Self {
            self.serial_shell_rules.push((
                serial.into(),
                Rule::single(needle, Reply::Ok(stdout.into())),
            ));
            self
        }
        /// Return `stdout` for any `shell` whose command contains `needle`.
        pub fn on_shell(mut self, needle: &str, stdout: &str) -> Self {
            self.shell_rules
                .push(Rule::single(needle, Reply::Ok(stdout.into())));
            self
        }
        /// Return `stdout` *and* a nonzero `exit_code` for matching `shell`
        /// calls: the call succeeded at the process level and produced output,
        /// but the last command in it exited nonzero. Distinct from
        /// `on_shell_err`, which never delivers stdout at all.
        pub fn on_shell_exit(mut self, needle: &str, stdout: &str, exit_code: i32) -> Self {
            self.shell_rules
                .push(Rule::single(needle, Reply::Code(stdout.into(), exit_code)));
            self
        }
        pub fn on_shell_output(mut self, needle: &str, output: AdbOutput) -> Self {
            self.shell_rules
                .push(Rule::single(needle, Reply::Output(output)));
            self
        }
        /// Make matching `shell` calls fail with a typed `AdbError` carrying
        /// `err_message` — the subprocess-failure branch (nonzero exit).
        pub fn on_shell_err(mut self, needle: &str, err_message: &str) -> Self {
            self.shell_rules
                .push(Rule::single(needle, Reply::Err(err_message.into())));
            self
        }
        /// Matching `shell` calls return Ok but with output that trips
        /// `shell_reported_failure()` — how `pm`/`cmd` report errors without a
        /// nonzero exit. Pass a `stdout` containing "Failure"/"Error". Distinct
        /// name from `on_shell` keeps the intent legible at the call site.
        pub fn on_shell_failure(self, needle: &str, stdout: &str) -> Self {
            self.on_shell(needle, stdout)
        }
        /// Hand back `responses` in order for successive matching `shell` calls,
        /// sticking on the last once exhausted.
        pub fn on_shell_seq(mut self, needle: &str, responses: &[&str]) -> Self {
            self.shell_rules.push(Rule {
                needle: needle.into(),
                replies: responses.iter().map(|s| Reply::Ok((*s).into())).collect(),
                cursor: AtomicUsize::new(0),
            });
            self
        }
        /// Like `on_shell_seq`, where an `Err` is a typed `AdbError` carrying
        /// that message — so a test can say "fails once, then works".
        pub fn on_shell_results(mut self, needle: &str, responses: &[Result<&str, &str>]) -> Self {
            self.shell_rules.push(Rule {
                needle: needle.into(),
                replies: responses
                    .iter()
                    .map(|r| match r {
                        Ok(out) => Reply::Ok((*out).into()),
                        Err(msg) => Reply::Err((*msg).into()),
                    })
                    .collect(),
                cursor: AtomicUsize::new(0),
            });
            self
        }
        /// Answer a checked batch of `cmds`, however many shell calls
        /// [`crate::adb::shell_checked_batch`] splits it into: `sections[i]`
        /// is read `i`'s output and exit status.
        pub fn on_checked_reads(mut self, cmds: &[&str], sections: &[(&str, i32)]) -> Self {
            use crate::adb::{BATCH_SEPARATOR, BATCH_STATUS};
            assert_eq!(cmds.len(), sections.len());
            let mut next = sections.iter();
            for call in crate::adb::checked_batch_commands(cmds) {
                let reads = call.matches(BATCH_STATUS).count();
                let reply = next
                    .by_ref()
                    .take(reads)
                    .map(|(out, status)| format!("{out}\n{BATCH_STATUS}{status}\n"))
                    .collect::<Vec<_>>()
                    .join(&format!("\n{BATCH_SEPARATOR}\n"));
                self = self.on_shell(&call, &reply);
            }
            self
        }
        /// Return `stdout` for any `raw` whose joined args contain `needle`.
        pub fn on_raw(mut self, needle: &str, stdout: &str) -> Self {
            self.raw_rules
                .push(Rule::single(needle, Reply::Ok(stdout.into())));
            self
        }
        pub fn on_raw_exit(mut self, needle: &str, stdout: &str, exit_code: i32) -> Self {
            self.raw_rules
                .push(Rule::single(needle, Reply::Code(stdout.into(), exit_code)));
            self
        }
        /// Hand back replies in order for successive matching `raw` calls,
        /// sticking on the last once exhausted. `Ok` is stdout, `Err` is an
        /// `AdbError` message — so a test can say "fails twice, then works".
        pub fn on_raw_seq(mut self, needle: &str, responses: &[Result<&str, &str>]) -> Self {
            self.raw_rules.push(Rule {
                needle: needle.into(),
                replies: responses
                    .iter()
                    .map(|r| match r {
                        Ok(out) => Reply::Ok((*out).into()),
                        Err(msg) => Reply::Err((*msg).into()),
                    })
                    .collect(),
                cursor: AtomicUsize::new(0),
            });
            self
        }
        /// Make matching `raw` calls fail with a typed `AdbError`.
        pub fn on_raw_err(mut self, needle: &str, err_message: &str) -> Self {
            self.raw_rules
                .push(Rule::single(needle, Reply::Err(err_message.into())));
            self
        }
        /// Shared handle to the recorded `shell` command log. Grab it before
        /// moving the mock into `state_with`, then assert on side-effect
        /// commands (e.g. that a revert `pm enable` was — or wasn't — issued).
        pub fn shell_log(&self) -> Arc<Mutex<Vec<String>>> {
            Arc::clone(&self.shell_log)
        }
        /// Shared handle to the recorded raw ADB argument log. Tests use this
        /// to prove commands did not issue an implicit follow-up invocation.
        pub fn raw_log(&self) -> Arc<Mutex<Vec<String>>> {
            Arc::clone(&self.raw_log)
        }
    }

    fn ok(stdout: String) -> AdbResult<AdbOutput> {
        Ok(AdbOutput {
            stdout,
            stderr: String::new(),
            exit_code: Some(0),
        })
    }

    /// First-match-wins across rules in registration order, advancing the
    /// matched rule's cursor. Unmatched calls succeed with empty stdout, so
    /// existing tests that register no rules keep their default behavior.
    fn reply_for(rules: &[Rule], haystack: &str) -> AdbResult<AdbOutput> {
        for rule in rules {
            if haystack.contains(rule.needle.as_str()) {
                let idx = rule
                    .cursor
                    .fetch_add(1, Ordering::Relaxed)
                    .min(rule.replies.len() - 1);
                return match &rule.replies[idx] {
                    Reply::Output(out) => Ok(out.clone()),
                    Reply::Ok(out) => ok(out.clone()),
                    Reply::Code(out, code) => Ok(AdbOutput {
                        stdout: out.clone(),
                        stderr: String::new(),
                        exit_code: Some(*code),
                    }),
                    Reply::Err(msg) => Err(AdbError::NonZeroExit {
                        code: Some(1),
                        stderr: msg.clone(),
                    }),
                };
            }
        }
        ok(String::new())
    }

    #[async_trait]
    impl AdbDriver for MockAdb {
        async fn scan_connection_progress(&self) -> crate::adb::ScanConnectionProgress {
            self.progress.clone()
        }
        fn uses_host_server(&self) -> bool {
            !self.no_host_server
        }
        async fn shell_bounded(
            &self,
            serial: &str,
            command: &str,
        ) -> AdbResult<crate::adb::driver::BoundedShellOutput> {
            let output = self.shell(serial, command).await?;
            Ok(crate::adb::driver::BoundedShellOutput {
                stdout: output.stdout,
                stderr: output.stderr,
                exit_code: output.exit_code,
                termination: crate::adb::driver::ShellTermination::Completed,
            })
        }
        async fn raw(&self, args: &[&str]) -> AdbResult<AdbOutput> {
            let command = args.join(" ");
            self.raw_log.lock().unwrap().push(command.clone());
            reply_for(&self.raw_rules, &command)
        }
        async fn shell(&self, serial: &str, command: &str) -> AdbResult<AdbOutput> {
            self.shell_log.lock().unwrap().push(command.to_string());
            let for_serial = self
                .serial_shell_rules
                .iter()
                .find(|(s, rule)| s == serial && command.contains(rule.needle.as_str()));
            if let Some((_, rule)) = for_serial {
                return match &rule.replies[0] {
                    Reply::Output(out) => Ok(out.clone()),
                    Reply::Ok(out) => ok(out.clone()),
                    Reply::Code(out, code) => Ok(AdbOutput {
                        stdout: out.clone(),
                        stderr: String::new(),
                        exit_code: Some(*code),
                    }),
                    Reply::Err(msg) => Err(AdbError::NonZeroExit {
                        code: Some(1),
                        stderr: msg.clone(),
                    }),
                };
            }
            reply_for(&self.shell_rules, command)
        }
    }

    pub fn state_with(mock: MockAdb) -> AppState {
        AppState::new(
            Arc::new(mock),
            AppListBundle::default(),
            std::env::temp_dir(),
        )
        .with_entitlement(crate::license::Entitlement::Pro)
    }
}
