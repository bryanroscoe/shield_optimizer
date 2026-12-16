//! Batched device-side shell invocation.
//!
//! On the desktop driver each `adb shell` call is a process spawn; on the
//! mobile driver every call is serialized behind a single TCP connection, so
//! N separate reads cost N × Wi-Fi RTT for zero concurrency.
//! `batch_command` folds them into one invocation whose stdout `split_batch`
//! cuts back apart on a sentinel.

/// Marker echoed between sub-commands. Deliberately long and prefixed so it
/// cannot collide with real `dumpsys` / `pm` / `df` output.
pub const BATCH_SEPARATOR: &str = "__SHIELDOPT_SEP__";
pub const BATCH_STATUS: &str = "__SHIELDOPT_STATUS__";

/// Longest command one batched shell call may carry. Older adb host servers
/// and older `adbd` builds refuse a service request over 1024 bytes ("service
/// name too long", "bad service name length (1878)"), and the request is the
/// command plus its prefix (`shell:`, or `shell,v2,raw:` on the built-in
/// engine) and a terminator. 960 leaves room for both. A batch longer than this
/// is split into several shell calls by [`shell_checked_batch`] and
/// [`shell_batch`], whose output reads exactly like one call's.
pub const MAX_BATCH_COMMAND_BYTES: usize = 960;

/// Group `cmds`, in order, into the fewest runs whose `build` fits
/// [`MAX_BATCH_COMMAND_BYTES`]. A single command too long on its own still gets
/// a run of its own: splitting it would change what it does.
fn chunk_commands<'a>(cmds: &[&'a str], build: impl Fn(&[&str]) -> String) -> Vec<Vec<&'a str>> {
    let mut chunks: Vec<Vec<&'a str>> = Vec::new();
    let mut current: Vec<&'a str> = Vec::new();
    for cmd in cmds {
        current.push(cmd);
        if current.len() > 1 && build(&current).len() > MAX_BATCH_COMMAND_BYTES {
            current.pop();
            chunks.push(std::mem::take(&mut current));
            current.push(cmd);
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// One shell call of a split batch: how many reads it carries, and its command.
type Call = (usize, String);

fn checked_calls(cmds: &[&str]) -> Vec<Call> {
    chunk_commands(cmds, checked_batch_command)
        .iter()
        .map(|chunk| (chunk.len(), checked_batch_command(chunk)))
        .collect()
}

fn unchecked_command(chunk: &[&str]) -> String {
    format!("{}; true", batch_command(chunk))
}

fn unchecked_calls(cmds: &[&str]) -> Vec<Call> {
    chunk_commands(cmds, unchecked_command)
        .iter()
        .map(|chunk| (chunk.len(), unchecked_command(chunk)))
        .collect()
}

/// [`checked_batch_command`] split into shell commands that each fit
/// [`MAX_BATCH_COMMAND_BYTES`] (unless one read alone is longer).
pub fn checked_batch_commands(cmds: &[&str]) -> Vec<String> {
    checked_calls(cmds)
        .into_iter()
        .map(|(_, call)| call)
        .collect()
}

/// [`batch_command`] plus a trailing `true`, split the same way. The `true`
/// makes each call's exit status say only that the shell ran: a batch
/// otherwise reports its last read's status, which is an answer (`pm
/// has-feature` exits 1 for "no"), not a failure of the batch.
pub fn batch_commands(cmds: &[&str]) -> Vec<String> {
    unchecked_calls(cmds)
        .into_iter()
        .map(|(_, call)| call)
        .collect()
}

/// Exactly `reads` sections of one call's stdout, so a call that came back
/// short can't shift a later call's sections into its slots. A missing
/// section is empty: [`split_batch`] reads it as nothing, and
/// [`parse_checked_batch`] as a read that did not complete.
fn exact_sections(stdout: &str, reads: usize) -> String {
    let mut sections: Vec<&str> = stdout.split(BATCH_SEPARATOR).take(reads).collect();
    sections.resize(reads, "");
    sections.join(BATCH_SEPARATOR)
}

/// Run `calls` in order and join their stdout with [`BATCH_SEPARATOR`], so
/// the result parses like the output of one batched call. Stops at the first
/// call that fails, which fails the whole read as one call would; a call
/// before the last that exits nonzero fails it too. The exit code is the
/// first nonzero one any call reported.
async fn run_joined(
    adb: &dyn super::AdbDriver,
    serial: &str,
    calls: &[Call],
) -> super::AdbResult<super::AdbOutput> {
    let mut joined = super::AdbOutput {
        stdout: String::new(),
        stderr: String::new(),
        exit_code: Some(0),
    };
    for (i, (reads, call)) in calls.iter().enumerate() {
        let out = adb.shell(serial, call).await?;
        if out.exit_code != Some(0) && i + 1 < calls.len() {
            // Its first line, bounded: the rest is the reads' own output.
            let combined = out.combined();
            let detail: String = combined
                .trim()
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(200)
                .collect();
            return Err(super::AdbError::NonZeroExit {
                code: out.exit_code,
                stderr: format!(
                    "batched read {} of {} ended early: {detail}",
                    i + 1,
                    calls.len()
                ),
            });
        }
        if i > 0 {
            joined.stdout.push_str(BATCH_SEPARATOR);
            if !out.stderr.is_empty() && !joined.stderr.is_empty() {
                joined.stderr.push('\n');
            }
        }
        joined.stdout.push_str(&exact_sections(&out.stdout, *reads));
        joined.stderr.push_str(&out.stderr);
        if joined.exit_code == Some(0) {
            joined.exit_code = out.exit_code;
        }
    }
    Ok(joined)
}

fn empty_output() -> super::AdbOutput {
    super::AdbOutput {
        stdout: String::new(),
        stderr: String::new(),
        exit_code: Some(0),
    }
}

/// Run `cmds` as a checked batch ([`checked_batch_command`]), in as many
/// shell calls as [`MAX_BATCH_COMMAND_BYTES`] needs. The stdout parses with
/// [`parse_checked_batch`] the same as one call's. A batch that fits is one
/// call with exactly the command [`checked_batch_command`] builds; no reads
/// is no call.
pub async fn shell_checked_batch(
    adb: &dyn super::AdbDriver,
    serial: &str,
    cmds: &[&str],
) -> super::AdbResult<super::AdbOutput> {
    match checked_calls(cmds).as_slice() {
        [] => Ok(empty_output()),
        [(_, one)] => adb.shell(serial, one).await,
        calls => run_joined(adb, serial, calls).await,
    }
}

/// Run `cmds` as an unchecked batch ([`batch_commands`]: each call ends in
/// `true`), in as many shell calls as [`MAX_BATCH_COMMAND_BYTES`] needs. The
/// stdout splits with [`split_batch`] the same as one call's; no reads is no
/// call.
pub async fn shell_batch(
    adb: &dyn super::AdbDriver,
    serial: &str,
    cmds: &[&str],
) -> super::AdbResult<super::AdbOutput> {
    match unchecked_calls(cmds).as_slice() {
        [] => Ok(empty_output()),
        [(_, one)] => adb.shell(serial, one).await,
        calls => run_joined(adb, serial, calls).await,
    }
}

pub fn checked_batch_command(cmds: &[&str]) -> String {
    cmds.iter()
        .map(|cmd| format!("({cmd}) 2>/dev/null; printf '\\n{BATCH_STATUS}%s\\n' $?"))
        .collect::<Vec<_>>()
        .join(&format!("; echo {BATCH_SEPARATOR}; "))
}

/// Split a checked batch into `(status, body)` pairs without discarding stdout
/// when a sub-command exits nonzero (e.g. `ping` packet loss or DNS failures).
pub fn parse_checked_batch_raw(output: &str, n: usize) -> Result<Vec<(i32, String)>, String> {
    let raw: Vec<_> = output.split(BATCH_SEPARATOR).collect();
    if raw.len() != n {
        return Err("Incomplete device response. Retry the read.".into());
    }
    raw.iter()
        .enumerate()
        .map(|(i, section)| {
            let (body, status) = section.rsplit_once(BATCH_STATUS).ok_or_else(|| {
                format!("Device read {} did not complete. Retry the read.", i + 1)
            })?;
            let status: i32 = status
                .trim()
                .parse()
                .map_err(|_| format!("Invalid status for device read {}.", i + 1))?;
            Ok((status, body.trim_matches(['\n', '\r']).to_string()))
        })
        .collect()
}

/// One section of a checked batch, preserving its device-side exit status so
/// optional reads can distinguish a failed command from an empty success.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedSection {
    pub stdout: String,
    pub status: i32,
}

/// Required reads must distinguish an empty successful list from a failed
/// command. Optional reads still need a completion marker to detect truncation.
pub fn parse_checked_batch_sections(
    output: &str,
    n: usize,
    required: &[usize],
) -> Result<Vec<CheckedSection>, String> {
    parse_checked_batch_raw(output, n)?
        .into_iter()
        .enumerate()
        .map(|(i, (status, body))| {
            if status != 0 && required.contains(&i) {
                return Err(format!(
                    "Device read {} failed (exit {status}). Retry the read.",
                    i + 1
                ));
            }
            if required.contains(&i)
                && body.lines().any(|line| {
                    let line = line.trim();
                    line.starts_with("Error")
                        || line.starts_with("Failure")
                        || line.contains("Exception")
                })
            {
                return Err(format!(
                    "Device read {} reported an error. Retry the read.",
                    i + 1
                ));
            }
            let stdout = if status != 0 { String::new() } else { body };
            Ok(CheckedSection { stdout, status })
        })
        .collect()
}

/// Required reads must distinguish an empty successful list from a failed
/// command. Optional reads still need a completion marker to detect truncation.
pub fn parse_checked_batch(
    output: &str,
    n: usize,
    required: &[usize],
) -> Result<Vec<String>, String> {
    parse_checked_batch_sections(output, n, required)
        .map(|sections| sections.into_iter().map(|s| s.stdout).collect())
}

/// Join `cmds` into one command string for `AdbDriver::shell`.
///
/// Sub-commands are chained with `;` (never `&&`) so every one runs even when
/// an earlier one fails, and each has its stderr discarded. Every parser in
/// the tree reads only `AdbOutput::stdout`, so dropping stderr leaves desktop
/// behavior byte-identical while keeping the sections parseable on the mobile
/// transport, which merges stdout and stderr into one stream.
///
/// No double quotes are emitted, so the result survives being passed as a
/// single `adb -s <serial> shell <cmd>` argument.
pub fn batch_command(cmds: &[&str]) -> String {
    let mut out = String::new();
    for (i, cmd) in cmds.iter().enumerate() {
        if i > 0 {
            out.push_str("; echo ");
            out.push_str(BATCH_SEPARATOR);
            out.push_str("; ");
        }
        out.push_str(cmd);
        out.push_str(" 2>/dev/null");
    }
    out
}

/// Cut batched `output` back into exactly `n` sections, in command order.
///
/// Always returns `n` entries: output truncated mid-batch (a killed shell, a
/// transport read cap) pads the tail with empty strings, so a missing section
/// parses to the same default it would have from a failed individual call.
/// A trailing sentinel and the newlines around each sentinel are absorbed;
/// interior indentation is left untouched because the `dumpsys` parsers rely
/// on it.
pub fn split_batch(output: &str, n: usize) -> Vec<String> {
    let mut sections: Vec<String> = output
        .split(BATCH_SEPARATOR)
        .map(|s| s.trim_matches(|c| c == '\n' || c == '\r').to_string())
        .take(n)
        .collect();
    sections.resize(n, String::new());
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_reads_reject_failed_or_missing_required_sections() {
        let output =
            format!("package:com.example\n{BATCH_STATUS}0\n{BATCH_SEPARATOR}\n{BATCH_STATUS}1\n");
        assert!(parse_checked_batch(&output, 2, &[0, 1]).is_err());
        let empty_success =
            output.replace(&format!("{BATCH_STATUS}1"), &format!("{BATCH_STATUS}0"));
        assert_eq!(
            parse_checked_batch(&empty_success, 2, &[0, 1]).unwrap()[1],
            ""
        );
        assert!(parse_checked_batch("package:com.example", 2, &[0, 1]).is_err());
        assert!(
            parse_checked_batch(&format!("{BATCH_STATUS}0\n{BATCH_SEPARATOR}"), 2, &[0, 1])
                .is_err()
        );
        assert_eq!(parse_checked_batch(&output, 2, &[0]).unwrap()[1], "");
        let sections = parse_checked_batch_sections(&output, 2, &[0]).unwrap();
        assert_eq!(
            sections,
            vec![
                CheckedSection {
                    stdout: "package:com.example".into(),
                    status: 0,
                },
                CheckedSection {
                    stdout: String::new(),
                    status: 1,
                },
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn checked_batch_records_each_real_shell_exit_even_if_the_last_succeeds() {
        let cmd = checked_batch_command(&["printf packages", "exit 7", "printf memory"]);
        let output = std::process::Command::new("sh")
            .args(["-c", &cmd])
            .output()
            .unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(parse_checked_batch(&stdout, 3, &[0, 1])
            .unwrap_err()
            .contains("exit 7"));
        assert_eq!(
            parse_checked_batch(&stdout, 3, &[0, 2]).unwrap(),
            ["packages", "", "memory"]
        );
    }

    /// The tweaks read: the batch that older adb refused at 1878 bytes.
    const SETTINGS_READS: [&str; 15] = [
        "settings get global hdmi_control_enabled",
        "settings get global hdmi_control_auto_wakeup_enabled",
        "settings get global hdmi_control_auto_device_off_enabled",
        "settings get global hdmi_system_audio_control_enabled",
        "settings get secure match_content_frame_rate",
        "settings get secure long_press_timeout",
        "settings get global window_animation_scale",
        "settings get global transition_animation_scale",
        "settings get global animator_duration_scale",
        "settings get global background_process_limit",
        "settings get global encoded_surround_output",
        "settings get global encoded_surround_output_enabled_formats",
        "settings get secure screensaver_components",
        "settings get secure screensaver_enabled",
        "dumpsys activity settings | grep max_cached_processes",
    ];

    #[test]
    fn long_batches_split_into_calls_that_old_adb_accepts() {
        assert!(checked_batch_command(&SETTINGS_READS).len() > 1024);
        for calls in [
            checked_batch_commands(&SETTINGS_READS),
            batch_commands(&SETTINGS_READS),
        ] {
            assert!(calls.len() > 1, "{calls:?}");
            for call in &calls {
                // The request adb sends: prefix, command and terminator.
                assert!(format!("shell,v2,raw:{call}\0").len() <= 1000, "{call}");
            }
        }
        // Every read lands in exactly one call, in order.
        let calls = checked_batch_commands(&SETTINGS_READS);
        let mut seen = Vec::new();
        for call in &calls {
            for cmd in SETTINGS_READS {
                if call.contains(&format!("({cmd})")) {
                    seen.push(cmd);
                }
            }
        }
        assert_eq!(seen, SETTINGS_READS);
    }

    #[test]
    fn short_batches_stay_one_identical_call() {
        let cmds = ["wm size", "wm density"];
        assert_eq!(
            checked_batch_commands(&cmds),
            [checked_batch_command(&cmds)]
        );
        assert_eq!(
            batch_commands(&cmds),
            [format!("{}; true", batch_command(&cmds))]
        );
        assert!(checked_batch_commands(&[]).is_empty());
    }

    #[test]
    fn one_read_longer_than_the_limit_keeps_its_own_call() {
        let long = format!("echo {}", "x".repeat(MAX_BATCH_COMMAND_BYTES));
        let calls = checked_batch_commands(&["echo a", &long, "echo b"]);
        assert_eq!(calls.len(), 3, "{calls:?}");
        assert!(calls[1].contains(&long));
    }

    #[cfg(unix)]
    struct LocalShell(std::sync::Mutex<Vec<String>>);

    #[cfg(unix)]
    #[async_trait::async_trait]
    impl crate::adb::AdbDriver for LocalShell {
        async fn raw(&self, _args: &[&str]) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            unreachable!("batches only use shell")
        }
        async fn shell(
            &self,
            _serial: &str,
            command: &str,
        ) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            self.0.lock().unwrap().push(command.to_string());
            let out = std::process::Command::new("sh")
                .args(["-c", command])
                .output()
                .unwrap();
            crate::adb::driver::process_output(
                String::from_utf8(out.stdout).unwrap(),
                String::from_utf8(out.stderr).unwrap(),
                out.status.code(),
            )
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn split_batches_read_back_like_one_call() {
        let cmds: Vec<String> = (0..40).map(|i| format!("printf 'read {i:02}'")).collect();
        let cmds: Vec<&str> = cmds.iter().map(String::as_str).collect();
        let shell = LocalShell(Default::default());

        let checked = shell_checked_batch(&shell, "serial", &cmds).await.unwrap();
        let calls = shell.0.lock().unwrap().len();
        assert!(calls > 1, "40 reads must not fit one call");
        let required: Vec<usize> = (0..cmds.len()).collect();
        let sections = parse_checked_batch(&checked.stdout, cmds.len(), &required).unwrap();
        let expected: Vec<String> = (0..40).map(|i| format!("read {i:02}")).collect();
        assert_eq!(sections, expected);

        shell.0.lock().unwrap().clear();
        let plain = shell_batch(&shell, "serial", &cmds).await.unwrap();
        assert!(shell.0.lock().unwrap().len() > 1);
        assert_eq!(split_batch(&plain.stdout, cmds.len()), expected);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_call_fails_the_whole_split_read() {
        let mut cmds: Vec<String> = (0..40).map(|i| format!("printf 'read {i:02}'")).collect();
        // The last call's shell dies, the way a dropped transport ends one.
        cmds.push("kill -9 $$".to_string());
        let cmds: Vec<&str> = cmds.iter().map(String::as_str).collect();
        let shell = LocalShell(Default::default());
        assert!(shell_checked_batch(&shell, "serial", &cmds).await.is_err());
    }

    /// Answers each shell call with the next scripted output.
    struct Scripted(std::sync::Mutex<std::collections::VecDeque<crate::adb::AdbOutput>>);

    #[async_trait::async_trait]
    impl crate::adb::AdbDriver for Scripted {
        async fn raw(&self, _args: &[&str]) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            unreachable!("batches only use shell")
        }
        async fn shell(
            &self,
            _serial: &str,
            _command: &str,
        ) -> crate::adb::AdbResult<crate::adb::AdbOutput> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .pop_front()
                .expect("a scripted reply"))
        }
    }

    fn scripted(replies: &[(&str, i32)]) -> Scripted {
        Scripted(std::sync::Mutex::new(
            replies
                .iter()
                .map(|(stdout, code)| crate::adb::AdbOutput {
                    stdout: stdout.to_string(),
                    stderr: String::new(),
                    exit_code: Some(*code),
                })
                .collect(),
        ))
    }

    fn reads(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("printf 'read {i:02}'")).collect()
    }

    fn checked_reply(range: std::ops::Range<usize>) -> String {
        range
            .map(|i| format!("read {i:02}\n{BATCH_STATUS}0\n"))
            .collect::<Vec<_>>()
            .join(&format!("\n{BATCH_SEPARATOR}\n"))
    }

    /// Each call's range of read indexes.
    fn ranges(calls: &[Call]) -> Vec<std::ops::Range<usize>> {
        let mut start = 0;
        calls
            .iter()
            .map(|(n, _)| {
                start += n;
                start - n..start
            })
            .collect()
    }

    #[tokio::test]
    async fn a_call_that_comes_back_short_keeps_later_reads_in_their_slots() {
        let cmds = reads(40);
        let cmds: Vec<&str> = cmds.iter().map(String::as_str).collect();
        let parts = ranges(&checked_calls(&cmds));
        assert!(parts.len() > 1, "{parts:?}");
        let first = parts[0].end;
        // The first call lost its last two sections; the others are whole.
        let mut replies: Vec<String> = parts.iter().map(|r| checked_reply(r.clone())).collect();
        replies[0] = checked_reply(0..first - 2);
        let replies: Vec<(&str, i32)> = replies.iter().map(|s| (s.as_str(), 0)).collect();
        let out = shell_checked_batch(&scripted(&replies), "serial", &cmds)
            .await
            .unwrap();
        let sections: Vec<&str> = out.stdout.split(BATCH_SEPARATOR).collect();
        assert_eq!(sections.len(), 40);
        assert!(sections[first].contains(&format!("read {first:02}")));
        assert!(sections[39].contains("read 39"));
        let err = parse_checked_batch(&out.stdout, 40, &[]).unwrap_err();
        assert!(err.contains(&format!("read {}", first - 1)), "{err}");

        // Unchecked: the missing read is empty and the rest stay put.
        let parts = ranges(&unchecked_calls(&cmds));
        assert!(parts.len() > 1, "{parts:?}");
        let first = parts[0].end;
        let plain = |r: std::ops::Range<usize>| {
            r.map(|i| format!("read {i:02}\n"))
                .collect::<Vec<_>>()
                .join(&format!("{BATCH_SEPARATOR}\n"))
        };
        let mut replies: Vec<String> = parts.iter().map(|r| plain(r.clone())).collect();
        replies[0] = plain(0..first - 1);
        let replies: Vec<(&str, i32)> = replies.iter().map(|s| (s.as_str(), 0)).collect();
        let out = shell_batch(&scripted(&replies), "serial", &cmds)
            .await
            .unwrap();
        let sections = split_batch(&out.stdout, 40);
        assert_eq!(sections[first - 1], "");
        assert_eq!(sections[first], format!("read {first:02}"));
        assert_eq!(sections[39], "read 39");
    }

    #[tokio::test]
    async fn exit_codes_from_every_call_count() {
        let cmds = reads(40);
        let cmds: Vec<&str> = cmds.iter().map(String::as_str).collect();
        let whole: Vec<String> = ranges(&checked_calls(&cmds))
            .into_iter()
            .map(checked_reply)
            .collect();
        let last = whole.len() - 1;
        let with_code = |at: usize, code: i32| -> Vec<(&str, i32)> {
            whole
                .iter()
                .enumerate()
                .map(|(i, s)| (s.as_str(), if i == at { code } else { 0 }))
                .collect()
        };
        // A call before the last that exits nonzero fails the read.
        let err = shell_checked_batch(&scripted(&with_code(0, 7)), "serial", &cmds)
            .await
            .unwrap_err();
        assert!(
            matches!(
                &err,
                crate::adb::AdbError::NonZeroExit { code: Some(7), .. }
            ),
            "{err}"
        );
        // The last call's nonzero exit is kept, not replaced by an earlier 0.
        let out = shell_checked_batch(&scripted(&with_code(last, 3)), "serial", &cmds)
            .await
            .unwrap();
        assert_eq!(out.exit_code, Some(3));
    }

    #[tokio::test]
    async fn no_reads_make_no_call() {
        let none = scripted(&[]);
        let out = shell_checked_batch(&none, "serial", &[]).await.unwrap();
        assert_eq!((out.stdout.as_str(), out.exit_code), ("", Some(0)));
        let out = shell_batch(&none, "serial", &[]).await.unwrap();
        assert_eq!(out.stdout, "");
    }

    #[test]
    fn joins_with_semicolons_and_discards_stderr() {
        let cmd = batch_command(&["pm list packages", "dumpsys meminfo"]);
        assert_eq!(
            cmd,
            "pm list packages 2>/dev/null; echo __SHIELDOPT_SEP__; dumpsys meminfo 2>/dev/null"
        );
        // `&&` would skip the rest of the batch after one failure.
        assert!(!cmd.contains("&&"));
        // Embedded double quotes would need re-quoting through `adb shell`.
        assert!(!cmd.contains('"'));
    }

    #[test]
    fn single_command_gets_no_separator() {
        assert_eq!(batch_command(&["df -h /data"]), "df -h /data 2>/dev/null");
    }

    #[test]
    fn empty_batch_is_empty() {
        assert_eq!(batch_command(&[]), "");
        assert!(split_batch("", 0).is_empty());
    }

    #[test]
    fn splits_into_exactly_n_sections() {
        let out = "one\n__SHIELDOPT_SEP__\ntwo\n__SHIELDOPT_SEP__\nthree\n";
        assert_eq!(split_batch(out, 3), vec!["one", "two", "three"]);
    }

    #[test]
    fn truncated_output_pads_with_empty_sections() {
        // Shell died after the second section.
        let out = "one\n__SHIELDOPT_SEP__\ntwo";
        assert_eq!(split_batch(out, 4), vec!["one", "two", "", ""]);
        // Nothing came back at all.
        assert_eq!(split_batch("", 3), vec!["", "", ""]);
    }

    #[test]
    fn empty_sections_stay_empty_and_keep_position() {
        let out = "\n__SHIELDOPT_SEP__\nmiddle\n__SHIELDOPT_SEP__\n";
        assert_eq!(split_batch(out, 3), vec!["", "middle", ""]);
    }

    #[test]
    fn tolerates_sentinel_at_the_very_end() {
        // A trailing `echo` sentinel (extra separator) must not add a section
        // or displace the real ones.
        let out = "one\n__SHIELDOPT_SEP__\ntwo\n__SHIELDOPT_SEP__\n";
        assert_eq!(split_batch(out, 2), vec!["one", "two"]);
        assert_eq!(split_batch("only\n__SHIELDOPT_SEP__", 1), vec!["only"]);
    }

    #[test]
    fn preserves_interior_indentation_and_blank_lines() {
        let out = "  mSupportedHdrTypes=[1]\n\n  modeId 2\n__SHIELDOPT_SEP__\nb";
        let sections = split_batch(out, 2);
        assert_eq!(sections[0], "  mSupportedHdrTypes=[1]\n\n  modeId 2");
        assert_eq!(sections[1], "b");
    }

    #[test]
    fn extra_sections_beyond_n_are_dropped() {
        let out = "a\n__SHIELDOPT_SEP__\nb\n__SHIELDOPT_SEP__\nc";
        assert_eq!(split_batch(out, 2), vec!["a", "b"]);
    }

    #[test]
    fn checked_batch_sections_keep_nonzero_stdout() {
        let output = format!(
            "PING 1.1.1.1: 100% packet loss\n{BATCH_STATUS}1\n{BATCH_SEPARATOR}\nok\n{BATCH_STATUS}0\n"
        );
        let sections = parse_checked_batch_raw(&output, 2).unwrap();
        assert_eq!(
            sections,
            vec![
                (1, "PING 1.1.1.1: 100% packet loss".to_string()),
                (0, "ok".to_string()),
            ]
        );
        assert_eq!(
            parse_checked_batch(&output, 2, &[1]).unwrap(),
            vec![String::new(), "ok".to_string()]
        );
    }

    #[test]
    fn round_trips_a_realistic_batch() {
        let cmd = batch_command(&["df -h /data", "cat /proc/meminfo"]);
        assert_eq!(cmd.matches(BATCH_SEPARATOR).count(), 1);
        let device_output = format!(
            "Filesystem Size Used Avail Use% Mounted on\n\
             /dev/block/dm-5 11G 8.4G 2.4G 78% /data\n\
             {BATCH_SEPARATOR}\n\
             MemTotal:        3000000 kB\n"
        );
        let sections = split_batch(&device_output, 2);
        assert!(sections[0].contains("78%"));
        assert!(sections[1].starts_with("MemTotal:"));
    }
}
